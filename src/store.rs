//! What Pinkpoint remembers about one League account: matches, LP changes and its rune page.

use crate::profile::ROLES;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

const MOST_GOALS: usize = 5;
/// What a goal can be about, with the highest number that makes sense.
const GOALS: [(&str, f64); 5] = [
    ("cs", 15.0),
    ("cs10", 150.0),
    ("deaths", 20.0),
    ("vision", 5.0),
    ("kills", 100.0),
];

pub struct Store {
    file: PathBuf,
    data: Value,
}

/// The accounts in the folder.
pub fn accounts(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files
        .map(|entry| entry.path())
        .filter(|file| file.extension().is_some_and(|kind| kind == "json"))
        .filter_map(|file| Some(file.file_stem()?.to_str()?.to_owned()))
        .collect()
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

    /// Older matches, each with what `add_matchup` takes, and those that League no longer has.
    pub fn add_older(&mut self, matches: Vec<(i64, (Value, Value))>, gone: &[i64]) {
        let before = self.data.clone();
        for (id, (line, matchup)) in matches {
            self.set("matches", &id.to_string(), line);
            self.set("matchups", &id.to_string(), matchup);
        }
        let mut left = self.older();
        left.retain(|id| !gone.contains(id));
        self.data["older"] = json!(left);
        self.save_if_changed(&before);
    }

    pub fn add_lp(&mut self, game: i64, change: i64) {
        let before = self.data.clone();
        self.set("lp", &game.to_string(), json!(change));
        self.save_if_changed(&before);
    }

    /// Matches whose lane opponent and moments were never looked up, newest first.
    pub fn without_matchup(&self) -> Vec<i64> {
        self.matches()
            .iter()
            .filter(|one| one["custom"] != true && one["moments"].is_null())
            .filter_map(|one| one["id"].as_i64())
            .collect()
    }

    pub fn add_matchup(&mut self, game: i64, matchup: Value) {
        let before = self.data.clone();
        self.set("matchups", &game.to_string(), matchup);
        self.save_if_changed(&before);
    }

    /// Matches from before League's own list, which are still to be fetched, newest first.
    pub fn older(&self) -> Vec<i64> {
        let known = |id: &i64| self.data["matches"][id.to_string()].is_object();
        self.data["older"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_i64)
            .filter(|id| !known(id))
            .collect()
    }

    /// Riot's answer about older matches. `None` if it did not tell.
    pub fn set_older(&mut self, ids: Option<&[i64]>) {
        let before = self.data.clone();
        if let Some(ids) = ids {
            self.data["older"] = json!(ids);
        }
        self.data["older_told"] = json!(ids.is_some());
        self.save_if_changed(&before);
    }

    /// Whether Riot told the older matches. `null` if it was never asked.
    pub fn older_told(&self) -> Value {
        self.data["older_told"].clone()
    }

    pub fn goals(&self) -> Value {
        Some(self.data["goals"].clone())
            .filter(Value::is_array)
            .unwrap_or_else(|| json!([]))
    }

    /// What the player wants to reach. `None` if something in it is not a goal.
    pub fn set_goals(&mut self, goals: &Value) -> Option<()> {
        let goals = goals.as_array().filter(|goals| goals.len() <= MOST_GOALS)?;
        let mut kept = Vec::new();
        for goal in goals {
            let what = goal["what"].as_str()?;
            let to = goal["to"].as_f64()?;
            let role = goal["role"].as_str()?;
            let (_, most) = GOALS.into_iter().find(|(name, _)| *name == what)?;
            if !(0.0..=most).contains(&to) || !(role.is_empty() || ROLES.contains(&role)) {
                return None;
            }
            kept.push(json!({"what": what, "to": to, "role": role}));
        }
        let before = self.data.clone();
        self.data["goals"] = json!(kept);
        self.save_if_changed(&before);
        Some(())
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

    /// When League last told about this account, give or take a few minutes.
    pub fn seen(&self) -> Option<i64> {
        self.data["seen"].as_i64()
    }

    pub fn set_seen(&mut self, now: i64) {
        // The file is not written for every look.
        if now - self.seen().unwrap_or(0) > 5 * 60 * 1000 {
            let before = self.data.clone();
            self.data["seen"] = json!(now);
            self.save_if_changed(&before);
        }
    }

    /// Changes that go into League when this account opens, oldest first.
    pub fn waiting(&self) -> Vec<Value> {
        self.data["waiting"].as_array().cloned().unwrap_or_default()
    }

    /// Adds a change, or replaces the one with the same `id`.
    pub fn wait_with(&mut self, change: Value) {
        self.edit_waiting(|all| {
            all.retain(|one| one["id"] != change["id"]);
            all.push(change);
        });
    }

    /// Takes a change off the list, unless it was replaced by a newer one.
    pub fn stop_waiting(&mut self, id: &str, at: Option<i64>) {
        self.edit_waiting(|all| {
            all.retain(|one| one["id"] != id || at.is_some_and(|at| one["at"] != at));
        });
    }

    /// Notes that League refused a change. Without a reason it is tried a few times more.
    pub fn waiting_failed(&mut self, id: &str, at: Option<i64>, reason: Option<&str>) {
        const TRIES: i64 = 3;
        self.edit_waiting(|all| {
            for one in all.iter_mut().filter(|one| one["id"] == id) {
                if at.is_some_and(|at| one["at"] != at) {
                    continue;
                }
                let tries = one["tries"].as_i64().unwrap_or(0) + 1;
                one["tries"] = json!(tries);
                let gave_up = (tries >= TRIES).then_some("League did not take this");
                one["problem"] = json!(reason.or(gave_up));
            }
        });
    }

    pub fn try_waiting_again(&mut self, id: &str) {
        self.edit_waiting(|all| {
            for one in all.iter_mut().filter(|one| one["id"] == id) {
                one["tries"] = json!(0);
                one["problem"] = Value::Null;
            }
        });
    }

    fn edit_waiting(&mut self, edit: impl FnOnce(&mut Vec<Value>)) {
        let before = self.data.clone();
        let mut all = self.waiting();
        edit(&mut all);
        self.data["waiting"] = json!(all);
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
        // Without moments, League is asked again.
        store.add_matchup(1, json!({"versus": 17, "role": "TOP", "moments": null}));
        assert_eq!(store.without_matchup(), [1]);
        store.add_matchup(1, json!({"versus": 17, "role": "TOP", "moments": {}}));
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
    fn older_matches_are_known_once_they_are_there() {
        let folder = folder("older");
        let mut store = Store::open(&folder, "abc").unwrap();
        store.add_matches(vec![json!({"id": 9, "at": 90})]);
        assert_eq!(store.older_told(), Value::Null);
        store.set_older(Some(&[9, 8, 7, 6]));
        assert_eq!(store.older(), [8, 7, 6]);
        store.set_older(None);
        assert_eq!((store.older().len(), store.older_told()), (3, json!(false)));
        store.add_older(
            vec![(8, (json!({"id": 8, "at": 80}), json!({"moments": {}})))],
            &[6],
        );
        let store = Store::open(&folder, "abc").unwrap();
        assert_eq!(store.older(), [7]);
        assert_eq!(store.matches()[1]["id"], 8);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn keeps_only_real_goals() {
        let folder = folder("goals");
        let mut store = Store::open(&folder, "abc").unwrap();
        assert_eq!(store.goals(), json!([]));
        let good = json!([{"what": "cs", "to": 7.5, "role": "TOP"}]);
        store.set_goals(&good).unwrap();
        for wrong in [
            json!({}),
            json!([{"what": "wins", "to": 1.0, "role": ""}]),
            json!([{"what": "cs", "to": 99.0, "role": ""}]),
            json!([{"what": "cs", "to": -1.0, "role": ""}]),
            json!([{"what": "cs", "to": 7.0, "role": "MOON"}]),
            json!([{"what": "cs", "to": "7", "role": ""}]),
        ] {
            assert_eq!(store.set_goals(&wrong), None, "{wrong}");
        }
        assert_eq!(Store::open(&folder, "abc").unwrap().goals(), good);
        store.set_goals(&json!([])).unwrap();
        assert_eq!(store.goals(), json!([]));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_change_waits_with_its_own_account() {
        let folder = folder("waiting");
        let mut one = Store::open(&folder, "one").unwrap();
        one.wait_with(json!({"id": "a", "at": 1}));
        one.wait_with(json!({"id": "a", "at": 2}));
        one.wait_with(json!({"id": "b", "at": 3}));
        assert!(Store::open(&folder, "two").unwrap().waiting().is_empty());
        // What was sent is an older version, so the newer one still waits.
        one.stop_waiting("a", Some(1));
        assert_eq!(one.waiting().len(), 2);
        one.stop_waiting("a", Some(2));
        for _ in 0..2 {
            one.waiting_failed("b", Some(3), None);
            assert!(one.waiting()[0]["problem"].is_null());
        }
        one.waiting_failed("b", Some(3), None);
        assert!(Store::open(&folder, "one").unwrap().waiting()[0]["problem"].is_string());
        one.try_waiting_again("b");
        assert!(one.waiting()[0]["problem"].is_null());
        one.stop_waiting("b", None);
        assert!(one.waiting().is_empty());
        assert_eq!(accounts(&folder), ["one"]);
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
