//! Answers what the page in the window asks for. Runs on worker threads.

use crate::assets::Assets;
use crate::companion::{self, Companion};
use crate::http::Failure;
use crate::lcu::{Lcu, now};
use crate::updater::{self, Updater};
use crate::{counter, saved, shell, tray};
use pinkpoint::art::Colour;
use pinkpoint::config::{Hotkey, Panel, SIZES, SOLIDS, Shape, usable_key};
use pinkpoint::league::{self, RunePage};
use pinkpoint::plans::Plans;
use pinkpoint::store::Store;
use pinkpoint::{itemsets, players, profile, statistics};
use serde_json::{Value, json};
use std::fs;
use std::path::PathBuf;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::UNIX_EPOCH;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COMMAND,
};

/// Everything that the page itself consists of.
const FILES: [(&str, &str, &str); 21] = [
    ("", HTML, include_str!("../ui/index.html")),
    ("app.css", CSS, include_str!("../ui/app.css")),
    ("app.js", JS, include_str!("../ui/app.js")),
    ("core.js", JS, include_str!("../ui/core.js")),
    ("accounts.js", JS, include_str!("../ui/accounts.js")),
    ("chart.js", JS, include_str!("../ui/chart.js")),
    ("home.js", JS, include_str!("../ui/home.js")),
    ("now.js", JS, include_str!("../ui/now.js")),
    ("scout.js", JS, include_str!("../ui/scout.js")),
    ("coach.js", JS, include_str!("../ui/coach.js")),
    ("progress.js", JS, include_str!("../ui/progress.js")),
    ("matches.js", JS, include_str!("../ui/matches.js")),
    ("match.js", JS, include_str!("../ui/match.js")),
    ("champions.js", JS, include_str!("../ui/champions.js")),
    ("tiers.js", JS, include_str!("../ui/tiers.js")),
    ("duos.js", JS, include_str!("../ui/duos.js")),
    ("patch.js", JS, include_str!("../ui/patch.js")),
    ("players.js", JS, include_str!("../ui/players.js")),
    ("builds.js", JS, include_str!("../ui/builds.js")),
    ("plan.js", JS, include_str!("../ui/plan.js")),
    ("settings.js", JS, include_str!("../ui/settings.js")),
];
const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";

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
        }
    }

    fn lcu(&self) -> &Arc<Lcu> {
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
        let raw = body;
        let body = || serde_json::from_slice::<Value>(raw).ok();
        match (method, parts) {
            ("GET", ["api", "catalog"]) => {
                self.assets().catalog().map(|catalog| (*catalog).clone())
            }
            ("GET", ["api", "profile"]) => Some(self.own_profile()),
            ("GET", ["api", "accounts", "all"]) => Some(self.all_accounts()),
            ("GET", ["api", "accounts", puuid]) if is_puuid(puuid) => self.saved_profile(puuid),
            ("POST", ["api", "accounts", puuid, "remove"]) if is_puuid(puuid) => {
                self.lcu().forget_account(puuid).map(|()| json!({}))
            }
            ("GET", ["api", "profile", puuid]) if is_puuid(puuid) => self.profile(puuid),
            ("GET", ["api", "match", id, puuid]) if is_puuid(puuid) => {
                self.lcu().detail(id.parse().ok()?, puuid)
            }
            ("GET", ["api", "live"]) => Some(self.live()),
            ("GET", ["api", "champion", id]) => self.assets().champion(id.parse().ok()?),
            ("GET", ["api", "mastery", puuid]) if is_puuid(puuid) => self.mastery(puuid),
            ("GET", ["api", "players"]) => {
                players::followed(&data_file(FOLLOWED)?).map(Value::Array)
            }
            ("GET", ["api", "players", "recent"]) => {
                Some(json!(saved::recent(&self.lcu().accounts())))
            }
            ("POST", ["api", "players"]) => follow(&body()?),
            ("POST", ["api", "players", "find"]) => self.find_player(&body()?),
            ("GET", ["api", "ladder", queue, tier, from]) => {
                self.ladder(queue, tier, from.parse().ok()?)
            }
            ("GET", ["api", "top", champion]) => top_builds(champion),
            ("GET", ["api", "changes"]) => counted_file(CHANGES),
            ("POST", ["api", "changes", "notes"]) => {
                shell::open_url(PATCH_NOTES);
                Some(json!({}))
            }
            ("GET", ["api", "statistics", known]) => Some(shown_statistics(known)),
            ("POST", ["api", "statistics"]) => take_statistics(raw).map(|()| json!({})),
            ("POST", ["api", "statistics", "own"]) => {
                fs::remove_file(data_file(SHARED)?).ok()?;
                Some(json!({}))
            }
            ("POST", ["api", "statistics", "show"]) => {
                let file = data_file(OWN).filter(|file| file.is_file())?;
                shell::show_file(&file);
                Some(json!({}))
            }
            ("GET", ["api", "counter"]) => Some(counter::describe()),
            ("GET", ["api", "runes", champion, position]) => self.runes(champion, position),
            ("GET", ["api", "itemsets", puuid]) if is_puuid(puuid) => self.item_sets(puuid),
            ("POST", ["api", "itemsets", puuid]) if is_puuid(puuid) => {
                self.change_item_set(puuid, body()?, "set")
            }
            ("POST", ["api", "itemsets", puuid, "remove"]) if is_puuid(puuid) => {
                self.change_item_set(puuid, body()?, "remove")
            }
            ("POST", ["api", "waiting", puuid]) if is_puuid(puuid) => {
                self.change_waiting(puuid, &body()?)
            }
            ("GET", ["api", "plan", champion]) => {
                let champion = champion.parse().ok()?;
                let mut plans = self.plans();
                // An empty answer would hide what is saved, and a new note would replace it.
                plans.load().then(|| plans.plan(champion))
            }
            ("POST", ["api", "plan", champion]) => {
                let (champion, change) = (champion.parse().ok()?, body()?);
                let mut plans = self.plans();
                plans.change(champion, &change)?;
                Some(plans.plan(champion))
            }
            ("POST", ["api", "goals"]) => self.set_goals(&body()?),
            ("POST", ["api", "older"]) => self.ask_older(),
            ("POST", ["api", "setup"]) => self.save_setup(&body()?),
            ("POST", ["api", "ready"]) => self.answer_ready(&body()?),
            ("POST", ["api", "bench"]) => self.swap_with_bench(&body()?),
            ("POST", ["api", "panels"]) => match body()?["action"].as_str()? {
                "move" => self.command(tray::ID_MOVE_PANELS),
                "stay" => self.command(tray::ID_PANELS_STAY),
                "back" => self.command(tray::ID_PANELS_BACK),
                _ => None,
            },
            ("POST", ["api", "lolalytics"]) => self.open_lolalytics(&body()?),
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

    /// Asks for matches from before League's own list, after a click only.
    fn ask_older(&self) -> Option<Value> {
        counter::ask_older(&self.lcu().known_match()?).map(|()| json!({}))
    }

    fn set_goals(&self, wanted: &Value) -> Option<Value> {
        let puuid = wanted["account"].as_str()?;
        self.own(puuid, |store| store.set_goals(&wanted["goals"]))??;
        Some(json!({}))
    }

    /// The account that is open, or else the last one that was. With the list of all accounts.
    fn own_profile(&self) -> Value {
        let lcu = self.lcu();
        if let Some((account, ids)) = counter::take_older() {
            self.own(&account, |store| store.set_older(ids.as_deref()));
        }
        let open = lcu.remember_account();
        let state = match (&open, lcu.enabled()) {
            (Some(_), _) => "on",
            (None, true) => "closed",
            _ => "off",
        };
        if let Some(open) = &open
            && (open["older"] != 0
                || (open["waiting"].as_array())
                    .is_some_and(|all| all.iter().any(|one| !one["problem"].is_string())))
        {
            lcu.catch_up(&self.companion.assets);
        }
        let mut shown = open
            .or_else(|| lcu.last_account())
            .unwrap_or_else(|| json!({"matches": []}));
        shown["state"] = json!(state);
        let mut accounts: Vec<Value> = lcu
            .accounts()
            .iter()
            .filter_map(|puuid| lcu.with_store(puuid, |store| summary(store))?)
            .collect();
        accounts.sort_by_key(|one| std::cmp::Reverse(one["seen"].as_i64()));
        shown["accounts"] = json!(accounts);
        shown
    }

    /// One of the user's own accounts that is not open.
    fn saved_profile(&self, puuid: &str) -> Option<Value> {
        self.own(puuid, |_| ())?;
        let mut shown = self.lcu().saved_account(puuid)?;
        shown["state"] = json!("closed");
        Some(shown)
    }

    /// The matches of all the user's accounts, each with its `owner`.
    fn all_accounts(&self) -> Value {
        let mut matches: Vec<Value> = Vec::new();
        for puuid in self.lcu().accounts() {
            let own = self.own(&puuid, |store| store.matches());
            for mut one in own.unwrap_or_default() {
                one["owner"] = json!(puuid);
                matches.push(one);
            }
        }
        matches.sort_by_key(|one| std::cmp::Reverse((one["at"].as_i64(), one["id"].as_i64())));
        // Two accounts can have played the same match. The page needs a number for each line, and
        // finds the match by the whole part.
        let mut same = 0;
        for index in 1..matches.len() {
            let id = matches[index]["id"].as_i64();
            let again = matches[index - 1]["id"].as_f64().map(f64::floor);
            same = if id.map(|id| id as f64) == again {
                same + 1
            } else {
                0
            };
            if let (Some(id), 1..) = (id, same) {
                matches[index]["id"] = json!(id as f64 + f64::from(same) / 16.0);
            }
        }
        json!({"all": true, "state": "closed", "matches": matches})
    }

    /// The profile of another player. Kept for when League is closed, unless they hide it.
    fn profile(&self, puuid: &str) -> Option<Value> {
        let name = format!("{puuid}/profile");
        let earlier = || {
            let (mut shown, at) = saved::recall(&name)?;
            shown["saved_at"] = json!(at);
            Some(shown)
        };
        let lcu = self.lcu();
        let Some(account) = lcu.get(&format!("/lol-summoner/v2/summoners/puuid/{puuid}")) else {
            return earlier();
        };
        if account["privacy"] == "PRIVATE" {
            if self.own(puuid, |_| ()).is_none() {
                saved::forget(puuid);
            }
            return Some(json!({"private": true}));
        }
        let ranks = lcu.get(&format!("/lol-ranked/v1/ranked-stats/{puuid}"));
        let mut shown = profile::person(&account, &ranks.unwrap_or_default());
        shown["state"] = json!("other");
        let Some(mut matches) = lcu.recent_matches(puuid) else {
            let before = saved::recall(&name).map(|(before, _)| before["matches"].clone());
            shown["matches"] = before.unwrap_or_else(|| json!([]));
            return Some(shown);
        };
        // Riot only allows custom games to be shown to those who played them.
        matches.retain(|one| one["custom"] != true);
        shown["matches"] = json!(matches);
        saved::keep(&name, &shown);
        let mut keep = lcu.accounts();
        let followed = data_file(FOLLOWED).and_then(|file| players::followed(&file));
        // Without the list, nobody is forgotten.
        if let Some(followed) = followed {
            keep.extend(
                followed
                    .iter()
                    .filter_map(|one| Some(one["puuid"].as_str()?.to_owned())),
            );
            saved::tidy(&keep);
        }
        Some(shown)
    }

    /// The account with a Riot ID, on the server of the open account.
    fn find_player(&self, wanted: &Value) -> Option<Value> {
        let Some((name, tag)) = players::riot_id(wanted["id"].as_str()?) else {
            return Some(json!({"problem": "form"}));
        };
        let (name, tag) = (players::encode(name), players::encode(tag));
        let path = format!("/lol-summoner/v1/alias/lookup?gameName={name}&tagLine={tag}");
        if !self.lcu().enabled() {
            return Some(json!({"problem": "off"}));
        }
        let found = match self.lcu().ask(&path) {
            Ok(found) => found,
            // Too many questions at once says nothing about the player.
            Err(Failure::Status(status)) if (400..500).contains(&status) && status != 429 => {
                Value::Null
            }
            Err(_) if self.lcu().account().is_none() => return Some(json!({"problem": "closed"})),
            Err(_) => return None,
        };
        Some(
            match found["puuid"].as_str().filter(|puuid| is_puuid(puuid)) {
                Some(puuid) => json!({"puuid": puuid}),
                None => json!({"problem": "none"}),
            },
        )
    }

    /// Fifty players of the ladder that League itself shows.
    fn ladder(&self, queue: &str, tier: &str, from: usize) -> Option<Value> {
        if !players::QUEUES.contains(&queue) || !players::TIERS.contains(&tier) {
            return None;
        }
        let lcu = self.lcu();
        let name = format!("ladder/{queue}-{tier}-{from}");
        let Some(answer) = lcu.get(&format!("/lol-ranked/v1/apex-leagues/{queue}/{tier}")) else {
            let (mut shown, at) = saved::recall(&name)?;
            shown["saved_at"] = json!(at);
            return Some(shown);
        };
        let (mut page, all) = players::ladder(&answer, from)?;
        let ids: Vec<String> = page
            .iter()
            .filter_map(|one| one["summoner"].as_u64())
            .map(|id| id.to_string())
            .collect();
        let names = lcu.get(&format!(
            "/lol-summoner/v2/summoners?ids=%5B{}%5D",
            ids.join(",")
        ));
        let named = names.is_some();
        players::with_names(&mut page, &names.unwrap_or_default());
        let shown = json!({"players": page, "all": all});
        if named {
            saved::keep(&name, &shown);
        }
        Some(shown)
    }

    fn mastery(&self, puuid: &str) -> Option<Value> {
        self.lcu()
            .mastery(puuid)
            .or_else(|| Some(saved::recall(&format!("{puuid}/mastery"))?.0))
    }

    fn assets(&self) -> &Assets {
        &self.companion.assets
    }

    fn picture(&self, kind: &str, id: &str) -> Option<Reply> {
        let picture = self.assets().picture(kind, id.parse().ok()?)?;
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

    fn plans(&self) -> MutexGuard<'_, Plans> {
        self.companion.plans()
    }

    /// Riot's own recommendations for a champion, outside champion select.
    fn runes(&self, champion: &str, position: &str) -> Option<Value> {
        let champion: i64 = champion.parse().ok()?;
        let (position, map) = match position {
            "ARAM" => ("NONE", 12),
            role if profile::ROLES.contains(&role) => (role, 11),
            _ => return None,
        };
        let pages = self
            .lcu()
            .rune_pages(champion, position, map)
            .or_else(|| Lcu::saved_rune_pages(champion, position, map))?;
        Some(pages.iter().map(RunePage::describe).collect())
    }

    /// Saves a rune page, and the summoner spells too if champion select is open. The page waits if
    /// its account is not open.
    fn save_setup(&self, wanted: &Value) -> Option<Value> {
        let champion = wanted["champion"].as_i64()?;
        let page = RunePage::from_window(&wanted["page"])?;
        let name = self.assets().catalog()?["champion"][champion.to_string()]["name"].clone();
        let account = wanted["account"].as_str()?;
        if self.lcu().is_open(account) {
            let note = companion::save_setup(self.lcu(), champion, name.as_str()?, &page);
            return Some(json!({"note": note}));
        }
        let change = json!({"id": "runes", "kind": "runes", "at": now(), "champion": champion,
            "name": name.as_str()?, "page": wanted["page"]});
        self.own(account, |store| store.wait_with(change))?;
        Some(json!({"waiting": true}))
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

    /// The page of a matchup, or else that of the champion that is played now.
    fn open_lolalytics(&self, wanted: &Value) -> Option<Value> {
        if wanted["enemy"].is_null() {
            return self.command(tray::ID_LOLALYTICS);
        }
        let catalog = self.assets().catalog()?;
        let alias = |key: &str| {
            let id = wanted[key].as_u64()?.to_string();
            catalog["champion"][id]["alias"].as_str()
        };
        shell::open_url(&league::lolalytics_url(
            alias("champion")?,
            Some(alias("enemy")?),
        ));
        Some(json!({}))
    }

    /// As League has them, or as they were with the changes that wait.
    fn item_sets(&self, puuid: &str) -> Option<Value> {
        let (sets, at) = match self.lcu().stored_item_sets(puuid) {
            Some((_, sets)) => (itemsets::describe(&sets), None),
            None => {
                let (sets, at) = self.saved_item_sets(puuid)?;
                let sets = itemsets::describe(&sets);
                // Without a copy it is not known which sets there are.
                if at.is_none() && sets == json!([]) {
                    return None;
                }
                (sets, at)
            }
        };
        self.plans().follow(&sets);
        Some(json!({"sets": sets, "saved_at": at}))
    }

    /// `None` if this is not one of the user's accounts.
    fn saved_item_sets(&self, puuid: &str) -> Option<(Value, Option<i64>)> {
        let (sets, at) = saved::recall(&format!("{puuid}/itemsets")).map_or_else(
            || (json!({"itemSets": []}), None),
            |(sets, at)| (sets, Some(at)),
        );
        let waiting = self.own(puuid, |store| store.waiting())?;
        let changes = waiting.iter().filter(|one| one["kind"] != "runes");
        let sets = changes.fold(sets, |all, change| {
            itemsets::with_change(&all, change, now()).unwrap_or(all)
        });
        Some((sets, at))
    }

    /// Changes one of our sets in League, or lets the change wait until the account opens.
    fn change_item_set(&self, puuid: &str, mut set: Value, kind: &str) -> Option<Value> {
        let lcu = self.lcu();
        if lcu.is_open(puuid) {
            let answer = lcu.change_item_sets(puuid, |all| match kind {
                "remove" => itemsets::without_set(all, set["uid"].as_str()?, now()),
                _ => Some(itemsets::with_set(all, &set, now())?.0),
            })?;
            if let Some(uid) = set["uid"].as_str() {
                self.own(puuid, |store| store.stop_waiting(uid, None));
            }
            self.plans().follow(&answer["sets"]);
            return Some(answer);
        }
        let (before, _) = self.saved_item_sets(puuid)?;
        let waiting = self.own(puuid, |store| store.waiting())?;
        let is_new = |uid: &Value| {
            let made = waiting.iter().find(|one| one["id"] == *uid);
            made.is_some_and(|one| one["set"]["new"] == true)
        };
        let after = if kind == "remove" {
            let after = itemsets::without_set(&before, set["uid"].as_str()?, now())?;
            if is_new(&set["uid"]) {
                // League never had it.
                self.own(puuid, |store| {
                    store.stop_waiting(set["uid"].as_str().unwrap_or(""), None);
                })?;
                return Some(json!({"sets": itemsets::describe(&after), "saved": true}));
            }
            after
        } else {
            set["new"] = json!(set["uid"].is_null() || is_new(&set["uid"]));
            let (after, uid) = itemsets::with_set(&before, &set, now())?;
            set["uid"] = json!(uid);
            after
        };
        let change = json!({"id": set["uid"], "kind": kind, "at": now(), "set": set});
        self.own(puuid, |store| store.wait_with(change))?;
        let sets = itemsets::describe(&after);
        self.plans().follow(&sets);
        Some(json!({"sets": sets, "saved": true, "waiting": true}))
    }

    /// Reads or changes what is stored about one of the user's own accounts.
    fn own<T>(&self, puuid: &str, action: impl FnOnce(&mut Store) -> T) -> Option<T> {
        let lcu = self.lcu();
        lcu.accounts()
            .iter()
            .any(|one| one == puuid)
            .then(|| lcu.with_store(puuid, action))?
    }

    /// Cancels a change that waits for League, or tries it once more.
    fn change_waiting(&self, puuid: &str, wanted: &Value) -> Option<Value> {
        let id = wanted["id"].as_str()?;
        let again = wanted["again"] == true;
        self.own(puuid, |store| {
            if again {
                store.try_waiting_again(id);
            } else {
                store.stop_waiting(id, None);
            }
        })?;
        Some(json!({}))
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
        // The size, the see-through level and the hotkeys are choices from a list.
        let choice = |start: &str, all: &[i32], id: usize| {
            let name = name.strip_prefix(start)?;
            let panel = Panel::ALL.iter().position(|panel| panel.name() == name)?;
            let step = all.iter().position(|one| one.to_string() == value)?;
            Some(id + panel * all.len() + step)
        };
        let hotkey = || {
            let name = name.strip_prefix("hotkey_")?;
            let hotkey = Hotkey::ALL.iter().position(|one| one.name() == name)?;
            let key = value.chars().next();
            if key.is_some_and(|key| !usable_key(key)) || value.len() > 1 {
                return None;
            }
            Some(tray::ID_HOTKEY + hotkey * 256 + key.map_or(0, |key| key as usize))
        };
        let id = choice("size_", &SIZES, tray::ID_SIZE)
            .or_else(|| choice("solid_", &SOLIDS, tray::ID_SOLID))
            .or_else(hotkey);
        if let Some(id) = id {
            self.command(id)?;
            return Some(self.settings());
        }
        let id = match name {
            "enabled" => tray::ID_ENABLED,
            "companion" => tray::ID_COMPANION,
            "autostart" => tray::ID_AUTOSTART,
            "updates" => tray::ID_UPDATES,
            "counting" => tray::ID_COUNTING,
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
        let mut settings = json!({
            "sizes": SIZES,
            "solids": SOLIDS,
            "enabled": config.enabled,
            "companion": config.companion,
            "autostart": shell::starts_with_windows(),
            "colour": config.colour.name(),
            "colours": Colour::ALL.map(Colour::name),
            "shape": config.shape.name(),
            "shapes": Shape::ALL.map(Shape::name),
            "updates": config.updates,
            "counting": config.counting,
            "update": self.updater.describe(),
            "version": env!("CARGO_PKG_VERSION"),
        });
        for panel in Panel::ALL {
            let (name, choice) = (panel.name(), config.panel(panel));
            settings[format!("panel_{name}")] = json!(choice.shown);
            settings[format!("size_{name}")] = json!(choice.size.to_string());
            settings[format!("solid_{name}")] = json!(choice.solid.to_string());
        }
        for (hotkey, key) in Hotkey::ALL.iter().zip(config.hotkeys) {
            let name = hotkey.name();
            settings[format!("hotkey_{name}")] = json!(key.map(String::from).unwrap_or_default());
            settings[format!("taken_{name}")] = json!(key.is_some_and(shell::is_hotkey_taken));
        }
        settings
    }
}

/// The user's own count from the `stats` program.
const OWN: &str = "statistics.json";
/// A count that somebody else made. It goes before the user's own until it is removed.
const SHARED: &str = "statistics-shared.json";

/// Written by the `stats` program too: builds from the top of the ladder, and what a patch changed.
const TOP_BUILDS: &str = "top-builds.json";
const CHANGES: &str = "patch-changes.json";
const FOLLOWED: &str = "players.json";
/// Riot changes how the address of a single patch looks, so this is the list of them.
const PATCH_NOTES: &str = "https://www.leagueoflegends.com/en-us/news/tags/patch-notes/";

/// What the list of accounts shows.
fn summary(store: &Store) -> Option<Value> {
    let mut one = store.profile()?;
    let matches = store.matches();
    one["matches"] = json!(matches.len());
    let last = matches.first().and_then(|one| one["at"].as_i64());
    one["seen"] = json!(store.seen().or(last));
    one["waiting"] = json!(store.waiting().len());
    Some(one)
}

fn follow(wanted: &Value) -> Option<Value> {
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let file = data_file(FOLLOWED)?;
    players::follow(&file, &wanted["player"], wanted["follow"].as_bool()?).map(Value::Array)
}

fn counted_file(name: &str) -> Option<Value> {
    let all: Value = serde_json::from_slice(&fs::read(data_file(name)?).ok()?).ok()?;
    (all["format"] == 1).then_some(all)
}

/// By role. Without a file or a match on this champion, there are no roles.
fn top_builds(champion: &str) -> Option<Value> {
    let champion: u32 = champion.parse().ok()?;
    let mut all = counted_file(TOP_BUILDS).unwrap_or_default();
    let mut roles = all["builds"][champion.to_string()].take();
    // Nothing removes old ones while the counting is off.
    players::drop_old(&mut roles, now());
    Some(json!({"known": all["updated"].is_u64(), "platform": all["platform"], "roles": roles}))
}

fn data_file(name: &str) -> Option<PathBuf> {
    Some(shell::data_folder()?.join(name))
}

/// `known` is the version that the window has already. The file is a few megabytes, so it is only
/// sent again when it is another one.
fn shown_statistics(known: &str) -> Value {
    let written = |name: &str| {
        let file = data_file(name)?;
        let at = fs::metadata(&file).ok()?.modified().ok()?;
        let at = at.duration_since(UNIX_EPOCH).ok()?.as_millis();
        Some((file, format!("{name}-{at}")))
    };
    let own = written(OWN);
    let has_own = own.is_some();
    let shared = written(SHARED);
    let is_shared = shared.is_some();
    let read = || {
        let (file, version) = shared.or(own)?;
        let version = format!("{version}-{has_own}");
        if version == known {
            return Some(json!({"same": true}));
        }
        let mut all: Value = serde_json::from_slice(&fs::read(file).ok()?).ok()?;
        if all["format"] != 1 {
            return None;
        }
        all["version"] = json!(version);
        all["shared"] = json!(is_shared);
        all["own"] = json!(has_own);
        Some(all)
    };
    read().unwrap_or_else(|| json!({"matches": 0, "shared": is_shared}))
}

fn take_statistics(text: &[u8]) -> Option<()> {
    let all = statistics::read(text)?;
    let file = data_file(SHARED)?;
    let copy = file.with_extension("new");
    fs::create_dir_all(file.parent()?).ok()?;
    fs::write(&copy, all.to_string()).ok()?;
    fs::rename(copy, file).ok()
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
