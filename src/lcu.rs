//! The connection to the League client, shared by the companion and the window.

use crate::assets::Assets;
use crate::http::{Failure, Http};
use crate::{companion, saved, shell};
use pinkpoint::league::{self, RunePage};
use pinkpoint::store::{self, Store};
use pinkpoint::{itemsets, profile};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};

const LIVE_PORT: u16 = 2999;
const TRIES: u32 = 3;
const TRY_AGAIN: Duration = Duration::from_secs(60 * 60);
const HOUR: i64 = 60 * 60 * 1000;
/// Goes up when the page needs something that saved matches do not have.
const DETAIL_FORMAT: i64 = 1;

/// Address and login of the running League client. Both change each time it starts.
#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    port: u16,
    headers: String,
}

/// Why a waiting change is not in League.
pub enum Unsent {
    /// League is still starting, or another account is open.
    NotNow,
    Refused,
    /// Another try does not help.
    Never(&'static str),
}

pub struct Lcu {
    http: Option<Http>,
    /// Checked before every request, so switching off also stops a round that is under way.
    enabled: AtomicBool,
    found: Mutex<Option<(Instant, Option<Client>)>>,
    /// Held while a file about an account is read and written again.
    files: Mutex<()>,
    /// Held while something is saved in League, so two clicks never make two pages.
    pub saving: Mutex<()>,
    /// How often League failed to send a match, and when last. After `TRIES` it rests for a while.
    missing: Mutex<HashMap<i64, (u32, Instant)>>,
    /// Whether something is being fetched in the background.
    fetching: AtomicBool,
}

impl Lcu {
    pub fn new(enabled: bool) -> Self {
        Self {
            http: Http::new(),
            enabled: AtomicBool::new(enabled),
            found: Mutex::new(None),
            files: Mutex::new(()),
            saving: Mutex::new(()),
            missing: Mutex::default(),
            fetching: AtomicBool::new(false),
        }
    }

    pub fn enable(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::SeqCst)
    }

    fn http(&self) -> Option<&Http> {
        self.http.as_ref().filter(|_| self.enabled())
    }

