//! Watches League from a separate thread, so a slow answer never delays the cursor.

use crate::assets::Assets;
use crate::lcu::{self, Client, Lcu, Unsent, now};
use crate::panel::Item;
use crate::picture::{self, Picture};
use crate::shell;
use pinkpoint::itemsets;
use pinkpoint::league::{self, Game, Pick, RunePage, SaveTo, Watched};
use pinkpoint::plans::Plans;
use pinkpoint::profile;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Tells the main window to show `Companion::view`. Repeats while there is something to show, so
/// the panel follows the League window.
pub const WM_COMPANION: u32 = WM_APP + 2;

/// What the user chose before the game, as the panels show it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// The skill of each level.
    pub skills: Option<String>,
    /// Groups of items.
    pub build: Vec<(String, Vec<Item>)>,
    /// Who each note is about, and the note.
    pub notes: Vec<(String, String)>,
}

/// What there is to show right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Nothing,
    /// Connected to the League client, with nothing to choose or count yet.
    Waiting {
        text: &'static str,
        /// As League calls the moment, such as `ReadyCheck`.
        phase: String,
        /// Who is in the group, and whether a match was found.
        lobby: Value,
    },
    /// Champion select. Without a champion yet, `id` is 0 and there are no pages.
    Draft {
        id: i64,
        champion: String,
        pages: Vec<RunePage>,
        /// How the last click went.
        note: Option<String>,
        url: Option<String>,
        /// Both teams, bans and the clock.
        board: Value,
    },
    /// Between champion select and the game, with the teams as they were at the end of it.
    Loading {
        id: i64,
        url: Option<String>,
        board: Value,
    },
    Game(Game, Prepared),
}

impl View {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Nothing | Self::Waiting { .. } => None,
            Self::Draft { url, .. } | Self::Loading { url, .. } => url.as_deref(),
            Self::Game(game, _) => game.url.as_deref(),
        }
    }

    /// For the Live page of the window.
    pub fn describe(&self) -> Value {
        match self {
            Self::Nothing => json!({"kind": "nothing"}),
            Self::Waiting { phase, lobby, .. } => {
                json!({"kind": "waiting", "phase": phase, "lobby": lobby})
            }
            Self::Draft {
                id,
                champion,
                pages,
                note,
                url,
                board,
            } => json!({
                "kind": "draft",
                "board": board,
                "id": id,
                "champion": champion,
                "pages": pages.iter().map(RunePage::describe).collect::<Vec<_>>(),
                "note": note,
                "link": url.is_some(),
            }),
            Self::Loading { id, url, board } => json!({
                "kind": "loading",
                "board": board,
                "id": id,
                "link": url.is_some(),
            }),
            Self::Game(game, _) => json!({
                "kind": "game",
                "game": game.detail,
                "link": game.url.is_some(),
            }),
        }
    }
}

enum Command {
    /// The user switched the companion on or off.
    Switched,
    /// The champion that the page was shown for, and the page.
    SaveRunes(i64, RunePage),
}

pub struct Companion {
    commands: Sender<Command>,
    pub lcu: Arc<Lcu>,
    pub assets: Arc<Assets>,
    plans: Arc<Mutex<Plans>>,
    view: Arc<Mutex<View>>,
}

impl Companion {
    pub fn new(window: HWND, enabled: bool) -> Self {
        let (commands, inbox) = channel();
        let view = Arc::new(Mutex::new(View::Nothing));
        let shared = view.clone();
        lcu::back_up_accounts();
        let lcu = Arc::new(Lcu::new(enabled));
        let connection = lcu.clone();
        let assets = Arc::new(Assets::new(lcu.clone()));
        let file = shell::data_folder().map(|folder| folder.join("plans.json"));
        let plans = Arc::new(Mutex::new(Plans::open(file)));
        let league = League::new(lcu.clone(), assets.clone(), plans.clone());
        // A window handle is only a number, and PostMessageW works from any thread.
        let window = window as isize;
        thread::spawn(move || {
            watch(&inbox, league, |view| {
                let mut shown = shared.lock().unwrap_or_else(PoisonError::into_inner);
                let view = if connection.enabled() {
                    view
                } else {
                    View::Nothing
                };
                if *shown != view || view != View::Nothing {
                    *shown = view;
                    // SAFETY: posts a plain message to our own window.
                    unsafe { PostMessageW(window as HWND, WM_COMPANION, 0, 0) };
                }
            });
        });
        Self {
            commands,
            lcu,
            assets,
            plans,
            view,
        }
    }

