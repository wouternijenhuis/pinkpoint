//! What Data Dragon's `item.json` says about the items on a map.

use serde_json::Value;
use std::collections::HashSet;

pub const SUMMONERS_RIFT: &str = "11";
pub const HOWLING_ABYSS: &str = "12";
const BASIC_BOOTS: i64 = 1001;
const FINISHED_GOLD: i64 = 2000;

#[derive(Default)]
pub struct Items {
    pub finished: HashSet<i64>,
    /// Upgraded boots.
    pub boots: HashSet<i64>,
    pub trinkets: HashSet<i64>,
}

fn tagged(item: &Value, tag: &str) -> bool {
    item["tags"]
        .as_array()
        .is_some_and(|tags| tags.iter().any(|one| one == tag))
}

impl Items {
    /// `None` if this is not item data.
    pub fn read(file: &Value, map: &str) -> Option<Self> {
        let all = file["data"].as_object()?;
        let purchasable = |id: &Value| {
            let id = id.as_str().unwrap_or_default();
            all.get(id)
                .is_some_and(|item| item["gold"]["purchasable"] == true)
        };
        let mut items = Self::default();
        for (id, item) in all {
            let Ok(id) = id.parse::<i64>() else { continue };
            if tagged(item, "Trinket") {
                items.trinkets.insert(id);
                continue;
            }
            if item["maps"][map] != true || item["consumed"] == true || tagged(item, "Consumable") {
                continue;
            }
            if tagged(item, "Boots") {
                if id != BASIC_BOOTS {
                    items.boots.insert(id);
                }
                continue;
            }
            // Items that only turn into something that cannot be bought, such as Manamune, are
            // the last purchase of their line.
            let builds_further = item["into"]
                .as_array()
                .is_some_and(|into| into.iter().any(purchasable));
            if item["gold"]["total"].as_i64().unwrap_or(0) >= FINISHED_GOLD && !builds_further {
                items.finished.insert(id);
            }
        }
        (!items.finished.is_empty()).then_some(items)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn made_up() -> Value {
        let item = |total: i64, tags: &[&str], into: &[&str]| {
            json!({"gold": {"total": total, "purchasable": true}, "tags": tags, "into": into,
                "maps": {"11": true, "12": true}})
        };
        let mut data = serde_json::Map::new();
        for id in [3031, 3036, 3072, 3094, 6672, 6673] {
            data.insert(id.to_string(), item(3000, &["Damage"], &[]));
        }
        data.insert("3004".into(), item(2900, &["Damage"], &["3042"]));
        data.insert("3042".into(), item(2900, &["Damage"], &[]));
        data["3042"]["gold"]["purchasable"] = json!(false);
        data.insert("1038".into(), item(1300, &["Damage"], &["3031"]));
        data.insert("1053".into(), item(2100, &["Damage"], &["3072"]));
        data.insert("1001".into(), item(300, &["Boots"], &["3006"]));
        data.insert("3006".into(), item(1100, &["Boots"], &[]));
        data.insert("3047".into(), item(1200, &["Boots"], &[]));
        data.insert("1055".into(), item(450, &["Lane"], &[]));
        data.insert("2003".into(), item(50, &["Consumable"], &[]));
        data.insert("3340".into(), item(0, &["Trinket"], &[]));
        data.insert("223031".into(), item(3000, &["Damage"], &[]));
        data["223031"]["maps"]["11"] = json!(false);
        json!({"data": data})
    }

    #[test]
    fn sorts_items_into_kinds() {
        let items = Items::read(&made_up(), SUMMONERS_RIFT).unwrap();
        assert_eq!(
            items.finished,
            HashSet::from([3004, 3031, 3036, 3042, 3072, 3094, 6672, 6673])
        );
        assert_eq!(items.boots, HashSet::from([3006, 3047]));
        assert_eq!(items.trinkets, HashSet::from([3340]));
        assert!(Items::read(&json!({"data": {}}), SUMMONERS_RIFT).is_none());
        assert!(Items::read(&json!([]), SUMMONERS_RIFT).is_none());
        let abyss = Items::read(&made_up(), HOWLING_ABYSS).unwrap();
        assert!(abyss.finished.contains(&223031));
    }
}
