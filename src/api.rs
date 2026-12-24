//! Answers what the page in the window asks for. Runs on worker threads.

use crate::companion::{Companion, View};
use crate::lcu::Lcu;
use crate::{shell, tray};
use pinkpoint::art::Colour;
use pinkpoint::config::Shape;
use pinkpoint::profile;
use serde_json::{Value, json};
use std::fs;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COMMAND,
};

pub struct Reply {
    pub found: bool,
    pub kind: &'static str,
    pub body: Vec<u8>,
}

impl Reply {
    fn new(kind: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            found: true,
            kind,
            body: body.into(),
        }
    }

    fn missing() -> Self {
        Self {
            found: false,
            kind: "text/plain",
            body: Vec::new(),
        }
    }
}

pub struct Api {
    companion: Arc<Companion>,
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
    pub fn new(companion: Arc<Companion>, owner: HWND) -> Self {
        Self {
            companion,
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
            ("GET", [""]) => Some(Reply::new(
                "text/html; charset=utf-8",
                include_str!("../ui/index.html"),
            )),
            ("GET", ["app.css"]) => Some(Reply::new(
                "text/css; charset=utf-8",
                include_str!("../ui/app.css"),
            )),
            ("GET", ["app.js"]) => Some(Reply::new(
                "text/javascript; charset=utf-8",
                include_str!("../ui/app.js"),
            )),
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
            ("GET", ["api", "live"]) => Some(self.companion.view().describe()),
            ("POST", ["api", "runes"]) => self.save_runes(&body()?),
            ("POST", ["api", "lolalytics"]) => self.command(tray::ID_LOLALYTICS),
            ("GET", ["api", "settings"]) => Some(settings()),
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
        let file = shell::data_folder()?.join("catalog.json");
        let asset = |name: &str| {
            self.lcu()
                .get(&format!("/lol-game-data/assets/v1/{name}.json"))
        };
        let ask = || {
            Some(profile::catalog(
                &asset("champion-summary")?,
                &asset("items")?,
                &asset("perks")?,
                &self.lcu().get("/lol-perks/v1/styles")?,
                &asset("summoner-spells")?,
                &asset("queues")?,
            ))
        };
        let answer = ask();
        let fresh = answer.is_some();
        if let (Some(catalog), Some(folder)) = (&answer, file.parent()) {
            let _ = fs::create_dir_all(folder);
            let _ = fs::write(&file, catalog.to_string());
        }
        let catalog = answer
            .or_else(|| serde_json::from_slice(&fs::read(file).ok()?).ok())
            .map(Arc::new);
        // Asking is slow only when League should answer and does not. While it is off or closed,
        // nothing is remembered, so the names are there as soon as it is back.
        *held = (fresh || self.lcu().reachable()).then(|| Names {
            failed: Instant::now(),
            fresh,
            catalog: catalog.clone(),
        });
        catalog
    }

    fn picture(&self, kind: &str, id: &str) -> Option<Reply> {
        let id: u32 = id.parse().ok()?;
        if !["champion", "item", "rune", "style", "spell", "profile"].contains(&kind) {
            return None;
        }
        let folder = shell::data_folder()?.join("images").join(kind);
        let file = folder.join(id.to_string());
        let picture = if let Ok(picture) = fs::read(&file) {
            picture
        } else {
            let path = if kind == "profile" {
                format!("/lol-game-data/assets/v1/profile-icons/{id}.jpg")
            } else {
                self.catalog()?[kind][id.to_string()]["icon"]
                    .as_str()
                    .filter(|path| path.starts_with("/lol-game-data/assets/"))?
                    .to_owned()
            };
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
        Some(Reply::new(kind, picture))
    }

    /// `title` has to match too, in case the champion changed just before the click.
    fn save_runes(&self, wanted: &Value) -> Option<Value> {
        let View::Runes { id, pages, .. } = self.companion.view() else {
            return None;
        };
        let page = pages.get(usize::try_from(wanted["index"].as_u64()?).ok()?)?;
        if wanted["champion"] != id || wanted["title"] != page.title.as_str() {
            return None;
        }
        self.companion.save_runes(id, page.clone());
        Some(json!({}))
    }

    fn change_setting(&self, change: &Value) -> Option<Value> {
        let name = change["name"].as_str()?;
        // The tray menu may have changed it already, and the commands below switch back and forth.
        if settings()[name] == change["value"] {
            return Some(settings());
        }
        let value = change["value"].as_str().unwrap_or("");
        let id = match name {
            "enabled" => tray::ID_ENABLED,
            "companion" => tray::ID_COMPANION,
            "autostart" => tray::ID_AUTOSTART,
            "colour" => tray::ID_COLOUR + Colour::ALL.iter().position(|c| c.name() == value)?,
            "shape" => tray::ID_SHAPE + Shape::ALL.iter().position(|s| s.name() == value)?,
            _ => return None,
        };
        self.command(id)?;
        Some(settings())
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
}

fn settings() -> Value {
    let config = shell::load_config();
    json!({
        "enabled": config.enabled,
        "companion": config.companion,
        "autostart": shell::starts_with_windows(),
        "colour": config.colour.name(),
        "colours": Colour::ALL.map(Colour::name),
        "shape": config.shape.name(),
        "shapes": Shape::ALL.map(Shape::name),
        "version": env!("CARGO_PKG_VERSION"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads only. Nothing in the account changes.
    #[test]
    #[ignore = "needs a running League client"]
    fn talks_to_the_real_client() {
        let api = Api::new(Arc::new(Companion::new(null_mut(), true)), null_mut());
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
