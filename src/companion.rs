//! Watches League from a separate thread, so a slow answer never delays the cursor.

use crate::lcu::{Client, Lcu};
use pinkpoint::league::{self, Game, Pick, RunePage, SaveTo};
use serde_json::{Value, json};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Tells the main window to show `Companion::view`. Repeats while there is something to show, so
/// the panel follows the League window.
pub const WM_COMPANION: u32 = WM_APP + 2;

/// What there is to show right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Nothing,
    /// Connected to the League client, with nothing to choose or count yet.
    Waiting(&'static str),
    Runes {
        id: i64,
        champion: String,
        pages: Vec<RunePage>,
        /// How the last click went.
        note: Option<String>,
        url: Option<String>,
    },
    Game(Game),
}

impl View {
    pub fn url(&self) -> Option<&str> {
        match self {
            Self::Nothing | Self::Waiting(_) => None,
            Self::Runes { url, .. } => url.as_deref(),
            Self::Game(game) => game.url.as_deref(),
        }
    }

    /// For the Live page of the window.
    pub fn describe(&self) -> Value {
        match self {
            Self::Nothing => json!({"kind": "nothing"}),
            Self::Waiting(text) => json!({"kind": "waiting", "text": text}),
            Self::Runes {
                id,
                champion,
                pages,
                note,
                url,
            } => json!({
                "kind": "runes",
                "id": id,
                "champion": champion,
                "pages": pages.iter().map(RunePage::describe).collect::<Vec<_>>(),
                "note": note,
                "link": url.is_some(),
            }),
            Self::Game(game) => json!({
                "kind": "game",
                "lines": game.lines,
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
    view: Arc<Mutex<View>>,
}

impl Companion {
    pub fn new(window: HWND, enabled: bool) -> Self {
        let (commands, inbox) = channel();
        let view = Arc::new(Mutex::new(View::Nothing));
        let shared = view.clone();
        let lcu = Arc::new(Lcu::new(enabled));
        let connection = lcu.clone();
        // A window handle is only a number, and PostMessageW works from any thread.
        let window = window as isize;
        thread::spawn(move || {
            watch(&inbox, &connection, |view| {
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
            view,
        }
    }

    pub fn view(&self) -> View {
        self.view
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn enable(&self, on: bool) {
        self.lcu.enable(on);
        let _ = self.commands.send(Command::Switched);
    }

    pub fn save_runes(&self, champion: i64, page: RunePage) {
        let _ = self.commands.send(Command::SaveRunes(champion, page));
    }
}

fn watch(inbox: &Receiver<Command>, lcu: &Arc<Lcu>, show: impl Fn(View)) {
    let mut league = League::new(lcu.clone());
    let mut wait = Duration::ZERO;
    loop {
        let command = if lcu.enabled() {
            inbox.recv_timeout(wait)
        } else {
            // Sleeps, without any requests, until the user switches the companion on.
            inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Switched) => league = League::new(lcu.clone()),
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
}

impl League {
    fn new(lcu: Arc<Lcu>) -> Self {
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
        }
    }

    fn look(&mut self) -> View {
        let client = self.lcu.client();
        if client != self.client {
            self.client = client;
            self.champions = Value::Null;
            self.pick = None;
            self.remembered = false;
        }
        let phase = self.lcu.get("/lol-gameflow/v1/gameflow-phase");
        let phase = phase.as_ref().and_then(Value::as_str);
        if phase != Some("ChampSelect") {
            self.pick = None;
        }
        match phase {
            Some("ChampSelect") => self
                .runes()
                .unwrap_or(View::Waiting("Pick a champion to see runes")),
            // Without an answer the client may be closed while a game is still running.
            Some("InProgress" | "Reconnect") | None => {
                self.remembered = false;
                self.game().map_or(View::Nothing, View::Game)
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
                View::Waiting("Runes appear in champion select")
            }
        }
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

    fn runes(&mut self) -> Option<View> {
        let pick = league::pick(&self.lcu.get("/lol-champ-select/v1/session")?)?;
        let map = self.lcu.get("/lol-gameflow/v1/session")?["map"]["id"].as_i64()?;
        let wanted = (pick, map);
        if self.pick.as_ref() != Some(&wanted) {
            let (Pick { champion, position }, map) = &wanted;
            // Tried again a second later if there is no answer.
            let recommended = self.lcu.get(&format!(
                "/lol-perks/v1/recommended-pages/champion/{champion}/position/{position}/map/{map}"
            ))?;
            self.pages = league::rune_pages(&recommended);
            self.note = None;
            self.pick = Some(wanted.clone());
        }
        if self.pages.is_empty() {
            return None;
        }
        let id = wanted.0.champion;
        Some(View::Runes {
            id,
            champion: self
                .champion(id, "name")
                .unwrap_or_else(|| "your champion".into()),
            pages: self.pages.clone(),
            note: self.note.clone(),
            url: self
                .champion(id, "alias")
                .map(|alias| league::lolalytics_url(&alias, None)),
        })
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

    fn game(&self) -> Option<Game> {
        league::game(
            &self.lcu.live("activeplayer")?,
            &self.lcu.live("playerlist")?,
            &self.lcu.live("gamestats")?,
            &self.lcu.live("eventdata")?,
        )
    }

    fn save(&mut self, champion: i64, page: &RunePage) {
        self.note = Some(match self.try_save(champion, page) {
            Some(Some(name)) => format!("Saved in League as \"{name}\""),
            Some(None) => "No free rune page. Nothing changed".to_owned(),
            None => "League did not accept this. Check your runes".to_owned(),
        });
    }

    /// Returns the name of the page. `Some(None)` means that there was no room and nothing was
    /// changed.
    fn try_save(&mut self, champion: i64, page: &RunePage) -> Option<Option<String>> {
        let champion = self.champion(champion, "name")?;
        let name = format!("{champion} - {}", page.keystone);
        let account = self.lcu.account()?;
        let puuid = account["puuid"].as_str()?;
        let made = self.lcu.with_store(puuid, |store| store.rune_page())?;
        let pages = self.lcu.get("/lol-perks/v1/pages")?;
        let inventory = self.lcu.get("/lol-perks/v1/inventory")?;
        let made = made.as_ref().map(|(id, name)| (*id, name.as_str()));
        let body = page.to_json(&name);
        let id = match league::save_target(&pages, &inventory, made) {
            SaveTo::NoRoom => return Some(None),
            SaveTo::Replace(id) => {
                let path = format!("/lol-perks/v1/pages/{id}");
                self.lcu.request("PUT", &path, &body)?;
                id
            }
            SaveTo::NewPage => {
                self.lcu.request("POST", "/lol-perks/v1/pages", &body)?["id"].as_i64()?
            }
        };
        // League may shorten the name, and the next save has to recognise it.
        let saved = self.lcu.get(&format!("/lol-perks/v1/pages/{id}"));
        let name = saved
            .as_ref()
            .and_then(|page| page["name"].as_str())
            .unwrap_or(&name)
            .to_owned();
        self.lcu
            .with_store(puuid, |store| store.set_rune_page(id, &name));
        self.lcu
            .request("PUT", "/lol-perks/v1/currentpage", &id.to_string())?;
        Some(Some(name))
    }
}