    /// Looks again after a second, in case League was started again.
    pub fn client(&self) -> Option<Client> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        match &*found {
            Some((at, client)) if at.elapsed() < Duration::from_secs(1) => client.clone(),
            _ => {
                let client = find_client();
                *found = Some((Instant::now(), client.clone()));
                client
            }
        }
    }

    /// Whether requests go out at all. League may still not answer them.
    pub fn reachable(&self) -> bool {
        self.http().is_some() && self.client().is_some()
    }

    pub fn bytes(&self, method: &str, path: &str, body: &str) -> Option<Vec<u8>> {
        let http = self.http()?;
        let client = self.client()?;
        http.send(method, client.port, path, &client.headers, body)
    }

    /// Returns the answer to a successful request. An empty answer is `Value::Null`.
    pub fn request(&self, method: &str, path: &str, body: &str) -> Option<Value> {
        parse(&self.bytes(method, path, body)?)
    }

    pub fn get(&self, path: &str) -> Option<Value> {
        self.request("GET", path, "")
    }

    /// Asks the running game instead of the client.
    pub fn live(&self, name: &str) -> Option<Value> {
        let path = format!("/liveclientdata/{name}");
        parse(&self.http()?.send("GET", LIVE_PORT, &path, "", "")?)
    }

    /// The account that is open in the client.
    pub fn account(&self) -> Option<Value> {
        self.get("/lol-summoner/v1/current-summoner")
    }

    /// Riot's own recommendations. `position` is `NONE` in modes without roles.
    pub fn rune_pages(&self, champion: i64, position: &str, map: i64) -> Option<Vec<RunePage>> {
        let recommended = self.get(&format!(
            "/lol-perks/v1/recommended-pages/champion/{champion}/position/{position}/map/{map}"
        ))?;
        let pages = league::rune_pages(&recommended);
        if !pages.is_empty() {
            saved::keep(&runes_name(champion, position, map), &recommended);
        }
        Some(pages)
    }

    /// The recommendations of the last time that League told them.
    pub fn saved_rune_pages(champion: i64, position: &str, map: i64) -> Option<Vec<RunePage>> {
        let (recommended, _) = saved::recall(&runes_name(champion, position, map))?;
        Some(league::rune_pages(&recommended))
    }

    /// Reads or changes what is stored about an account.
    pub fn with_store<T>(&self, puuid: &str, action: impl FnOnce(&mut Store) -> T) -> Option<T> {
        let _held = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        Store::open(&accounts_folder()?, puuid).map(|mut store| action(&mut store))
    }

    /// The accounts that were open on this PC.
    pub fn accounts(&self) -> Vec<String> {
        accounts_folder().map_or_else(Vec::new, |folder| store::accounts(&folder))
    }

    pub fn is_open(&self, puuid: &str) -> bool {
        self.account()
            .is_some_and(|account| account["puuid"] == puuid)
    }

    /// Removes an account and everything about it. An open one would be back in a moment.
    pub fn forget_account(&self, puuid: &str) -> Option<()> {
        if !self.accounts().iter().any(|one| one == puuid) || self.is_open(puuid) {
            return None;
        }
        let _held = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = accounts_folder()?;
        fs::remove_file(folder.join(format!("{puuid}.json"))).ok()?;
        let _ = fs::remove_file(folder.join(format!("{puuid}.damaged")));
        let _ = fs::remove_file(backup_folder()?.join(format!("{puuid}.json")));
        saved::forget(puuid);
        if self.last_puuid().as_deref() == Some(puuid) {
            let _ = fs::remove_file(last_account()?);
        }
        Some(())
    }

    /// The last 20 matches of any player, as far as League shows them.
    pub fn recent_matches(&self, puuid: &str) -> Option<Vec<Value>> {
        let answer = self.get(&format!(
            "/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19"
        ))?;
        let games = answer["games"]["games"].as_array()?;
        Some(
            games
                .iter()
                .filter_map(|game| profile::summary(game, puuid))
                .collect(),
        )
    }

    /// Name, ranks and matches of the open account. Stores them too, because League forgets old
    /// matches and the window also shows them while League is closed.
    pub fn remember_account(&self) -> Option<Value> {
        let account = self.account()?;
        let puuid = account["puuid"].as_str()?;
        let last = last_account()?;
        if !puuid.is_empty() && fs::read_to_string(&last).ok().as_deref() != Some(puuid) {
            let _ = fs::create_dir_all(last.parent()?);
            let _ = fs::write(last, puuid);
        }
        let ranks = self.get("/lol-ranked/v1/current-ranked-stats");
        let mut shown = profile::person(&account, ranks.as_ref().unwrap_or(&Value::Null));
        // While League starts it knows who logs in before it knows the ranks.
        if ranks.is_none()
            && let Some(before) = self.with_store(puuid, |store| store.profile())?
        {
            shown["ranks"] = before["ranks"].clone();
        }
        // Without an answer, the stored matches are still there.
        let recent = self.recent_matches(puuid).unwrap_or_default();
        let unknown = self.with_store(puuid, |store| {
            store.add_matches(recent);
            store.set_profile(shown.clone());
            store.set_seen(now());
            if ranks.is_some() {
                store.add_ranks(now(), &shown["ranks"]);
            }
            store.without_matchup()
        })?;
        // A few at a time, so the page never waits long.
        let open: Vec<i64> = unknown
            .into_iter()
            .filter(|&id| self.worth_trying(id))
            .take(if self.playing() { 0 } else { 5 })
            .collect();
        for id in open {
            match self.full_match(id) {
                Ok((game, timeline)) => match matchup(&game, &timeline, puuid) {
                    Some(found) => {
                        keep_detail(&game, &timeline, puuid);
                        self.with_store(puuid, |store| store.add_matchup(id, found));
                    }
                    None => self.failed(id, TRIES),
                },
                Err(Failure::Status(404)) => self.failed(id, TRIES),
                // League has a problem, so the others wait for the next time too.
                Err(_) => {
                    self.failed(id, 1);
                    break;
                }
            }
        }
        self.with_store(puuid, |store| self.fill(&mut shown, store))?;
        Some(shown)
    }

    /// Adds what is stored about an account to what the window gets.
    fn fill(&self, shown: &mut Value, store: &Store) {
        let (older, resting): (Vec<i64>, Vec<i64>) = store
            .older()
            .into_iter()
            .partition(|&id| self.worth_trying(id));
        shown["matches"] = Value::Array(store.matches());
        shown["history"] = store.history();
        shown["goals"] = store.goals();
        shown["older"] = json!(older.len());
        shown["older_resting"] = json!(resting.len());
        shown["older_told"] = store.older_told();
        shown["seen"] = json!(store.seen());
        shown["waiting"] = json!(store.waiting());
    }

    fn worth_trying(&self, id: i64) -> bool {
        let missing = self.missing.lock().unwrap_or_else(PoisonError::into_inner);
        missing
            .get(&id)
            .is_none_or(|(tries, last)| *tries < TRIES || last.elapsed() > TRY_AGAIN)
    }

    fn failed(&self, id: i64, tries: u32) {
        let mut missing = self.missing.lock().unwrap_or_else(PoisonError::into_inner);
        let before = missing.get(&id).map_or(0, |(tries, _)| *tries);
        missing.insert(id, (before + tries, Instant::now()));
    }

    /// Whether champion select or a game is going on, or League does not say.
    fn playing(&self) -> bool {
        let phase = self.get("/lol-gameflow/v1/gameflow-phase");
        phase.is_none_or(|phase| {
            matches!(
                phase.as_str(),
                Some("ChampSelect" | "GameStart" | "InProgress" | "Reconnect")
            )
        })
    }

    /// A match with its timeline, which is `null` if League has none.
    fn full_match(&self, id: i64) -> Result<(Value, Value), Failure> {
        let read = |kind: &str| self.ask(&format!("/lol-match-history/v1/{kind}/{id}"));
        let game = read("games")?;
        match read("game-timelines") {
            Ok(timeline) => Ok((game, timeline)),
            Err(Failure::Status(404)) => Ok((game, Value::Null)),
            Err(failure) => Err(failure),
        }
    }

    /// Like `get`, but tells why there is no answer.
    pub fn ask(&self, path: &str) -> Result<Value, Failure> {
        let http = self.http().ok_or(Failure::Offline)?;
        let client = self.client().ok_or(Failure::Offline)?;
        let answer = http.ask("GET", client.port, path, &client.headers, "")?;
        parse(&answer).ok_or(Failure::Wrong)
    }

    /// Something to ask Riot about: a recent match of the open account and who played in it. That
    /// is enough to find the account, without its name. `account` stays on this computer.
    pub fn known_match(&self) -> Option<Value> {
        let account = self.account()?;
        let puuid = account["puuid"].as_str()?;
        let answer = self.get(&format!(
            "/lol-match-history/v1/products/lol/{puuid}/matches?begIndex=0&endIndex=19"
        ))?;
        answer["games"]["games"]
            .as_array()?
            .iter()
            .find_map(|game| {
                let line = profile::summary(game, puuid)?;
                let platform = game["platformId"]
                    .as_str()
                    .filter(|name| !name.is_empty())?;
                let matched = matches!(
                    line["queue"].as_i64()?,
                    400 | 420 | 430 | 440 | 450 | 480 | 490
                );
                matched.then(|| {
                    json!({"account": puuid, "match": format!("{platform}_{}", line["id"]),
                       "champion": line["champion"], "team": line["team"]})
                })
            })
    }

    /// Sends the changes that waited, and fetches what the window needs while League is closed. In
    /// the background and one at a time. Stops when League closes or champion select starts, and
    /// goes on the next time.
    pub fn catch_up(self: &Arc<Self>, assets: &Arc<Assets>) {
        if self.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let (lcu, assets) = (Arc::clone(self), Arc::clone(assets));
        thread::spawn(move || {
            lcu.fetch_all(&assets);
            lcu.fetching.store(false, Ordering::SeqCst);
        });
    }

    fn fetch_all(&self, assets: &Assets) -> Option<()> {
        let account = self.account()?;
        let puuid = account["puuid"].as_str().filter(|id| !id.is_empty())?;
        self.send_waiting(puuid)?;
        let matches = self.with_store(puuid, |store| store.matches())?;
        let newest = matches.first().map_or(0, |one| {
            one["at"].as_i64().unwrap_or(0) + one["length"].as_i64().unwrap_or(0) * 1000
        });
        let old = |name: &str| {
            let kept = saved::recall(&format!("{puuid}/{name}"));
            kept.is_none_or(|(_, at)| at < newest.max(now() - HOUR))
        };
        if old("mastery") {
            self.mastery(puuid);
        }
        if old("itemsets") {
            self.stored_item_sets(puuid);
        }
        for id in matches.iter().filter_map(|one| one["id"].as_i64()) {
            if saved::has(&detail_name(puuid, id)) || !self.worth_trying(id) {
                continue;
            }
            if self.playing() {
                return None;
            }
            match self.full_match(id) {
                Ok((game, timeline)) => {
                    if !keep_detail(&game, &timeline, puuid) {
                        self.failed(id, 1);
                    }
                }
                Err(Failure::Status(404)) => self.failed(id, TRIES),
                Err(_) => {
                    self.failed(id, 1);
                    break;
                }
            }
            thread::sleep(Duration::from_millis(100));
        }
        self.fetch_some_older()?;
        let played = matches.iter().filter_map(|one| one["champion"].as_u64());
        assets.fetch_ahead(played, || !self.playing());
        Some(())
    }

    /// Puts changes in League that were made while this account was not open. `None` if it is no
    /// longer the open one, or if this is not the moment.
    fn send_waiting(&self, puuid: &str) -> Option<()> {
        for change in self.with_store(puuid, |store| store.waiting())? {
            if change["problem"].is_string() {
                continue;
            }
            if self.playing() || !self.is_open(puuid) {
                return None;
            }
            let (id, at) = (change["id"].as_str()?, change["at"].as_i64());
            let outcome = if change["kind"] == "runes" {
                companion::send_runes(self, puuid, &change)
            } else {
                self.send_item_set(puuid, &change)
            };
            self.with_store(puuid, |store| match outcome {
                Ok(()) => store.stop_waiting(id, at),
                Err(Unsent::Refused) => store.waiting_failed(id, at, None),
                Err(Unsent::Never(reason)) => store.waiting_failed(id, at, Some(reason)),
                Err(Unsent::NotNow) => {}
            });
            if matches!(outcome, Err(Unsent::NotNow)) {
                return None;
            }
        }
        Some(())
    }

    /// What it means that League did not take a change.
    pub fn refused(&self, puuid: &str) -> Unsent {
        if self.is_open(puuid) {
            Unsent::Refused
        } else {
            Unsent::NotNow
        }
    }

    fn send_item_set(&self, puuid: &str, change: &Value) -> Result<(), Unsent> {
        let (_, before) = self.stored_item_sets(puuid).ok_or(Unsent::NotNow)?;
        if itemsets::with_change(&before, change, now()).is_none() {
            let removing = change["kind"] == "remove";
            return if removing {
                Ok(())
            } else {
                Err(Unsent::Never("This set was deleted in League"))
            };
        }
        let make = |all: &Value| itemsets::with_change(all, change, now());
        let answer = self
            .change_item_sets(puuid, make)
            .ok_or_else(|| self.refused(puuid))?;
        match (answer["lost"] == true, answer["saved"] == true) {
            (true, _) => Err(Unsent::Never(
                "League changed your own sets. Check them in League",
            )),
            (_, true) => Ok(()),
            _ => Err(Unsent::Refused),
        }
    }

    /// The address of the item sets of the open account, and what is in it. `None` if another
    /// account is open.
    pub fn stored_item_sets(&self, puuid: &str) -> Option<(String, Value)> {
        let account = self.account().filter(|one| one["puuid"] == puuid)?;
        let id = account["summonerId"].as_u64()?;
        let path = format!("/lol-item-sets/v1/item-sets/{id}/sets");
        let sets = self.get(&path)?;
        if !sets["itemSets"].is_array() {
            return None;
        }
        saved::keep(&format!("{puuid}/itemsets"), &sets);
        Some((path, sets))
    }

    /// Changes one of our sets, and reads the result back to make sure that the player's own sets
    /// are all still there.
    pub fn change_item_sets(
        &self,
        puuid: &str,
        change: impl FnOnce(&Value) -> Option<Value>,
    ) -> Option<Value> {
        let _alone = self.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, before) = self.stored_item_sets(puuid)?;
        let wanted = change(&before)?;
        self.request("PUT", &path, &wanted.to_string())?;
        // It was sent. Without an answer to the question what is there now, the page says so.
        let Some(after) = self.get(&path) else {
            return Some(json!({"sets": itemsets::describe(&wanted), "saved": false}));
        };
        if !itemsets::kept_the_rest(&before, &after) {
            // Puts back what was there. League should never get this far.
            let restored = self.request("PUT", &path, &before.to_string()).is_some();
            return (!restored).then(
                || json!({"sets": itemsets::describe(&after), "saved": false, "lost": true}),
            );
        }
        saved::keep(&format!("{puuid}/itemsets"), &after);
        let sets = itemsets::describe(&after);
        Some(json!({"saved": sets == itemsets::describe(&wanted), "sets": sets}))
    }

    /// Points per champion, highest first.
    pub fn mastery(&self, puuid: &str) -> Option<Value> {
        let all = self.get(&format!(
            "/lol-champion-mastery/v1/{puuid}/champion-mastery"
        ))?;
        let mut list: Vec<Value> = all
            .as_array()?
            .iter()
            .map(|one| {
                json!({"champion": one["championId"], "level": one["championLevel"],
                       "points": one["championPoints"], "last": one["lastPlayTime"]})
            })
            .collect();
        list.sort_by_key(|one| std::cmp::Reverse(one["points"].as_i64()));
        let list = Value::Array(list);
        saved::keep(&format!("{puuid}/mastery"), &list);
        Some(list)
    }

    /// The full match as the page shows it. It never changes, so League is asked only once.
    pub fn detail(&self, id: i64, puuid: &str) -> Option<Value> {
        let known = saved::recall(&detail_name(puuid, id)).map(|(detail, _)| detail);
        if let Some(detail) = &known
            && detail["format"] == DETAIL_FORMAT
        {
            return known;
        }
        let Ok((game, timeline)) = self.full_match(id) else {
            return known;
        };
        keep_detail(&game, &timeline, puuid);
        profile::detail(&game, &timeline, puuid)
    }

    fn fetch_some_older(&self) -> Option<()> {
        /// Saved together, because each time writes the whole file.
        const TOGETHER: usize = 10;
        let account = self.account()?;
        let puuid = account["puuid"].as_str()?;
        let mut open = self.with_store(puuid, |store| store.older())?;
        open.retain(|&id| self.worth_trying(id));
        let mut going = true;
        while going && !open.is_empty() {
            let (mut fetched, mut gone) = (Vec::new(), Vec::new());
            for id in open.drain(..open.len().min(TOGETHER)) {
                if self.playing() {
                    going = false;
                    break;
                }
                match self.full_match(id) {
                    Ok((game, timeline)) => {
                        keep_detail(&game, &timeline, puuid);
                        let line = profile::summary(&game, puuid);
                        match line.zip(matchup(&game, &timeline, puuid)) {
                            Some(found) => fetched.push((id, found)),
                            None => gone.push(id),
                        }
                    }
                    Err(Failure::Status(404)) => gone.push(id),
                    // The rest stays for the next time.
                    Err(_) => {
                        self.failed(id, 1);
                        going = false;
                        break;
                    }
                }
                thread::sleep(Duration::from_millis(100));
            }
            // Another account may not see these matches, so its answers say nothing about them.
            if self.account()?["puuid"] != puuid {
                return None;
            }
            self.with_store(puuid, |store| store.add_older(fetched, &gone))?;
        }
        Some(())
    }

    pub fn last_puuid(&self) -> Option<String> {
        fs::read_to_string(last_account()?).ok()
    }

    /// What is stored about the account that was open most recently.
    pub fn last_account(&self) -> Option<Value> {
        let last = self.last_puuid();
        let puuid = last.or_else(|| self.accounts().into_iter().next())?;
        self.saved_account(&puuid)
    }

    pub fn saved_account(&self, puuid: &str) -> Option<Value> {
        self.with_store(puuid, |store| {
            let mut shown = store.profile()?;
            self.fill(&mut shown, store);
            Some(shown)
        })?
    }
}