    pub fn view(&self) -> View {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn plans(&self) -> MutexGuard<'_, Plans> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn enable(&self, on: bool) {
        self.lcu.enable(on);
        let _ = self.commands.send(Command::Switched);
    }

    pub fn save_runes(&self, champion: i64, page: RunePage) {
        let _ = self.commands.send(Command::SaveRunes(champion, page));
    }
}

fn watch(inbox: &Receiver<Command>, mut league: League, show: impl Fn(View)) {
    let lcu = league.lcu.clone();
    picture::start();
    let mut wait = Duration::ZERO;
    loop {
        let command = if lcu.enabled() {
            inbox.recv_timeout(wait)
        } else {
            // Sleeps, without any requests, until the user switches the companion on.
            inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Switched) => {
                league = League::new(lcu.clone(), league.assets, league.plans);
            }
            Ok(Command::SaveRunes(champion, page)) => league.save(champion, &page),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let view = if lcu.enabled() {
            league.look()
        } else {
            View::Nothing
        };
        wait = Duration::from_secs(if league.client.is_some() { 1 } else { 5 });
        show(view);
    }
}

fn newest(profile: &Value) -> Option<i64> {
    profile["matches"][0]["id"].as_i64()
}

/// Without a word from League, a game that did not appear by now is not coming.
const LONGEST_LOADING: Duration = Duration::from_secs(600);

/// How long the background work rests, also when nobody looks at the window.
const CATCH_UP: Duration = Duration::from_secs(20);

struct League {
    lcu: Arc<Lcu>,
    client: Option<Client>,
    champions: Value,
    /// The pick that `pages` belongs to, with its map.
    pick: Option<(Pick, i64)>,
    pages: Vec<RunePage>,
    note: Option<String>,
    /// Whether the matches since the last game are stored.
    remembered: bool,
    /// The newest match that is stored.
    newest: Option<i64>,
    /// The game whose LP change is stored.
    lp_game: Option<i64>,
    /// The running game, with its number once League told it.
    watched: Option<(Option<i64>, Watched)>,
    /// Names of the group, by account number.
    names: HashMap<String, String>,
    assets: Arc<Assets>,
    plans: Arc<Mutex<Plans>>,
    /// Read once per game, because these come from disk.
    known: Option<Known>,
    /// Items that were asked for in this game. `None` if there is no picture.
    /// Without a picture it has the time of the last try.
    pictures: HashMap<i64, Result<Picture, Instant>>,
    /// The champion whose item set is up to date.
    set_of: i64,
    /// Champions that the player can pick. `None` until League tells it in this champion select.
    pickable: Option<Value>,
    /// The end of champion select and its time, until the game answers.
    loading: Option<(View, Instant)>,
    /// League said that the game starts, so champion select is over.
    starting: bool,
    /// When the background work was last started.
    caught_up: Option<Instant>,
    /// When this champion select began. `None` outside of it.
    draft_began: Option<i64>,
}

struct Known {
    catalog: Arc<Value>,
    matches: Vec<Value>,
}

impl League {
    fn new(lcu: Arc<Lcu>, assets: Arc<Assets>, plans: Arc<Mutex<Plans>>) -> Self {
        Self {
            lcu,
            client: None,
            champions: Value::Null,
            pick: None,
            pages: Vec::new(),
            note: None,
            remembered: false,
            newest: None,
            lp_game: None,
            watched: None,
            names: HashMap::new(),
            assets,
            plans,
            known: None,
            pictures: HashMap::new(),
            set_of: 0,
            pickable: None,
            loading: None,
            starting: false,
            caught_up: None,
            draft_began: None,
        }
    }

