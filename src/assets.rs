//! Names and pictures of the game. League sends them once, and after that they come from this PC.

use crate::lcu::Lcu;
use crate::shell;
use pinkpoint::profile;
use serde_json::{Value, json};
use std::fs;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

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
}

impl Assets {
    pub fn new(lcu: Arc<Lcu>) -> Self {
        Self {
            lcu,
            catalog: Mutex::new(None),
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
        if let Some(known) = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
        {
            return Some(known);
        }
        let answer = self
            .lcu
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

    pub fn picture(&self, kind: &str, id: u32) -> Option<Vec<u8>> {
        if !PICTURES.contains(&kind) {
            return None;
        }
        let folder = shell::data_folder()?.join("images").join(kind);
        let file = folder.join(id.to_string());
        if let Ok(picture) = fs::read(&file) {
            return Some(picture);
        }
        let path = self.picture_path(kind, id)?;
        let picture = self.lcu.bytes("GET", &path, "")?;
        let _ = fs::create_dir_all(&folder);
        let _ = fs::write(&file, &picture);
        Some(picture)
    }
}