/// Like `profile::matchup`. League may still be making the timeline of a game that just ended, so
/// only an older match without one counts as looked up.
fn matchup(game: &Value, timeline: &Value, puuid: &str) -> Option<Value> {
    let mut found = profile::matchup(game, timeline, puuid)?;
    let ended = game["gameCreation"].as_i64()? + game["gameDuration"].as_i64()? * 1000;
    if found["moments"].is_null() && now() - ended > HOUR {
        found["moments"] = json!({});
    }
    Some(found)
}

/// Saves a full match. `false` if League may still be making its timeline.
fn keep_detail(game: &Value, timeline: &Value, puuid: &str) -> bool {
    let Some(mut detail) = profile::detail(game, timeline, puuid) else {
        return false;
    };
    let began = game["gameCreation"].as_i64().unwrap_or(0);
    if timeline.is_null() && now() - began < 3 * HOUR {
        return false;
    }
    let Some(id) = game["gameId"].as_i64() else {
        return false;
    };
    detail["format"] = json!(DETAIL_FORMAT);
    saved::keep(&detail_name(puuid, id), &detail);
    true
}

fn detail_name(puuid: &str, id: i64) -> String {
    format!("{puuid}/match-{id}")
}

fn runes_name(champion: i64, position: &str, map: i64) -> String {
    format!("runes/{champion}-{position}-{map}")
}