    fn look(&mut self) -> View {
        let client = self.lcu.client();
        if client != self.client {
            self.client = client;
            self.champions = Value::Null;
            self.pick = None;
            self.remembered = false;
            self.caught_up = None;
        }
        let phase = self.lcu.get("/lol-gameflow/v1/gameflow-phase");
        let phase = phase.as_ref().and_then(Value::as_str);
        if phase != Some("ChampSelect") {
            self.pick = None;
            self.set_of = 0;
            self.pickable = None;
        }
        // A missed answer is not a new champion select.
        if phase.is_some_and(|phase| phase != "ChampSelect") {
            self.draft_began = None;
        }
        match phase {
            Some("GameStart" | "InProgress") => self.starting = true,
            Some("ChampSelect") => self.starting = false,
            // The client can be slow or closed while the game loads.
            None if !self.starting || self.loading_since() < LONGEST_LOADING => {}
            // Somebody left, or the game is over.
            _ => self.loading = None,
        }
        if !matches!(phase, Some("InProgress" | "Reconnect") | None) {
            self.store_build();
            self.known = None;
            self.pictures.clear();
        }
        match phase {
            // The session can be gone just before League says that the game starts.
            Some("ChampSelect") => self.draft().unwrap_or_else(|| self.after_draft()),
            Some("GameStart") if self.loading.is_some() => self.loading_view(),
            // Without an answer the client may be closed while a game is still running.
            Some("InProgress" | "Reconnect") | None => {
                self.remembered = false;
                let Some(game) = self.game() else {
                    return if self.starting {
                        self.loading_view()
                    } else {
                        View::Nothing
                    };
                };
                self.loading = None;
                let prepared = self.prepared(&game);
                View::Game(game, prepared)
            }
            Some(phase) => {
                if matches!(phase, "WaitingForStats" | "PreEndOfGame" | "EndOfGame") {
                    self.remember_lp();
                }
                // The last game appears in the history some time after it ends.
                if !self.remembered
                    && !matches!(phase, "WaitingForStats" | "PreEndOfGame")
                    && let Some(newest) = self.lcu.remember_account().map(|me| newest(&me))
                {
                    self.remembered = phase != "EndOfGame" || newest != self.newest;
                    self.newest = newest;
                }
                if self.caught_up.is_none_or(|at| at.elapsed() > CATCH_UP) {
                    self.caught_up = Some(Instant::now());
                    self.lcu.catch_up(&self.assets);
                }
                View::Waiting {
                    text: "Runes appear in champion select",
                    phase: phase.to_owned(),
                    lobby: self.lobby(phase),
                }
            }
        }
    }

    fn after_draft(&self) -> View {
        match self.loading_view() {
            View::Loading { board, .. }
                if !matches!(
                    board["phase"].as_str(),
                    Some("FINALIZATION" | "GAME_STARTING")
                ) =>
            {
                View::Nothing
            }
            view => view,
        }
    }

    fn loading_view(&self) -> View {
        self.loading
            .as_ref()
            .map(|(view, _)| view.clone())
            .unwrap_or_default()
    }

    fn loading_since(&self) -> Duration {
        self.loading
            .as_ref()
            .map_or(Duration::ZERO, |(_, ended)| ended.elapsed())
    }

    /// The client tells this only right after a ranked game.
    fn remember_lp(&mut self) -> Option<()> {
        let change = self
            .lcu
            .get("/lol-ranked/v1/current-lp-change-notification")?;
        let game = change["gameId"].as_i64().filter(|&game| game > 0)?;
        if self.lp_game == Some(game) {
            return None;
        }
        let points = change["leaguePointsDelta"].as_i64()?;
        let account = self.lcu.account()?;
        self.lcu.with_store(account["puuid"].as_str()?, |store| {
            store.add_lp(game, points);
        })?;
        self.lp_game = Some(game);
        Some(())
    }

