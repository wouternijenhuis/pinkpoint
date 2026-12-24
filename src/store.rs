//! What Pinkpoint remembers about one League account: matches, LP changes and its rune page.

use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

pub struct Store {
    file: PathBuf,
    data: Value,
}

impl Store {
    /// `None` if the account number is not usable as a file name.
    pub fn open(folder: &Path, puuid: &str) -> Option<Self> {
        let safe = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        if puuid.is_empty() || !puuid.chars().all(safe) {
            return None;
        }
        let file = folder.join(format!("{puuid}.json"));
        let text = fs::read(&file).ok();
        let read = text.as_deref().and_then(|text| {
            serde_json::from_slice::<Value>(text)
                .ok()
                .filter(Value::is_object)
        });
        if text.is_some() && read.is_none() {
            // Kept aside, because it may still be repaired by hand.
            let _ = fs::rename(&file, file.with_extension("damaged"));
        }
        let data = read.unwrap_or_else(|| json!({}));
        Some(Self { file, data })
    }

    /// Newest first, with the LP change where it is known.
    pub fn matches(&self) -> Vec<Value> {
        let mut matches: Vec<Value> = self.data["matches"]
            .as_object()
            .into_iter()
            .flat_map(|matches| matches.values().cloned())
            .collect();
        for one in &mut matches {
            let id = one["id"].to_string();
            one["lp"] = self.data["lp"][&id].clone();
            one["build"] = self.data["builds"][&id].clone();
            if let Some(more) = self.data["matchups"][&id].as_object() {
                for (key, value) in more {
                    one[key] = value.clone();
                }
            }
        }
        matches.sort_by_key(|one| std::cmp::Reverse(one["at"].as_i64()));
        matches
    }

    pub fn add_matches(&mut self, matches: Vec<Value>) {
        let before = self.data.clone();
        for one in matches {
            let id = one["id"].to_string();
            self.set("matches", &id, one);
        }
        self.save_if_changed(&before);
    }

    pub fn add_lp(&mut self, game: i64, change: i64) {
        let before = self.data.clone();
        self.set("lp", &game.to_string(), json!(change));
        self.save_if_changed(&before);
    }

    /// Matches whose lane opponent was never looked up, newest first.
    pub fn without_matchup(&self) -> Vec<i64> {
        self.matches()
            .iter()
            .filter(|one| one["custom"] != true && one["versus"].is_null())
            .filter_map(|one| one["id"].as_i64())
            .collect()
    }

    pub fn add_matchup(&mut self, game: i64, matchup: Value) {
        let before = self.data.clone();
        self.set("matchups", &game.to_string(), matchup);
        self.save_if_changed(&before);
    }

    /// The order of items and skills, which only somebody who watched the game knows.
    pub fn add_build(&mut self, game: i64, build: Value) {
        let before = self.data.clone();
        self.set("builds", &game.to_string(), build);
        self.save_if_changed(&before);
    }

    /// Ranks over time, oldest first. League does not tell the past, so this starts when the
    /// companion was first used.
    pub fn history(&self) -> Value {
        let history = &self.data["history"];
        if history.is_array() {
            history.clone()
        } else {
            json!([])
        }
    }

    pub fn add_ranks(&mut self, at: i64, ranks: &Value) {
        let before = self.data.clone();
        let mut history = self.history();
        if let Some(list) = history.as_array_mut()
            && list.last().is_none_or(|last| last["ranks"] != *ranks)
        {
            list.push(json!({"at": at, "ranks": ranks}));
        }
        self.data["history"] = history;
        self.save_if_changed(&before);
    }

    /// Name, icon and ranks, as last seen.
    pub fn profile(&self) -> Option<Value> {
        Some(self.data["profile"].clone()).filter(Value::is_object)
    }

    pub fn set_profile(&mut self, profile: Value) {
        let before = self.data.clone();
        self.data["profile"] = profile;
        self.save_if_changed(&before);
    }

