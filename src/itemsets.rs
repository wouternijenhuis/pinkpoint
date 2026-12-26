//! Item sets in the League shop. League stores all sets of an account together, so every change has to
//! give back the player's own sets exactly as they were.

use serde_json::{Value, json};

const MARK: &str = "pinkpoint-";
/// What has to be the same in the player's own sets after a change.
const KEPT: [&str; 5] = [
    "uid",
    "title",
    "blocks",
    "associatedChampions",
    "associatedMaps",
];

fn sets(all: &Value) -> &[Value] {
    all["itemSets"].as_array().map_or(&[], Vec::as_slice)
}

/// Only sets with our mark may be changed.
pub fn is_ours(set: &Value) -> bool {
    set["uid"].as_str().is_some_and(|uid| uid.starts_with(MARK))
}

/// What the window shows about each set.
pub fn describe(all: &Value) -> Value {
    let blocks = |set: &Value| -> Vec<Value> {
        let blocks = set["blocks"].as_array().map_or(&[][..], Vec::as_slice);
        blocks
            .iter()
            .map(|block| {
                let items = block["items"].as_array().map_or(&[][..], Vec::as_slice);
                let ids: Vec<i64> = items
                    .iter()
                    .filter_map(|item| item["id"].as_str()?.parse().ok())
                    .collect();
                json!({"name": block["type"], "items": ids})
            })
            .collect()
    };
    sets(all)
        .iter()
        .map(|set| {
            json!({
                "uid": set["uid"],
                "title": set["title"],
                "champions": set["associatedChampions"],
                "ours": is_ours(set),
                "blocks": blocks(set),
            })
        })
        .collect()
}

/// `all` with the set from the window added, or replaced if it has the number of one of ours.
/// Returns the number of the set too. `None` if it is not a usable set. A set that was made while
/// League was closed is `new` and has its number already.
pub fn with_set(all: &Value, wanted: &Value, now: i64) -> Option<(Value, String)> {
    let title = wanted["title"].as_str()?.trim();
    let champion = wanted["champion"].as_i64().filter(|&id| id > 0)?;
    let old = wanted["uid"]
        .as_str()
        .and_then(|uid| sets(all).iter().position(|set| set["uid"] == uid));
    if old.is_some_and(|index| !is_ours(&sets(all)[index])) {
        return None;
    }
    // The window shows no amounts, so an amount that was chosen in League stays.
    let amount = |id: i64| {
        let blocks = old.and_then(|index| sets(all)[index]["blocks"].as_array());
        blocks
            .into_iter()
            .flatten()
            .filter_map(|block| block["items"].as_array())
            .flatten()
            .find(|item| item["id"].as_str() == Some(&id.to_string()))
            .and_then(|item| item["count"].as_i64())
            .unwrap_or(1)
    };
    let blocks: Vec<Value> = wanted["blocks"]
        .as_array()?
        .iter()
        .filter_map(|block| {
            let items: Vec<Value> = block["items"]
                .as_array()?
                .iter()
                .filter_map(Value::as_i64)
                .map(|id| json!({"id": id.to_string(), "count": amount(id)}))
                .collect();
            (!items.is_empty()).then(|| {
                json!({"type": block["name"].as_str().unwrap_or("Items"), "items": items,
                       "hideIfSummonerSpell": "", "showIfSummonerSpell": ""})
            })
        })
        .collect();
    if title.is_empty() || blocks.is_empty() || !all["itemSets"].is_array() {
        return None;
    }
    let uid = match old {
        Some(index) => sets(all)[index]["uid"].as_str()?.to_owned(),
        None if wanted["new"] == true && is_ours(wanted) => wanted["uid"].as_str()?.to_owned(),
        None => format!("{MARK}{champion}-{now}"),
    };
    let set = json!({
        "uid": uid, "title": title, "mode": "any", "map": "any", "type": "custom",
        "sortrank": 0, "startedFrom": "blank", "associatedChampions": [champion],
        "associatedMaps": [], "blocks": blocks, "preferredItemSlots": [],
    });
    let mut changed = all.clone();
    let list = changed["itemSets"].as_array_mut()?;
    match old {
        Some(index) => {
            let kept = &mut list[index];
            kept["title"] = set["title"].clone();
            kept["blocks"] = set["blocks"].clone();
            if kept["associatedChampions"][0] != champion {
                kept["associatedChampions"] = json!([champion]);
            }
        }
        None => list.push(set),
    }
    changed["timestamp"] = json!(now);
    Some((changed, uid))
}