    fn lobby(&mut self, phase: &str) -> Value {
        if !matches!(phase, "Lobby" | "Matchmaking" | "ReadyCheck") {
            return Value::Null;
        }
        let Some(lobby) = self.lcu.get("/lol-lobby/v2/lobby") else {
            return Value::Null;
        };
        let members = lobby["members"].as_array().map_or(&[][..], Vec::as_slice);
        for puuid in members.iter().filter_map(|member| member["puuid"].as_str()) {
            if puuid.is_empty() || self.names.contains_key(puuid) {
                continue;
            }
            let who = self
                .lcu
                .get(&format!("/lol-summoner/v2/summoners/puuid/{puuid}"));
            if let Some(name) = who.as_ref().and_then(|who| who["gameName"].as_str()) {
                self.names.insert(puuid.to_owned(), name.to_owned());
            }
        }
        let mut shown = league::lobby(&lobby, &|puuid| self.names.get(puuid).cloned());
        if phase == "ReadyCheck"
            && let Some(ready) = self.lcu.get("/lol-matchmaking/v1/ready-check")
        {
            shown["ready"] = json!({
                "open": ready["state"] == "InProgress",
                "answer": ready["playerResponse"],
            });
        }
        shown
    }

    fn draft(&mut self) -> Option<View> {
        let session = self.lcu.get("/lol-champ-select/v1/session")?;
        let mut board = league::draft(&session);
        let id = league::pick(&session).map_or(0, |pick| pick.champion);
        if id > 0 && self.set_of != id {
            // Tried again a second later if there is no answer.
            self.set_of = self.prepare_items(id).map_or(0, |()| id);
        }
        // Without an answer about runes, the teams are still worth showing.
        let known = self.find_runes(&session).is_some();
        if self.pickable.is_none() {
            self.pickable = self
                .lcu
                .get("/lol-champ-select/v1/pickable-champion-ids")
                .filter(|all| all.as_array().is_some_and(|all| !all.is_empty()));
        }
        board["pickable"] = json!(self.pickable);
        board["began"] = json!(*self.draft_began.get_or_insert_with(now));
        let url = self
            .champion(id, "alias")
            .map(|alias| league::lolalytics_url(&alias, None));
        self.loading = (id > 0).then(|| {
            let view = View::Loading {
                id,
                url: url.clone(),
                board: board.clone(),
            };
            (view, Instant::now())
        });
        Some(View::Draft {
            id,
            champion: self.champion(id, "name").unwrap_or_default(),
            pages: if known {
                self.pages.clone()
            } else {
                Vec::new()
            },
            note: self.note.clone(),
            url,
            board,
        })
    }

    /// The client can close during the game, so the chosen items are fetched before it.
    fn prepare_items(&self, champion: i64) -> Option<()> {
        let id = self.lcu.account()?["summonerId"].as_u64()?;
        let sets = self
            .lcu
            .get(&format!("/lol-item-sets/v1/item-sets/{id}/sets"))?;
        let build = {
            let mut plans = self.plans.lock().unwrap_or_else(PoisonError::into_inner);
            plans.follow(&itemsets::describe(&sets));
            plans.build(champion)
        };
        let mut failed = 0;
        for id in build.into_iter().flat_map(|(_, ids)| ids) {
            let known = u32::try_from(id).is_ok_and(|id| self.assets.picture("item", id).is_some());
            // An old set can have items without a picture. A client that hangs must not hold this up.
            failed += i32::from(!known);
            if failed == 3 {
                break;
            }
        }
        Some(())
    }

    fn find_runes(&mut self, session: &Value) -> Option<()> {
        let pick = league::pick(session)?;
        let map = self.lcu.get("/lol-gameflow/v1/session")?["map"]["id"].as_i64()?;
        let wanted = (pick, map);
        if self.pick.as_ref() != Some(&wanted) {
            let (Pick { champion, position }, map) = &wanted;
            // Tried again a second later if there is no answer.
            self.pages = self.lcu.rune_pages(*champion, position, *map)?;
            self.note = None;
            self.pick = Some(wanted.clone());
        }
        Some(())
    }

    fn champion(&mut self, id: i64, key: &str) -> Option<String> {
        if self.champions.is_null() {
            self.champions = self
                .lcu
                .get("/lol-game-data/assets/v1/champion-summary.json")
                .unwrap_or_default();
        }
        let champion = self
            .champions
            .as_array()?
            .iter()
            .find(|champion| champion["id"].as_i64() == Some(id))?;
        champion[key].as_str().map(str::to_owned)
    }

