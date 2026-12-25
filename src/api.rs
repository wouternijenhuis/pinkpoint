//! Answers what the page in the window asks for. Runs on worker threads.

use crate::companion::{self, Companion};
use crate::lcu::{Lcu, now};
use crate::updater::{self, Updater};
use crate::{shell, tray};
use pinkpoint::art::Colour;
use pinkpoint::config::{Panel, Shape};
use pinkpoint::league::RunePage;
use pinkpoint::{itemsets, profile};
use serde_json::{Value, json};
use std::fs;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COMMAND,
};

/// Everything that the page itself consists of.
const FILES: [(&str, &str, &str); 13] = [
    ("", HTML, include_str!("../ui/index.html")),
    ("app.css", CSS, include_str!("../ui/app.css")),
    ("app.js", JS, include_str!("../ui/app.js")),
    ("core.js", JS, include_str!("../ui/core.js")),
    ("chart.js", JS, include_str!("../ui/chart.js")),
    ("home.js", JS, include_str!("../ui/home.js")),
    ("now.js", JS, include_str!("../ui/now.js")),
    ("matches.js", JS, include_str!("../ui/matches.js")),
    ("match.js", JS, include_str!("../ui/match.js")),
    ("champions.js", JS, include_str!("../ui/champions.js")),
    ("tiers.js", JS, include_str!("../ui/tiers.js")),
    ("builds.js", JS, include_str!("../ui/builds.js")),
    ("settings.js", JS, include_str!("../ui/settings.js")),
];
const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";

const PICTURES: [&str; 8] = [
    "champion", "item", "rune", "style", "spell", "profile", "splash", "ability",
];

pub struct Reply {
    pub found: bool,
    /// Pictures never change while the window is open.
    pub keep: bool,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

impl Reply {
    fn new(kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            found: true,
            keep: false,
            kind,
            body: body.into(),
        }
    }

    fn missing() -> Self {
        Self {
            found: false,
            keep: false,
            kind: "text/plain",
            body: Vec::new(),
        }
    }
}

pub struct Api {
    companion: Arc<Companion>,
    updater: Arc<Updater>,
    /// The main window, which carries out changes to the settings.
    owner: isize,
    catalog: Mutex<Option<Names>>,
}

struct Names {
    /// When League did not answer.
    failed: Instant,
    /// Whether League answered. If not, this is the copy from disk, and League is asked again.
    fresh: bool,
    catalog: Option<Arc<Value>>,
}