    /// Number and name of the rune page that Pinkpoint made for this account.
    pub fn rune_page(&self) -> Option<(i64, String)> {
        let page = &self.data["rune_page"];
        Some((page["id"].as_i64()?, page["name"].as_str()?.to_owned()))
    }

    pub fn set_rune_page(&mut self, id: i64, name: &str) {
        let before = self.data.clone();
        self.data["rune_page"] = json!({"id": id, "name": name});
        self.save_if_changed(&before);
    }

    fn set(&mut self, group: &str, key: &str, value: Value) {
        if !self.data[group].is_object() {
            self.data[group] = json!({});
        }
        self.data[group][key] = value;
    }

    /// Writes a new file first, so a crash never leaves half a file behind.
    fn save_if_changed(&self, before: &Value) {
        if self.data == *before {
            return;
        }
        if let Some(folder) = self.file.parent() {
            let _ = fs::create_dir_all(folder);
        }
        let new = self.file.with_extension("new");
        if fs::write(&new, self.data.to_string()).is_ok() {
            let _ = fs::rename(&new, &self.file);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("pinkpoint-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn remembers_everything_and_sorts_matches() {
        let folder = folder("remembers");
        let mut store = Store::open(&folder, "abc-1").unwrap();
        store.add_matches(vec![json!({"id": 1, "at": 10}), json!({"id": 2, "at": 20})]);
        store.add_matches(vec![json!({"id": 2, "at": 20}), json!({"id": 3, "at": 30})]);
        store.add_lp(2, -10);
        store.set_profile(json!({"name": "Me"}));
        store.set_rune_page(7, "Malphite - Arcane Comet");

        let store = Store::open(&folder, "abc-1").unwrap();
        let matches = store.matches();
        assert_eq!(
            matches
                .iter()
                .map(|m| m["id"].as_i64().unwrap())
                .collect::<Vec<_>>(),
            [3, 2, 1]
        );
        assert_eq!(store.profile().unwrap()["name"], "Me");
        assert_eq!(matches[1]["lp"], -10);
        assert_eq!(matches[0]["lp"], Value::Null);
        assert_eq!(
            store.rune_page(),
            Some((7, "Malphite - Arcane Comet".into()))
        );
        assert!(Store::open(&folder, "other").unwrap().matches().is_empty());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn adds_what_was_learned_later() {
        let folder = folder("later");
        let mut store = Store::open(&folder, "abc").unwrap();
        store.add_matches(vec![
            json!({"id": 1, "at": 10, "custom": false}),
            json!({"id": 2, "at": 20, "custom": true}),
        ]);
        assert_eq!(store.without_matchup(), [1]);
        store.add_matchup(1, json!({"versus": 17, "role": "TOP"}));
        store.add_build(1, json!({"skills": "QWE"}));
        // Seeing the match again keeps both.
        store.add_matches(vec![json!({"id": 1, "at": 10, "custom": false})]);
        assert!(store.without_matchup().is_empty());
        assert_eq!(store.matches()[1]["versus"], 17);
        assert_eq!(store.matches()[1]["build"]["skills"], "QWE");
        for (at, lp) in [(1, 10), (2, 10), (3, 32)] {
            store.add_ranks(at, &json!([{"lp": lp}]));
        }
        let history = Store::open(&folder, "abc").unwrap().history();
        assert_eq!(history.as_array().unwrap().len(), 2);
        assert_eq!(history[1]["at"], 3);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let folder = folder("damaged");
        fs::create_dir_all(&folder).unwrap();
        for broken in ["{\"matches\": {", "[]"] {
            fs::write(folder.join("abc.json"), broken).unwrap();
            let mut store = Store::open(&folder, "abc").unwrap();
            assert!(store.matches().is_empty());
            assert_eq!(
                fs::read_to_string(folder.join("abc.damaged")).unwrap(),
                broken
            );
            store.add_lp(1, 20);
            assert!(folder.join("abc.json").exists());
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn refuses_names_that_leave_the_folder() {
        assert!(Store::open(Path::new("x"), "../secret").is_none());
        assert!(Store::open(Path::new("x"), "").is_none());
    }
}