    fn game(&mut self) -> Option<Game> {
        let active = self.lcu.live("activeplayer")?;
        if self.known.is_none()
            && let Some(catalog) = self.assets.catalog()
        {
            let me = self.lcu.last_account().unwrap_or_default();
            let matches = me["matches"].as_array().cloned().unwrap_or_default();
            self.known = Some(Known { catalog, matches });
        }
        let usual = |alias: &str| {
            let known = self.known.as_ref()?;
            let (id, _) = profile::champion_by_alias(&known.catalog, alias)?;
            profile::usual(&known.matches, id)
        };
        let game = league::game(
            &active,
            &self.lcu.live("playerlist")?,
            &self.lcu.live("gamestats")?,
            &self.lcu.live("eventdata")?,
            usual,
        )?;
        let (id, watched) = self.watched.get_or_insert_default();
        watched.follow(&game.detail);
        if id.is_none() {
            *id = self
                .lcu
                .get("/lol-gameflow/v1/session")
                .and_then(|session| session["gameData"]["gameId"].as_i64())
                .filter(|&id| id > 0);
        }
        Some(game)
    }

    /// The user's own choices for this champion, with a tick at what is in the bag already.
    fn prepared(&mut self, game: &Game) -> Prepared {
        let Some(known) = &self.known else {
            return Prepared::default();
        };
        let find = |alias: &str| profile::champion_by_alias(&known.catalog, alias);
        let Some((id, champion)) = find(&game.champion) else {
            return Prepared::default();
        };
        let enemy = game.enemy.as_deref().and_then(find);
        let (skills, build, notes) = {
            let plans = self.plans.lock().unwrap_or_else(PoisonError::into_inner);
            let mut notes = Vec::new();
            if let Some((enemy, name)) = enemy
                && let Some(note) = plans.note(id, enemy)
            {
                notes.push((format!("{champion} against {name}"), note.to_owned()));
            }
            if let Some(note) = plans.note(id, 0) {
                notes.push((format!("{champion} in general"), note.to_owned()));
            }
            (plans.order(id), plans.build(id), notes)
        };
        // One failure per round, so a client that hangs does not hold up the other panels.
        let mut failed = false;
        let mut item = |id: i64| {
            let wait = match self.pictures.get(&id) {
                Some(Ok(_)) => true,
                Some(Err(tried)) => tried.elapsed() < Duration::from_secs(30),
                None => false,
            };
            if !wait && !failed {
                let file = u32::try_from(id)
                    .ok()
                    .and_then(|id| self.assets.picture("item", id));
                let picture = file.and_then(|file| picture::decode(&file));
                failed = picture.is_none();
                self.pictures.insert(id, picture.ok_or_else(Instant::now));
            }
            Item {
                picture: self.pictures.get(&id).and_then(|one| one.clone().ok()),
                owned: league::owns(&game.items, id),
            }
        };
        let build = build
            .into_iter()
            .map(|(name, ids)| (name, ids.into_iter().map(&mut item).collect()))
            .collect();
        Prepared {
            skills,
            build,
            notes,
        }
    }

    /// Called once the game is over.
    fn store_build(&mut self) -> Option<()> {
        self.watched.as_ref()?;
        // Without an account it stays, and the next round tries again.
        let account = self.lcu.account()?;
        let (id, watched) = self.watched.take()?;
        let (id, build) = (id?, watched.build()?);
        self.lcu.with_store(account["puuid"].as_str()?, |store| {
            store.add_build(id, build);
        })
    }

    /// Runs once per click in the panel.
    fn save(&mut self, champion: i64, page: &RunePage) {
        let name = self.champion(champion, "name").unwrap_or_default();
        self.note = Some(save_setup(&self.lcu, champion, &name, page));
    }
}

/// Saves a rune page in League and selects it. In champion select it also sets the summoner spells
/// that go with the page. Returns what to tell the user.
pub fn save_setup(lcu: &Lcu, id: i64, champion: &str, page: &RunePage) -> String {
    let _alone = lcu.saving.lock().unwrap_or_else(PoisonError::into_inner);
    if lcu.account().is_none() {
        return "League is not open, so nothing was saved".to_owned();
    }
    let runes = save_runes(lcu, champion, page);
    // This click is newer than what was still waiting.
    if let Some(puuid) = lcu.last_puuid() {
        lcu.with_store(&puuid, |store| store.stop_waiting("runes", None));
    }
    if save_spells(lcu, id, &page.spells).is_some() {
        format!("{runes}. Spells are set")
    } else {
        runes
    }
}

