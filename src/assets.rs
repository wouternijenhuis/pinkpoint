//! Names and pictures of the game. League sends them once, and after that they come from this PC.

use crate::lcu::{Lcu, now};
use crate::shell;
use pinkpoint::profile;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, UNIX_EPOCH};

const PICTURES: [&str; 8] = [
    "champion", "item", "rune", "style", "spell", "profile", "splash", "ability",
];

struct Names {
    /// When League did not answer.
    failed: Instant,
    /// Whether League answered. If not, this is the copy from disk, and League is asked again.
    fresh: bool,
    catalog: Option<Arc<Value>>,
}

pub struct Assets {
    lcu: Arc<Lcu>,
    catalog: Mutex<Option<Names>>,
    /// When the patch came. Older pictures and champions are asked for again.
    since: AtomicI64,
    /// Whether everything was fetched since the start.
    ahead: AtomicBool,
}

impl Assets {
    pub fn new(lcu: Arc<Lcu>) -> Self {
        Self {
            lcu,
            catalog: Mutex::new(None),
            since: AtomicI64::new(0),
            ahead: AtomicBool::new(false),
        }
    }

    /// Kept on disk as well, so stored matches are readable while League is closed.
    pub fn catalog(&self) -> Option<Arc<Value>> {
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
        let mut answer = self.ask_catalog();
        let fresh = answer.is_some();
        if let Some(catalog) = &mut answer {
            // Pictures and champions can change with a patch. The old ones stay until then.
            let same = stored
                .as_ref()
                .filter(|old| old["patch"] == catalog["patch"]);
            catalog["since"] = same.map_or_else(|| json!(now()), |old| old["since"].clone());
            let _ = fs::create_dir_all(&folder);
            let _ = fs::write(&file, catalog.to_string());
        }
        let catalog = answer.or(stored).map(Arc::new);
        let since = catalog.as_ref().and_then(|all| all["since"].as_i64());
        self.since.store(since.unwrap_or(0), Ordering::SeqCst);
        // Asking is slow only when League should answer and does not. While it is off or closed,
        // nothing is remembered, so the names are there as soon as it is back.
        *held = (fresh || self.lcu.reachable()).then(|| Names {
            failed: Instant::now(),
            fresh,
            catalog: catalog.clone(),
        });
        catalog
    }

    fn ask_catalog(&self) -> Option<Value> {
        let lcu = &self.lcu;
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

    pub fn champion(&self, id: u32) -> Option<Value> {
        let folder = shell::data_folder()?.join("champions");
        let file = folder.join(format!("{id}.json"));
        let known = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok());
        if known.is_some() && self.is_current(&file) {
            return known;
        }
        let path = format!("/lol-game-data/assets/v1/champions/{id}.json");
        let answer = self.lcu.get(&path);
        let Some(champion) = answer.as_ref().and_then(profile::champion) else {
            return known;
        };
        let _ = fs::create_dir_all(&folder);
        let _ = fs::write(&file, champion.to_string());
        Some(champion)
    }

    /// Whether a file is from after the last patch.
    fn is_current(&self, file: &Path) -> bool {
        let written = fs::metadata(file).and_then(|file| file.modified()).ok();
        let written = written.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        written.is_some_and(|at| at.as_millis() as i64 >= self.since.load(Ordering::SeqCst))
    }

    /// Fetches what was not needed yet, so it is there while League is closed. The large art only
    /// for the champions in `played`. Stops when `go_on` says so.
    pub fn fetch_ahead(&self, played: impl Iterator<Item = u64>, go_on: impl Fn() -> bool) {
        if self.ahead.load(Ordering::SeqCst) {
            return;
        }
        let Some(catalog) = self.catalog() else {
            return;
        };
        let mut wanted: Vec<(&str, u32)> = Vec::new();
        for kind in ["champion", "item", "rune", "style", "spell"] {
            let ids = catalog[kind].as_object().into_iter().flatten();
            wanted.extend(ids.filter_map(|(id, _)| Some((kind, id.parse().ok()?))));
        }
        let mut played: Vec<u32> = played.filter_map(|id| id.try_into().ok()).collect();
        played.sort_unstable();
        played.dedup();
        wanted.extend(played.into_iter().map(|id| ("splash", id)));
        let champions = catalog["champion"].as_object().into_iter().flatten();
        for id in champions.filter_map(|(id, _)| id.parse::<u32>().ok()) {
            // Other modes have copies of champions, with high numbers.
            if (1..3000).contains(&id) {
                wanted.extend((0..5).map(|place| ("ability", id * 10 + place)));
            }
        }
        for (index, (kind, id)) in wanted.into_iter().enumerate() {
            if index % 20 == 0 && !go_on() {
                return;
            }
            self.picture(kind, id);
        }
        self.ahead.store(true, Ordering::SeqCst);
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

    pub fn picture(&self, kind: &str, id: u32) -> Option<Vec<u8>> {
        if !PICTURES.contains(&kind) {
            return None;
        }
        let folder = shell::data_folder()?.join("images").join(kind);
        let file = folder.join(id.to_string());
        let known = fs::read(&file).ok();
        if known.is_some() && self.is_current(&file) {
            return known;
        }
        let path = self.picture_path(kind, id);
        let Some(picture) = path.and_then(|path| self.lcu.bytes("GET", &path, "")) else {
            return known;
        };
        let _ = fs::create_dir_all(&folder);
        let _ = fs::write(&file, &picture);
        Some(picture)
    }
}