/// An account number that is safe to use in an address.
fn is_puuid(text: &str) -> bool {
    !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl Api {
    pub fn new(companion: Arc<Companion>, updater: Arc<Updater>, owner: HWND) -> Self {
        Self {
            companion,
            updater,
            owner: owner as isize,
            catalog: Mutex::new(None),
        }
    }

    fn lcu(&self) -> &Lcu {
        &self.companion.lcu
    }

    pub fn answer(&self, method: &str, path: &str, body: &[u8]) -> Reply {
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        let found = match (method, parts.as_slice()) {
            ("GET", [name]) => FILES
                .iter()
                .find(|(path, ..)| path == name)
                .map(|&(_, kind, text)| Reply::new(kind, text)),
            ("GET", ["img", kind, id]) => self.picture(kind, id),
            _ => self
                .data(method, &parts, body)
                .map(|data| Reply::new("application/json", data.to_string())),
        };
        found.unwrap_or_else(Reply::missing)
    }

    fn data(&self, method: &str, parts: &[&str], body: &[u8]) -> Option<Value> {
        let body = || serde_json::from_slice::<Value>(body).ok();
        match (method, parts) {
            ("GET", ["api", "catalog"]) => self.catalog().map(|catalog| (*catalog).clone()),
            ("GET", ["api", "profile"]) => Some(self.own_profile()),
            ("GET", ["api", "profile", puuid]) if is_puuid(puuid) => self.profile(puuid),
            ("GET", ["api", "match", id, puuid]) if is_puuid(puuid) => self.game(id, puuid),
            ("GET", ["api", "live"]) => Some(self.live()),
            ("GET", ["api", "champion", id]) => self.champion(id.parse().ok()?),
            ("GET", ["api", "mastery"]) => self.mastery(),
            ("GET", ["api", "statistics"]) => Some(self.statistics()),
            ("GET", ["api", "runes", champion, position]) => self.runes(champion, position),
            ("GET", ["api", "itemsets"]) => self.item_sets(),
            ("POST", ["api", "itemsets"]) => {
                let set = body()?;
                self.change_item_sets(|all| Some(itemsets::with_set(all, &set, now())?.0))
            }
            ("POST", ["api", "itemsets", "remove"]) => {
                let set = body()?;
                self.change_item_sets(|all| itemsets::without_set(all, set["uid"].as_str()?, now()))
            }
            ("POST", ["api", "setup"]) => self.save_setup(&body()?),
            ("POST", ["api", "ready"]) => self.answer_ready(&body()?),
            ("POST", ["api", "bench"]) => self.swap_with_bench(&body()?),
            ("POST", ["api", "panels"]) => match body()?["action"].as_str()? {
                "move" => self.command(tray::ID_MOVE_PANELS),
                "stay" => self.command(tray::ID_PANELS_STAY),
                "back" => self.command(tray::ID_PANELS_BACK),
                _ => None,
            },
            ("POST", ["api", "lolalytics"]) => self.command(tray::ID_LOLALYTICS),
            ("GET", ["api", "settings"]) => Some(self.settings()),
            ("POST", ["api", "update"]) => {
                match body()?["action"].as_str()? {
                    "look" => self.updater.look(),
                    "install" => self.updater.install(),
                    "page" => shell::open_url(updater::RELEASES),
                    _ => return None,
                }
                Some(json!({}))
            }
            ("POST", ["api", "settings"]) => self.change_setting(&body()?),
            _ => None,
        }
    }

    fn own_profile(&self) -> Value {
        let lcu = self.lcu();
        if let Some(mut shown) = lcu.remember_account() {
            shown["state"] = json!("on");
            return shown;
        }
        let mut shown = lcu.last_account().unwrap_or_else(|| json!({"matches": []}));
        shown["state"] = json!(if lcu.enabled() { "closed" } else { "off" });
        shown
    }

    fn profile(&self, puuid: &str) -> Option<Value> {
        let lcu = self.lcu();
        let account = lcu.get(&format!("/lol-summoner/v2/summoners/puuid/{puuid}"))?;
        let ranks = lcu.get(&format!("/lol-ranked/v1/ranked-stats/{puuid}"));
        let mut shown = profile::person(&account, &ranks.unwrap_or_default());
        shown["matches"] = json!(lcu.recent_matches(puuid).unwrap_or_default());
        shown["state"] = json!("other");
        Some(shown)
    }

    /// Points per champion, highest first.
    fn mastery(&self) -> Option<Value> {
        let all = self
            .lcu()
            .get("/lol-champion-mastery/v1/local-player/champion-mastery")?;
        let mut list: Vec<Value> = all
            .as_array()?
            .iter()
            .map(|one| {
                json!({"champion": one["championId"], "level": one["championLevel"],
                       "points": one["championPoints"], "last": one["lastPlayTime"]})
            })
            .collect();
        list.sort_by_key(|one| std::cmp::Reverse(one["points"].as_i64()));
        Some(Value::Array(list))
    }

    fn game(&self, id: &str, puuid: &str) -> Option<Value> {
        let id: u64 = id.parse().ok()?;
        let lcu = self.lcu();
        let game = lcu.get(&format!("/lol-match-history/v1/games/{id}"))?;
        let timeline = lcu.get(&format!("/lol-match-history/v1/game-timelines/{id}"));
        profile::detail(&game, &timeline.unwrap_or_default(), puuid)
    }

    /// Kept on disk as well, so stored matches are readable while League is closed.
    fn catalog(&self) -> Option<Arc<Value>> {
        let mut held = self.catalog.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(names) = &*held
            && (names.fresh || names.failed.elapsed() < Duration::from_secs(5))
        {
            return names.catalog.clone();
        }
        let folder = shell::data_folder()?;
        let file = folder.join("catalog.json");
        let stored = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            .filter(|catalog| catalog["format"] == profile::CATALOG_FORMAT);
        let answer = self.ask_catalog();
        let fresh = answer.is_some();
        if let Some(catalog) = &answer {
            // Pictures and champions can change with a patch.
            if stored
                .as_ref()
                .is_none_or(|old| old["patch"] != catalog["patch"])
            {
                let _ = fs::remove_dir_all(folder.join("images"));
                let _ = fs::remove_dir_all(folder.join("champions"));
            }
            let _ = fs::create_dir_all(&folder);
            let _ = fs::write(&file, catalog.to_string());
        }
        let catalog = answer.or(stored).map(Arc::new);
        // Asking is slow only when League should answer and does not. While it is off or closed,
        // nothing is remembered, so the names are there as soon as it is back.
        *held = (fresh || self.lcu().reachable()).then(|| Names {
            failed: Instant::now(),
            fresh,
            catalog: catalog.clone(),
        });
        catalog
    }

    fn ask_catalog(&self) -> Option<Value> {
        let lcu = self.lcu();
        let asset = |name: &str| lcu.get(&format!("/lol-game-data/assets/v1/{name}.json"));
        let mut catalog = profile::catalog(
            &asset("champion-summary")?,
            &asset("items")?,
            &asset("perks")?,
            &lcu.get("/lol-perks/v1/styles")?,
            &asset("summoner-spells")?,
            &asset("queues")?,
        );
        let version = lcu.get("/lol-patch/v1/game-version").unwrap_or_default();
        let parts: Vec<&str> = version.as_str().unwrap_or("").split('.').take(2).collect();
        catalog["patch"] = json!(parts.join("."));
        Some(catalog)
    }

    fn champion(&self, id: u32) -> Option<Value> {
        let folder = shell::data_folder()?.join("champions");
        let file = folder.join(format!("{id}.json"));
        if let Some(known) = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
        {
            return Some(known);
        }
        let answer = self
            .lcu()
            .get(&format!("/lol-game-data/assets/v1/champions/{id}.json"))?;
        let champion = profile::champion(&answer)?;
        let _ = fs::create_dir_all(&folder);
        let _ = fs::write(&file, champion.to_string());
        Some(champion)
    }

    /// Where League keeps a picture. An ability is its champion times ten, plus its place.
    fn picture_path(&self, kind: &str, id: u32) -> Option<String> {
        let path = match kind {
            "profile" => return Some(format!("/lol-game-data/assets/v1/profile-icons/{id}.jpg")),
            "splash" => self.champion(id)?["splash"].clone(),
            "ability" => self.champion(id / 10)?["abilities"][(id % 10) as usize]["icon"].clone(),
            "champion" | "item" | "rune" | "style" | "spell" => {
                self.catalog()?[kind][id.to_string()]["icon"].clone()
            }
            _ => return None,
        };
        path.as_str()
            .filter(|path| path.starts_with("/lol-game-data/assets/"))
            .map(str::to_owned)
    }

    fn picture(&self, kind: &str, id: &str) -> Option<Reply> {
        let id: u32 = id.parse().ok()?;
        if !PICTURES.contains(&kind) {
            return None;
        }
        let folder = shell::data_folder()?.join("images").join(kind);
        let file = folder.join(id.to_string());
        let picture = if let Ok(picture) = fs::read(&file) {
            picture
        } else {
            let path = self.picture_path(kind, id)?;
            let picture = self.lcu().bytes("GET", &path, "")?;
            let _ = fs::create_dir_all(&folder);
            let _ = fs::write(&file, &picture);
            picture
        };
        let kind = if picture.starts_with(&[0xff, 0xd8]) {
            "image/jpeg"
        } else {
            "image/png"
        };
        Some(Reply {
            keep: true,
            ..Reply::new(kind, picture)
        })
    }

    /// Riot's own recommendations for a champion, outside champion select.
    fn runes(&self, champion: &str, position: &str) -> Option<Value> {
        let champion: i64 = champion.parse().ok()?;
        let (position, map) = match position {
            "ARAM" => ("NONE", 12),
            role if profile::ROLES.contains(&role) => (role, 11),
            _ => return None,
        };
        let pages = self.lcu().rune_pages(champion, position, map)?;
        Some(pages.iter().map(RunePage::describe).collect())
    }

    /// Saves a rune page, and the summoner spells too if champion select is open.
    fn save_setup(&self, wanted: &Value) -> Option<Value> {
        let champion = wanted["champion"].as_i64()?;
        let page = RunePage::from_window(&wanted["page"])?;
        let name = self.catalog()?["champion"][champion.to_string()]["name"].clone();
        let note = companion::save_setup(self.lcu(), champion, name.as_str()?, &page);
        Some(json!({"note": note}))
    }

    /// Answers a found match, after a click only.
    fn answer_ready(&self, wanted: &Value) -> Option<Value> {
        let answer = match wanted["answer"].as_str()? {
            "accept" => "accept",
            "decline" => "decline",
            _ => return None,
        };
        let path = format!("/lol-matchmaking/v1/ready-check/{answer}");
        self.lcu().request("POST", &path, "").map(|_| json!({}))
    }

    fn swap_with_bench(&self, wanted: &Value) -> Option<Value> {
        let champion = wanted["champion"].as_u64()?;
        let path = format!("/lol-champ-select/v1/session/bench/swap/{champion}");
        self.lcu().request("POST", &path, "").map(|_| json!({}))
    }

    fn item_sets(&self) -> Option<Value> {
        Some(itemsets::describe(&self.stored_item_sets()?.1))
    }

    /// The address of the player's item sets, and what is in it.
    fn stored_item_sets(&self) -> Option<(String, Value)> {
        let id = self.lcu().account()?["summonerId"].as_u64()?;
        let path = format!("/lol-item-sets/v1/item-sets/{id}/sets");
        let sets = self.lcu().get(&path)?;
        sets["itemSets"].is_array().then_some((path, sets))
    }

    /// Changes one of our sets, and reads the result back to make sure that the player's own sets
    /// are all still there.
    fn change_item_sets(&self, change: impl FnOnce(&Value) -> Option<Value>) -> Option<Value> {
        let lcu = self.lcu();
        let _alone = lcu.saving.lock().unwrap_or_else(PoisonError::into_inner);
        let (path, before) = self.stored_item_sets()?;
        let wanted = change(&before)?;
        lcu.request("PUT", &path, &wanted.to_string())?;
        // It was sent. Without an answer to the question what is there now, the page says so.
        let Some(after) = lcu.get(&path) else {
            return Some(json!({"sets": itemsets::describe(&wanted), "saved": false}));
        };
        if !itemsets::kept_the_rest(&before, &after) {
            // Puts back what was there. League should never get this far.
            let restored = lcu.request("PUT", &path, &before.to_string()).is_some();
            return (!restored).then(
                || json!({"sets": itemsets::describe(&after), "saved": false, "lost": true}),
            );
        }
        let sets = itemsets::describe(&after);
        Some(json!({"sets": sets, "saved": sets == itemsets::describe(&wanted)}))
    }

    /// The user's own count from the `stats` program, if there is one.
    fn statistics(&self) -> Value {
        shell::data_folder()
            .and_then(|folder| fs::read(folder.join("statistics.json")).ok())
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            .filter(|statistics| statistics["format"] == 1)
            .unwrap_or_else(|| json!({"matches": 0}))
    }

    fn change_setting(&self, change: &Value) -> Option<Value> {
        let name = change["name"].as_str()?;
        // The tray menu may have changed it already, and the commands below switch back and forth.
        if self.settings()[name] == change["value"] {
            return Some(self.settings());
        }
        let value = change["value"].as_str().unwrap_or("");
        let panel = Panel::ALL
            .iter()
            .position(|panel| name.strip_prefix("panel_") == Some(panel.name()));
        if let Some(panel) = panel {
            self.command(tray::ID_PANEL + panel)?;
            return Some(self.settings());
        }
        let id = match name {
            "enabled" => tray::ID_ENABLED,
            "companion" => tray::ID_COMPANION,
            "autostart" => tray::ID_AUTOSTART,
            "updates" => tray::ID_UPDATES,
            "colour" => tray::ID_COLOUR + Colour::ALL.iter().position(|c| c.name() == value)?,
            "shape" => tray::ID_SHAPE + Shape::ALL.iter().position(|s| s.name() == value)?,
            _ => return None,
        };
        self.command(id)?;
        Some(self.settings())
    }

    /// Does the same as a choice in the tray menu, and waits until it is done.
    fn command(&self, id: usize) -> Option<Value> {
        // SAFETY: sends plain numbers to our own window. The result is not needed.
        let sent = unsafe {
            SendMessageTimeoutW(
                self.owner as HWND,
                WM_COMMAND,
                id,
                0,
                SMTO_ABORTIFHUNG,
                2000,
                null_mut(),
            )
        };
        (sent != 0).then(|| json!({}))
    }

    /// What League is doing, and the two things that the window must know about updates.
    fn live(&self) -> Value {
        let mut live = self.companion.view().describe();
        live["update"] = json!(self.updater.found());
        live["show_update"] = json!(self.updater.take_show());
        live
    }

    fn settings(&self) -> Value {
        let config = shell::load_config();
        json!({
            "panel_runes": config.panel(Panel::Runes).shown,
            "panel_numbers": config.panel(Panel::Numbers).shown,
            "panel_timers": config.panel(Panel::Timers).shown,
            "enabled": config.enabled,
            "companion": config.companion,
            "autostart": shell::starts_with_windows(),
            "colour": config.colour.name(),
            "colours": Colour::ALL.map(Colour::name),
            "shape": config.shape.name(),
            "shapes": Shape::ALL.map(Shape::name),
            "updates": config.updates,
            "update": self.updater.describe(),
            "version": env!("CARGO_PKG_VERSION"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only. Nothing in the account changes.
    #[test]
    #[ignore = "needs a running League client"]
    fn talks_to_the_real_client() {
        let companion = Arc::new(Companion::new(null_mut(), true));
        let updater = Arc::new(Updater::new(null_mut(), companion.clone()));
        let api = Api::new(companion, updater, null_mut());
        let get = |path: &str| {
            let reply = api.answer("GET", path, b"");
            assert!(reply.found, "{path}");
            reply
        };
        let read = |path: &str| serde_json::from_slice::<Value>(&get(path).body).unwrap();
        let me = read("/api/profile");
        assert_eq!(me["state"], "on", "League is not running");
        let matches = me["matches"].as_array().unwrap();
        println!("ranks: {}\nmatches: {}", me["ranks"], matches.len());
        let latest = matches.iter().find(|one| one["custom"] == false).unwrap();
        println!("latest: {latest}");
        let puuid = me["puuid"].as_str().unwrap();
        let detail = read(&format!("/api/match/{}/{puuid}", latest["id"]));
        println!(
            "minutes: {}, events: {}",
            detail["lead"].as_array().unwrap().len(),
            detail["events"].as_array().unwrap().len()
        );
        for (kind, id) in [
            ("champion", &latest["champion"]),
            ("item", &latest["items"][0]),
            ("rune", &latest["keystone"]),
            ("style", &latest["style"]),
            ("spell", &latest["spells"][0]),
            ("profile", &me["icon"]),
            ("splash", &latest["champion"]),
        ] {
            assert!(get(&format!("/img/{kind}/{id}")).body.len() > 100, "{kind}");
        }
        let other = &detail["teams"][0]["players"][0];
        let other = read(&format!(
            "/api/profile/{}",
            other["puuid"].as_str().unwrap()
        ));
        println!(
            "another player: {} matches",
            other["matches"].as_array().unwrap().len()
        );
        assert!(!api.answer("GET", "/img/champion/../../x", b"").found);
        assert!(!api.answer("GET", "/api/profile/a%2fb", b"").found);
        api.lcu().enable(false);
        let stored = read("/api/profile");
        assert_eq!(stored["state"], "off");
        assert_eq!(stored["name"], me["name"]);
        assert!(stored["matches"].as_array().unwrap().len() >= matches.len());
        assert!(api.lcu().account().is_none(), "asked while off");
    }
}