/// Saves a rune page that waited for its account.
pub fn send_runes(lcu: &Lcu, puuid: &str, change: &Value) -> Result<(), Unsent> {
    let _alone = lcu.saving.lock().unwrap_or_else(PoisonError::into_inner);
    let page =
        RunePage::from_window(&change["page"]).ok_or(Unsent::Never("This page is not complete"))?;
    let ready = |path| lcu.get(path).is_some();
    if !lcu.is_open(puuid) || !ready("/lol-perks/v1/pages") || !ready("/lol-perks/v1/inventory") {
        return Err(Unsent::NotNow);
    }
    match try_save(lcu, change["name"].as_str().unwrap_or(""), &page) {
        Some(Some(_)) => Ok(()),
        Some(None) => Err(Unsent::Never("No free rune page in League")),
        None => Err(lcu.refused(puuid)),
    }
}

fn save_runes(lcu: &Lcu, champion: &str, page: &RunePage) -> String {
    match try_save(lcu, champion, page) {
        Some(Some(name)) => format!("Saved in League as \"{name}\""),
        Some(None) => "No free rune page. Your runes did not change".to_owned(),
        None => "League did not accept this. Check your runes".to_owned(),
    }
}

/// Returns the name of the page. `Some(None)` means that there was no room and nothing was changed.
fn try_save(lcu: &Lcu, champion: &str, page: &RunePage) -> Option<Option<String>> {
    if champion.is_empty() {
        return None;
    }
    let name = format!("{champion} - {}", page.keystone);
    let account = lcu.account()?;
    let puuid = account["puuid"].as_str()?;
    let made = lcu.with_store(puuid, |store| store.rune_page())?;
    let pages = lcu.get("/lol-perks/v1/pages")?;
    let inventory = lcu.get("/lol-perks/v1/inventory")?;
    let made = made.as_ref().map(|(id, name)| (*id, name.as_str()));
    let body = page.to_json(&name);
    let id = match league::save_target(&pages, &inventory, made) {
        SaveTo::NoRoom => return Some(None),
        SaveTo::Replace(id) => {
            let path = format!("/lol-perks/v1/pages/{id}");
            lcu.request("PUT", &path, &body)?;
            id
        }
        SaveTo::NewPage => lcu.request("POST", "/lol-perks/v1/pages", &body)?["id"].as_i64()?,
    };
    // League may shorten the name, and the next save has to recognise it.
    let saved = lcu.get(&format!("/lol-perks/v1/pages/{id}"));
    let name = saved
        .as_ref()
        .and_then(|page| page["name"].as_str())
        .unwrap_or(&name)
        .to_owned();
    lcu.with_store(puuid, |store| store.set_rune_page(id, &name));
    lcu.request("PUT", "/lol-perks/v1/currentpage", &id.to_string())?;
    Some(Some(name))
}

/// Sets the summoner spells in champion select. `None` if that is over, or if the player has
/// another champion by now.
fn save_spells(lcu: &Lcu, champion: i64, spells: &[i64]) -> Option<()> {
    let session = lcu.get("/lol-champ-select/v1/session")?;
    if league::pick(&session)?.champion != champion {
        return None;
    }
    let players = session["myTeam"].as_array()?;
    let me = players
        .iter()
        .find(|player| player["cellId"] == session["localPlayerCellId"])?;
    let current = [me["spell1Id"].as_i64()?, me["spell2Id"].as_i64()?];
    let [first, second] = league::spell_order(current, spells)?;
    // The skin is sent along unchanged, because League expects all three.
    let body =
        json!({"spell1Id": first, "spell2Id": second, "selectedSkinId": me["selectedSkinId"]});
    let path = "/lol-champ-select/v1/session/my-selection";
    lcu.request("PATCH", path, &body.to_string())?;
    Some(())
}
