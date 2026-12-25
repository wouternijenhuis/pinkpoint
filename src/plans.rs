//! What the user wants to see in the game about each champion: skill order, items and notes. All of
//! it is chosen by hand and stays the same during a game.

use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::PathBuf;

const JAYCE: i64 = 126;
const UDYR: i64 = 77;
const LONGEST_NOTE: usize = 600;

/// The skill of each level from 1 to 18. `start` has the first three, and `max` tells which one goes
/// first after that. `None` if these are not Q, W and E, or if the champion has other rules.
pub fn skill_order(champion: i64, start: &str, max: &str) -> Option<String> {
    let whole = |text: &str| text.len() == 3 && "QWE".chars().all(|key| text.contains(key));
    if champion == UDYR || !whole(start) || !whole(max) {
        return None;
    }
    // Jayce has his R from the start, and one more rank in the others.
    let jayce = champion == JAYCE;
    let highest = if jayce { 6 } else { 5 };
    let mut order = start.to_owned();
    for level in 4..=18usize {
        let next = if !jayce && matches!(level, 6 | 11 | 16) {
            'R'
        } else {
            // A skill can have half as many ranks as the champion has levels.
            let allowed = highest.min(level.div_ceil(2));
            max.chars()
                .find(|&key| order.matches(key).count() < allowed)?
        };
        order.push(next);
    }
    Some(order)
}

pub struct Plans {
    file: Option<PathBuf>,
    data: Value,
    loaded: bool,
}

impl Plans {
    pub fn open(file: Option<PathBuf>) -> Self {
        let mut plans = Self {
            file,
            data: json!({}),
            loaded: false,
        };
        plans.load();
        plans
    }

    /// `false` while the file exists but cannot be read, for example because a virus scanner holds
    /// it. Nothing may be saved then, because that would replace everything in it.
    pub fn load(&mut self) -> bool {
        if self.loaded {
            return true;
        }
        let Some(file) = &self.file else {
            return false;
        };
        self.loaded = match fs::read(file) {
            Ok(text) => match serde_json::from_slice::<Value>(&text) {
                Ok(data) if data.is_object() => {
                    self.data = data;
                    true
                }
                // Kept aside, because it may still be repaired by hand.
                _ => (0..100)
                    .map(|number| match number {
                        0 => file.with_extension("damaged"),
                        _ => file.with_extension(format!("damaged{number}")),
                    })
                    .find(|aside| !aside.exists())
                    .is_some_and(|aside| fs::rename(file, aside).is_ok()),
            },
            Err(error) => error.kind() == ErrorKind::NotFound,
        };
        self.loaded
    }

    /// For the window. A champion without choices has an empty plan.
    pub fn plan(&self, champion: i64) -> Value {
        let mut plan = self.data[champion.to_string()].clone();
        if !plan.is_object() {
            plan = json!({});
        }
        plan["order"] = json!(self.order(champion));
        plan
    }

    pub fn order(&self, champion: i64) -> Option<String> {
        let plan = &self.data[champion.to_string()];
        skill_order(champion, plan["start"].as_str()?, plan["max"].as_str()?)
    }

    /// Name and items of each group in the chosen item set.
    pub fn build(&self, champion: i64) -> Vec<(String, Vec<i64>)> {
        let blocks = &self.data[champion.to_string()]["set"]["blocks"];
        blocks
            .as_array()
            .into_iter()
            .flatten()
            .map(|block| {
                let items = block["items"].as_array().into_iter().flatten();
                (
                    block["name"].as_str().unwrap_or("").to_owned(),
                    items.filter_map(Value::as_i64).collect(),
                )
            })
            .collect()
    }

    /// The note about a champion against `enemy`, or in general for 0.
    pub fn note(&self, champion: i64, enemy: i64) -> Option<&str> {
        self.data[champion.to_string()]["notes"][enemy.to_string()].as_str()
    }

    /// Takes over the parts that `change` has. `None` if a part is not usable or was not saved.
    pub fn change(&mut self, champion: i64, change: &Value) -> Option<()> {
        if champion <= 0 || !self.load() {
            return None;
        }
        let mut plan = self.plan(champion);
        let plan = plan.as_object_mut()?;
        plan.remove("order");
        if !change["start"].is_null() || !change["max"].is_null() {
            let (start, max) = (change["start"].as_str()?, change["max"].as_str()?);
            if start.is_empty() && max.is_empty() {
                plan.remove("start");
                plan.remove("max");
            } else {
                skill_order(champion, start, max)?;
                plan.insert("start".into(), json!(start));
                plan.insert("max".into(), json!(max));
            }
        }
        if change["set"] == false {
            plan.remove("set");
        } else if !change["set"].is_null() {
            plan.insert("set".into(), chosen(&change["set"])?);
        }
        if !change["note"].is_null() {
            let enemy = change["enemy"].as_i64().filter(|&enemy| enemy >= 0)?;
            let note: String = change["note"]
                .as_str()?
                .chars()
                .take(LONGEST_NOTE)
                .collect();
            let notes = plan.entry("notes").or_insert_with(|| json!({}));
            let notes = notes.as_object_mut()?;
            if note.trim().is_empty() {
                notes.remove(&enemy.to_string());
            } else {
                notes.insert(enemy.to_string(), json!(note));
            }
        }
        let before = self.data.clone();
        self.data[champion.to_string()] = json!(plan);
        if self.save().is_none() {
            self.data = before;
            return None;
        }
        Some(())
    }