/// `all` without one of our sets. `None` if there is no such set of ours.
pub fn without_set(all: &Value, uid: &str, now: i64) -> Option<Value> {
    let index = sets(all)
        .iter()
        .position(|set| set["uid"] == uid && is_ours(set))?;
    let mut changed = all.clone();
    changed["itemSets"].as_array_mut()?.remove(index);
    changed["timestamp"] = json!(now);
    Some(changed)
}

/// `all` with a waiting change made. `None` if the set it is about is no longer there.
pub fn with_change(all: &Value, change: &Value, now: i64) -> Option<Value> {
    let set = &change["set"];
    if change["kind"] == "remove" {
        return without_set(all, set["uid"].as_str()?, now);
    }
    let known = sets(all).iter().any(|one| one["uid"] == set["uid"]);
    if !known && set["new"] != true {
        return None;
    }
    Some(with_set(all, set, now)?.0)
}

/// Whether all sets of the player are still in `after`.
pub fn kept_the_rest(before: &Value, after: &Value) -> bool {
    sets(before).iter().filter(|set| !is_ours(set)).all(|set| {
        sets(after)
            .iter()
            .any(|other| KEPT.iter().all(|&part| other[part] == set[part]))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn existing() -> Value {
        json!({"accountId": 5, "timestamp": 1, "itemSets": [
            {"uid": "abc", "title": "Mine", "future": [1, 2], "associatedChampions": [54],
             "blocks": [{"type": "Start", "items": [{"id": "1054", "count": 2}]}]}]})
    }

    fn wanted() -> Value {
        json!({"title": " Malphite tank ", "champion": 54,
               "blocks": [{"name": "Core", "items": [3068, 3075]}, {"name": "Empty", "items": []}]})
    }

    #[test]
    fn a_change_keeps_what_the_window_does_not_show() {
        let (mut all, uid) = with_set(&existing(), &wanted(), 7).unwrap();
        all["itemSets"][1]["associatedChampions"] = json!([54, 17]);
        all["itemSets"][1]["blocks"][0]["items"][0]["count"] = json!(2);
        let mut change = wanted();
        change["uid"] = json!(uid);
        change["title"] = json!("Renamed");
        let (after, _) = with_set(&all, &change, 8).unwrap();
        let set = &after["itemSets"][1];
        assert_eq!(set["title"], "Renamed");
        assert_eq!(set["associatedChampions"], json!([54, 17]));
        assert_eq!(set["blocks"][0]["items"][0]["count"], 2);
        let mut renamed = all.clone();
        renamed["itemSets"][0]["title"] = json!("Not mine");
        assert!(!kept_the_rest(&all, &renamed));
    }

    #[test]
    fn adds_changes_and_removes_only_ours() {
        let all = existing();
        let (added, uid) = with_set(&all, &wanted(), 7).unwrap();
        assert_eq!(added["itemSets"][0], all["itemSets"][0]);
        assert_eq!(added["accountId"], 5);
        assert_eq!(added["itemSets"][1]["title"], "Malphite tank");
        assert_eq!(added["itemSets"][1]["blocks"].as_array().unwrap().len(), 1);
        assert_eq!(added["itemSets"][1]["blocks"][0]["items"][0]["id"], "3068");

        let mut change = wanted();
        change["uid"] = json!(uid);
        change["title"] = json!("New name");
        let (changed, same) = with_set(&added, &change, 8).unwrap();
        assert_eq!(same, uid);
        assert_eq!(changed["itemSets"].as_array().unwrap().len(), 2);
        assert_eq!(changed["itemSets"][1]["title"], "New name");

        assert!(kept_the_rest(&all, &changed));
        let removed = without_set(&changed, &uid, 9).unwrap();
        assert_eq!(removed["itemSets"], all["itemSets"]);
    }

    #[test]
    fn never_touches_the_players_sets() {
        let mut theirs = wanted();
        theirs["uid"] = json!("abc");
        assert_eq!(with_set(&existing(), &theirs, 1), None);
        assert_eq!(without_set(&existing(), "abc", 1), None);
        assert!(!kept_the_rest(&existing(), &json!({"itemSets": []})));
        // Without a proper answer from League there is nothing to add to.
        assert_eq!(with_set(&json!({"errorCode": "x"}), &wanted(), 1), None);
        assert_eq!(
            with_set(&existing(), &json!({"title": "x", "champion": 54}), 1),
            None
        );
    }

    #[test]
    fn describes_sets() {
        let shown = describe(&existing());
        assert_eq!(shown[0]["ours"], false);
        assert_eq!(shown[0]["blocks"][0]["items"], json!([1054]));
        assert_eq!(describe(&Value::Null), json!([]));
    }
}
