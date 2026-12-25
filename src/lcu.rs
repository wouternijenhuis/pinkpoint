//! The connection to the League client, shared by the companion and the window.

use crate::http::Http;
use crate::shell;
use pinkpoint::league::{self, RunePage};
use pinkpoint::profile;
use pinkpoint::store::Store;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs};

const LIVE_PORT: u16 = 2999;

/// Address and login of the running League client. Both change each time it starts.
#[derive(Clone, PartialEq, Eq)]
pub struct Client {
    port: u16,
    headers: String,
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
    /// Matches that League did not send. They are not asked for again until the next start.
    missing: Mutex<HashSet<i64>>,
    /// Whether older matches are being fetched.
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
        Some(league::rune_pages(&recommended))
    }

    /// Reads or changes what is stored about an account.
    pub fn with_store<T>(&self, puuid: &str, action: impl FnOnce(&mut Store) -> T) -> Option<T> {
        let _held = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = shell::data_folder()?.join("accounts");
        Store::open(&folder, puuid).map(|mut store| action(&mut store))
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
        let ranks = self.get("/lol-ranked/v1/current-ranked-stats")?;
        let mut shown = profile::person(&account, &ranks);
        // Without an answer, the stored matches are still there.
        let recent = self.recent_matches(puuid).unwrap_or_default();
        let unknown = self.with_store(puuid, |store| {
            store.add_matches(recent);
            store.set_profile(shown.clone());
            store.add_ranks(now(), &shown["ranks"]);
            store.without_matchup()
        })?;
        // A few at a time, so the page never waits long.
        let missing = || self.missing.lock().unwrap_or_else(PoisonError::into_inner);
        let open: Vec<i64> = {
            let missing = missing();
            let open = unknown.into_iter().filter(|id| !missing.contains(id));
            open.take(5).collect()
        };
        for id in open {
            let Some((game, timeline)) = self.full_match(id) else {
                missing().insert(id);
                continue;
            };
            let Some(found) = matchup(&game, &timeline, puuid) else {
                missing().insert(id);
                continue;
            };
            self.with_store(puuid, |store| store.add_matchup(id, found));
        }
        let (matches, history, goals, older) = self.with_store(puuid, |store| {
            (
                store.matches(),
                store.history(),
                store.goals(),
                store.older(),
            )
        })?;
        let last = last_account()?;
        if fs::read_to_string(&last).ok().as_deref() != Some(puuid) {
            let _ = fs::write(last, puuid);
        }
        shown["matches"] = Value::Array(matches);
        shown["history"] = history;
        shown["goals"] = goals;
        shown["older"] = json!(older.len());
        Some(shown)
    }

    fn full_match(&self, id: i64) -> Option<(Value, Value)> {
        let game = self.get(&format!("/lol-match-history/v1/games/{id}"))?;
        let timeline = self.get(&format!("/lol-match-history/v1/game-timelines/{id}"));
        Some((game, timeline.unwrap_or_default()))
    }

    /// Something to ask Riot about: a recent match of the open account and who played in it. That
    /// is enough to find the account, without its name.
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
                    json!({"match": format!("{platform}_{}", line["id"]),
                       "champion": line["champion"], "team": line["team"]})
                })
            })
    }

    /// Fetches the older matches that are still missing, in the background and one at a time.
    /// Stops when League closes or a game starts, and goes on the next time.
    pub fn fetch_older(self: &Arc<Self>) {
        if self.fetching.swap(true, Ordering::SeqCst) {
            return;
        }
        let lcu = Arc::clone(self);
        thread::spawn(move || {
            lcu.fetch_some_older();
            lcu.fetching.store(false, Ordering::SeqCst);
        });
    }

    fn fetch_some_older(&self) -> Option<()> {
        /// Saved together, because each time writes the whole file.
        const TOGETHER: usize = 10;
        let account = self.account()?;
        let puuid = account["puuid"].as_str()?;
        let mut open = self.with_store(puuid, |store| store.older())?;
        while !open.is_empty() {
            let mut fetched = Vec::new();
            let mut gone = Vec::new();
            for id in open.drain(..open.len().min(TOGETHER)) {
                let phase = self.get("/lol-gameflow/v1/gameflow-phase")?;
                if !self.enabled() || phase == "InProgress" || phase == "GameStart" {
                    return None;
                }
                let found = self.full_match(id).and_then(|(game, timeline)| {
                    Some((
                        profile::summary(&game, puuid)?,
                        matchup(&game, &timeline, puuid)?,
                    ))
                });
                match found {
                    Some(found) => fetched.push((id, found)),
                    None => gone.push(id),
                }
                thread::sleep(Duration::from_millis(100));
            }
            // All of them missing means that League has a problem, not that they are gone.
            if fetched.is_empty() && self.account().is_none() {
                return None;
            }
            self.with_store(puuid, |store| {
                store.add_older(fetched);
                let left: Vec<i64> = store.older();
                let left: Vec<i64> = left.into_iter().filter(|id| !gone.contains(id)).collect();
                store.set_older(&left);
            })?;
        }
        Some(())
    }

    pub fn last_puuid(&self) -> Option<String> {
        fs::read_to_string(last_account()?).ok()
    }

    /// What is stored about the account that was open most recently.
    pub fn last_account(&self) -> Option<Value> {
        let puuid = self.last_puuid()?;
        self.with_store(&puuid, |store| {
            let mut shown = store.profile()?;
            shown["matches"] = Value::Array(store.matches());
            shown["history"] = store.history();
            shown["goals"] = store.goals();
            shown["older"] = json!(store.older().len());
            Some(shown)
        })?
    }
}

/// Like `profile::matchup`. League may still be making the timeline of a game that just ended, so
/// only an older match without one counts as looked up.
fn matchup(game: &Value, timeline: &Value, puuid: &str) -> Option<Value> {
    const HOUR: i64 = 60 * 60 * 1000;
    let mut found = profile::matchup(game, timeline, puuid)?;
    let ended = game["gameCreation"].as_i64()? + game["gameDuration"].as_i64()? * 1000;
    if found["moments"].is_null() && now() - ended > HOUR {
        found["moments"] = json!({});
    }
    Some(found)
}

/// Milliseconds since 1970, like League's own times.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as i64)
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
