//! Watches League from a separate thread, so a slow answer never delays the cursor.

use crate::http::Http;
use pinkpoint::league::{self, Game, Pick, RunePage, SaveTo};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{env, fs, path::PathBuf, thread};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Tells the main window to show `Companion::view`. Repeats while there is something to show, so
/// the panel follows the League window.
pub const WM_COMPANION: u32 = WM_APP + 2;

const LIVE_PORT: u16 = 2999;

/// What there is to show right now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Nothing,
    /// Connected to the League client, with nothing to choose or count yet.
    Waiting(&'static str),
    Runes {
        champion: String,
        pages: Vec<RunePage>,
        /// How the last click went.
        note: Option<&'static str>,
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
}

enum Command {
    /// The user switched the companion on or off.
    Switched,
    SaveRunes(RunePage),
}

pub struct Companion {
    commands: Sender<Command>,
    /// Checked before every request, so switching off also stops a round that is under way.
    enabled: Arc<AtomicBool>,
    view: Arc<Mutex<View>>,
}

impl Companion {
    pub fn new(window: HWND, enabled: bool) -> Self {
        let (commands, inbox) = channel();
        let view = Arc::new(Mutex::new(View::Nothing));
        let shared = view.clone();
        let enabled = Arc::new(AtomicBool::new(enabled));
        let allowed = enabled.clone();
        // A window handle is only a number, and PostMessageW works from any thread.
        let window = window as isize;
        thread::spawn(move || {
            watch(&inbox, &allowed, |view| {
                let mut shown = shared.lock().unwrap_or_else(PoisonError::into_inner);
                let view = if allowed.load(Ordering::SeqCst) {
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
            enabled,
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
        self.enabled.store(on, Ordering::SeqCst);
        let _ = self.commands.send(Command::Switched);
    }

    pub fn save_runes(&self, page: RunePage) {
        let _ = self.commands.send(Command::SaveRunes(page));
    }
}

fn watch(inbox: &Receiver<Command>, enabled: &Arc<AtomicBool>, show: impl Fn(View)) {
    let mut league = League::new(enabled.clone());
    let mut wait = Duration::ZERO;
    loop {
        let command = if enabled.load(Ordering::SeqCst) {
            inbox.recv_timeout(wait)
        } else {
            // Sleeps, without any requests, until the user switches the companion on.
            inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match command {
            Ok(Command::Switched) => league = League::new(enabled.clone()),
            Ok(Command::SaveRunes(page)) => league.save(&page),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        let view = if enabled.load(Ordering::SeqCst) {
            league.look()
        } else {
            View::Nothing
        };
        wait = Duration::from_secs(if league.client.is_some() { 1 } else { 5 });
        show(view);
    }
}

/// Address and login of the running League client. Both change each time it starts.
#[derive(Clone, PartialEq, Eq)]
struct Client {
    port: u16,
    headers: String,
}

#[derive(Default)]
struct League {
    enabled: Arc<AtomicBool>,
    http: Option<Http>,
    client: Option<Client>,
    champions: Value,
    /// The pick that `pages` belongs to, with its map.
    pick: Option<(Pick, i64)>,
    pages: Vec<RunePage>,
    note: Option<&'static str>,
}

impl League {
    fn new(enabled: Arc<AtomicBool>) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }

    /// `None` without a connection, and while the companion is off.
    fn http(&self) -> Option<&Http> {
        self.http
            .as_ref()
            .filter(|_| self.enabled.load(Ordering::SeqCst))
    }

    fn look(&mut self) -> View {
        if self.http.is_none() {
            self.http = Http::new();
        }
        let client = find_client();
        if client != self.client {
            self.client = client;
            self.champions = Value::Null;
            self.pick = None;
        }
        let phase = self.get("/lol-gameflow/v1/gameflow-phase");
        match phase.as_ref().and_then(Value::as_str) {
            Some("ChampSelect") => self
                .runes()
                .unwrap_or(View::Waiting("Pick a champion to see runes")),
            // Without an answer the client may be closed while a game is still running.
            Some("InProgress" | "Reconnect") | None => {
                self.pick = None;
                self.game().map_or(View::Nothing, View::Game)
            }
            Some(_) => {
                self.pick = None;
                View::Waiting("Runes appear in champion select")
            }
        }
    }

    fn request(&self, method: &str, path: &str, body: &str) -> Option<Value> {
        let client = self.client.as_ref()?;
        self.http()?
            .send(method, client.port, path, &client.headers, body)
    }

    fn get(&self, path: &str) -> Option<Value> {
        self.request("GET", path, "")
    }

    fn runes(&mut self) -> Option<View> {
        let pick = league::pick(&self.get("/lol-champ-select/v1/session")?)?;
        let map = self.get("/lol-gameflow/v1/session")?["map"]["id"].as_i64()?;
        let wanted = (pick, map);
        if self.pick.as_ref() != Some(&wanted) {
            let (Pick { champion, position }, map) = &wanted;
            // Tried again a second later if there is no answer.
            let recommended = self.get(&format!(
                "/lol-perks/v1/recommended-pages/champion/{champion}/position/{position}/map/{map}"
            ))?;
            self.pages = league::rune_pages(&recommended);
            self.note = None;
            self.pick = Some(wanted.clone());
        }
        if self.pages.is_empty() {
            return None;
        }
        if self.champions.is_null() {
            self.champions = self
                .get("/lol-game-data/assets/v1/champion-summary.json")
                .unwrap_or_default();
        }
        let champion = self.champions.as_array().and_then(|champions| {
            champions
                .iter()
                .find(|champion| champion["id"].as_i64() == Some(wanted.0.champion))
        });
        let text = |key: &str| champion.and_then(|champion| champion[key].as_str());
        Some(View::Runes {
            champion: text("name").unwrap_or("your champion").to_owned(),
            pages: self.pages.clone(),
            note: self.note,
            url: text("alias").map(|alias| league::lolalytics_url(alias, None)),
        })
    }

    fn game(&self) -> Option<Game> {
        let live = |name: &str| {
            let path = format!("/liveclientdata/{name}");
            self.http()?.send("GET", LIVE_PORT, &path, "", "")
        };
        league::game(
            &live("activeplayer")?,
            &live("playerlist")?,
            &live("gamestats")?,
            &live("eventdata")?,
        )
    }

    fn save(&mut self, page: &RunePage) {
        self.note = Some(match self.try_save(page) {
            Some(true) => "Saved as your Pinkpoint page",
            Some(false) => "No free rune page. Nothing changed",
            None => "League did not accept this. Check your runes",
        });
    }

    /// `Some(false)` means that there was no room and nothing was changed.
    fn try_save(&self, page: &RunePage) -> Option<bool> {
        let pages = self.get("/lol-perks/v1/pages")?;
        let inventory = self.get("/lol-perks/v1/inventory")?;
        let body = page.to_json();
        let id = match league::save_target(&pages, &inventory) {
            SaveTo::NoRoom => return Some(false),
            SaveTo::Replace(id) => {
                self.request("PUT", &format!("/lol-perks/v1/pages/{id}"), &body)?;
                id
            }
            SaveTo::NewPage => {
                self.request("POST", "/lol-perks/v1/pages", &body)?["id"].as_i64()?
            }
        };
        self.request("PUT", "/lol-perks/v1/currentpage", &id.to_string())?;
        Some(true)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only. Nothing in the account changes.
    #[test]
    #[ignore = "needs a running League client"]
    fn talks_to_the_real_client() {
        let mut league = League::new(Arc::new(AtomicBool::new(true)));
        println!("view: {:?}", league.look());
        assert!(league.client.is_some(), "League is not running");
        let recommended = league
            .get("/lol-perks/v1/recommended-pages/champion/54/position/TOP/map/11")
            .expect("no recommended runes");
        assert!(!league::rune_pages(&recommended).is_empty());
        let pages = league.get("/lol-perks/v1/pages").expect("no rune pages");
        let inventory = league.get("/lol-perks/v1/inventory").expect("no inventory");
        println!(
            "would save to: {:?}",
            league::save_target(&pages, &inventory)
        );
        league.enabled.store(false, Ordering::SeqCst);
        assert_eq!(league.get("/lol-perks/v1/pages"), None, "asked while off");
    }
}