/// Milliseconds since 1970, like League's own times.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as i64)
}

fn accounts_folder() -> Option<PathBuf> {
    Some(shell::data_folder()?.join("accounts"))
}

fn backup_folder() -> Option<PathBuf> {
    Some(shell::data_folder()?.join("accounts-backup"))
}

/// Copies the accounts once, before this version changes anything in them.
pub fn back_up_accounts() -> Option<()> {
    let (from, to) = (accounts_folder()?, backup_folder()?);
    if to.exists() || !from.exists() {
        return None;
    }
    fs::create_dir_all(&to).ok()?;
    for puuid in store::accounts(&from) {
        let name = format!("{puuid}.json");
        fs::copy(from.join(&name), to.join(&name)).ok()?;
    }
    Some(())
}

/// Holds the number of the account that was open most recently.
fn last_account() -> Option<PathBuf> {
    Some(shell::data_folder()?.join("last-account.txt"))
}

fn parse(answer: &[u8]) -> Option<Value> {
    if answer.is_empty() {
        return Some(Value::Null);
    }
    serde_json::from_slice(answer).ok()
}

fn find_client() -> Option<Client> {
    let settings = PathBuf::from(env::var_os("ProgramData")?).join(
        "Riot Games\\Metadata\\league_of_legends.live\\league_of_legends.live.product_settings.yaml",
    );
    let settings = fs::read_to_string(settings).ok()?;
    let folder = PathBuf::from(league::install_path(&settings)?);
    let lockfile = fs::read_to_string(folder.join("lockfile")).ok()?;
    let (port, password) = league::parse_lockfile(&lockfile)?;
    let login = league::base64(format!("riot:{password}").as_bytes());
    Some(Client {
        port,
        headers: format!("Authorization: Basic {login}\r\nContent-Type: application/json\r\n"),
    })
}