    /// Item sets can change after they were chosen. Sets that are not in `sets` stay as they were,
    /// because they can belong to another account.
    pub fn follow(&mut self, sets: &Value) {
        if !self.load() {
            return;
        }
        let sets = sets.as_array().map_or(&[][..], Vec::as_slice);
        let mut changed = false;
        for plan in self.data.as_object_mut().into_iter().flatten() {
            let set = &mut plan.1["set"];
            let now = sets.iter().find(|one| one["uid"] == set["uid"]);
            if let Some(now) = now.filter(|_| set.is_object()).and_then(chosen)
                && *set != now
            {
                *set = now;
                changed = true;
            }
        }
        if changed {
            let _ = self.save();
        }
    }

    /// Writes a copy first, so a crash never leaves half a file.
    fn save(&self) -> Option<()> {
        let file = self.file.as_ref()?;
        let copy = file.with_extension("new");
        fs::create_dir_all(file.parent()?).ok()?;
        let mut written = File::create(&copy).ok()?;
        written.write_all(self.data.to_string().as_bytes()).ok()?;
        written.sync_all().ok()?;
        drop(written);
        fs::rename(&copy, file).ok()
    }
}

/// The parts of an item set that the panel needs.
fn chosen(set: &Value) -> Option<Value> {
    Some(json!({
        "uid": set["uid"].as_str()?,
        "title": set["title"].as_str()?,
        "blocks": set["blocks"].as_array()?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn skill_orders_follow_the_rules_of_the_game() {
        assert_eq!(
            skill_order(54, "QEW", "QEW").as_deref(),
            Some("QEWQQRQEQEREEWWRWW")
        );
        for champion in [54, JAYCE] {
            for max in ["QWE", "QEW", "WQE", "WEQ", "EQW", "EWQ"] {
                let order = skill_order(champion, "WQE", max).unwrap();
                assert_eq!(order.len(), 18);
                for key in ['Q', 'W', 'E'] {
                    let mut rank = 0;
                    for (at, _) in order.match_indices(key) {
                        rank += 1;
                        assert!(rank <= (at + 2) / 2, "{order}: {key} is too early");
                    }
                    assert_eq!(rank, if champion == JAYCE { 6 } else { 5 }, "{order}");
                }
            }
        }
        assert_eq!(skill_order(UDYR, "QWE", "QWE"), None);
        for wrong in ["", "QQE", "QWR", "QWEE", "é1"] {
            assert_eq!(skill_order(54, wrong, "QWE"), None);
        }
    }

    #[test]
    fn plans_are_kept_per_champion() {
        let folder = env::temp_dir().join(format!("pinkpoint-plans-{}", std::process::id()));
        let file = Some(folder.join("plans.json"));
        let mut plans = Plans::open(file.clone());
        let set = json!({"uid": "a", "title": "Tank", "ours": true,
                         "blocks": [{"name": "Start", "items": [1054, 2003]}]});
        assert!(
            plans
                .change(54, &json!({"start": "QEW", "max": "QEW"}))
                .is_some()
        );
        assert!(plans.change(54, &json!({"set": set})).is_some());
        assert!(
            plans
                .change(54, &json!({"enemy": 17, "note": "Stay back"}))
                .is_some()
        );
        assert!(
            plans
                .change(54, &json!({"enemy": 0, "note": "x".repeat(900)}))
                .is_some()
        );
        assert!(plans.change(0, &json!({})).is_none());
        assert!(
            plans
                .change(54, &json!({"start": "QQQ", "max": "QEW"}))
                .is_none()
        );
        plans.follow(&json!([{"uid": "a", "title": "New", "blocks": []}, {"uid": "b"}]));

        let mut plans = Plans::open(file.clone());
        assert_eq!(plans.plan(54)["set"]["title"], "New");
        assert_eq!(plans.order(54).unwrap().len(), 18);
        assert_eq!(plans.note(54, 17), Some("Stay back"));
        assert_eq!(plans.note(54, 0).unwrap().len(), LONGEST_NOTE);
        assert_eq!(plans.plan(99), json!({"order": null}));
        for change in [
            json!({"set": false}),
            json!({"start": "", "max": ""}),
            json!({"enemy": 17, "note": " "}),
        ] {
            plans.change(54, &change).unwrap();
        }
        assert!(plans.build(54).is_empty() && plans.order(54).is_none());
        assert_eq!(plans.note(54, 17), None);

        fs::write(file.as_ref().unwrap(), "broken").unwrap();
        assert_eq!(Plans::open(file).plan(54), json!({"order": null}));
        assert!(folder.join("plans.damaged").exists());

        // A file that cannot be read is not an empty file.
        let locked = folder.join("locked.json");
        fs::create_dir_all(&locked).unwrap();
        let mut plans = Plans::open(Some(locked.clone()));
        let note = json!({"enemy": 0, "note": "New"});
        assert!(!plans.load() && plans.change(54, &note).is_none());
        fs::remove_dir(&locked).unwrap();
        fs::write(&locked, r#"{"17": {"notes": {"0": "Old"}}}"#).unwrap();
        plans.change(54, &note).unwrap();
        let plans = Plans::open(Some(locked));
        assert_eq!(
            (plans.note(17, 0), plans.note(54, 0)),
            (Some("Old"), Some("New"))
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
