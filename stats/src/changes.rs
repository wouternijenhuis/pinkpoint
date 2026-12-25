//! What a patch changed, as far as Data Dragon tells: base stats, cooldowns, costs, ranges and
//! items. Most damage numbers are not in there.

use crate::count::patch_of;
use crate::items::{HOWLING_ABYSS, SUMMONERS_RIFT};
use serde_json::{Map, Value, json};

/// Base stats, with what they are called. Growth of attack damage is always 0 in Data Dragon.
const STATS: [(&str, &str); 16] = [
    ("hp", "Health"),
    ("hpperlevel", "Health per level"),
    ("hpregen", "Health regeneration"),
    ("hpregenperlevel", "Health regeneration per level"),
    ("mp", "Mana"),
    ("mpperlevel", "Mana per level"),
    ("mpregen", "Mana regeneration"),
    ("mpregenperlevel", "Mana regeneration per level"),
    ("armor", "Armor"),
    ("armorperlevel", "Armor per level"),
    ("spellblock", "Magic resist"),
    ("spellblockperlevel", "Magic resist per level"),
    ("attackdamage", "Attack damage"),
    ("attackspeed", "Attack speed"),
    ("attackspeedperlevel", "Attack speed per level"),
    ("movespeed", "Move speed"),
];
const RANGE: (&str, &str) = ("attackrange", "Attack range");
/// Parts of an ability, and whether more of it is better for the player.
const SPELL: [(&str, &str, bool); 3] = [
    ("cooldown", "cooldown", false),
    ("cost", "cost", false),
    ("range", "range", true),
];

/// The newest version, and the last one of the patch before it.
pub fn last_two(versions: &[String]) -> Option<(&str, &str)> {
    let new = versions.first()?;
    let old = versions
        .iter()
        .find(|version| patch_of(version).is_some_and(|patch| Some(patch) != patch_of(new)))?;
    Some((new, old))
}

fn numbers(value: &Value) -> Vec<f64> {
    match value {
        Value::Array(all) => all.iter().filter_map(Value::as_f64).collect(),
        one => one.as_f64().into_iter().collect(),
    }
}

fn written(numbers: &[f64]) -> String {
    let one = |number: &f64| ((number * 1000.0).round() / 1000.0).to_string();
    if numbers.windows(2).all(|pair| pair[0] == pair[1]) {
        return numbers.first().map(one).unwrap_or_default();
    }
    numbers.iter().map(one).collect::<Vec<_>>().join(" / ")
}

/// One change, if there is one. Data Dragon sometimes loses numbers and shows zeros instead, so
/// a change from or to nothing is left out.
fn change(what: &str, old: &Value, new: &Value, more_is_better: bool) -> Option<Value> {
    let (old, new) = (numbers(old), numbers(new));
    let empty = |all: &[f64]| all.iter().all(|&number| number == 0.0);
    if old == new || empty(&old) || empty(&new) || written(&old) == written(&new) {
        return None;
    }
    let mean = |all: &[f64]| all.iter().sum::<f64>() / all.len() as f64;
    let (before, after) = (mean(&old), mean(&new));
    let better = (before != after).then_some((after > before) == more_is_better);
    Some(json!({"what": what, "from": written(&old), "to": written(&new), "better": better}))
}

fn champion(old: &Value, new: &Value) -> Vec<Value> {
    let mut found: Vec<Value> = STATS
        .iter()
        .chain([&RANGE])
        .filter_map(|(key, what)| change(what, &old["stats"][key], &new["stats"][key], true))
        .collect();
    for (at, letter) in ["Q", "W", "E", "R"].into_iter().enumerate() {
        let (old, new) = (&old["spells"][at], &new["spells"][at]);
        // Another ability in the same place cannot be compared.
        if old["id"] != new["id"] {
            continue;
        }
        found.extend(SPELL.iter().filter_map(|(key, what, more_is_better)| {
            let what = format!("{letter} {what}");
            change(&what, &old[key], &new[key], *more_is_better)
        }));
    }
    found
}

/// `20 Ability Haste` and the like. These are only in the description.
fn item_stats(item: &Value) -> Vec<(String, f64)> {
    let text = item["description"].as_str().unwrap_or_default();
    let Some((_, rest)) = text.split_once("<stats>") else {
        return Vec::new();
    };
    let block = rest.split("</stats>").next().unwrap_or_default();
    block
        .split("<br>")
        .filter_map(|line| {
            let mut plain = String::new();
            let mut inside = false;
            for letter in line.chars() {
                match letter {
                    '<' => inside = true,
                    '>' => inside = false,
                    _ if !inside => plain.push(letter),
                    _ => {}
                }
            }
            let (number, name) = plain.trim().split_once(' ')?;
            let percent = if number.ends_with('%') { " %" } else { "" };
            let number = number.trim_end_matches('%').parse().ok()?;
            Some((format!("{}{percent}", name.trim()), number))
        })
        .collect()
}

fn item(old: &Value, new: &Value) -> Vec<Value> {
    let mut found: Vec<Value> =
        change("Price", &old["gold"]["total"], &new["gold"]["total"], false)
            .into_iter()
            .collect();
    let (old, new) = (item_stats(old), item_stats(new));
    let of = |all: &[(String, f64)], name: &str| {
        all.iter()
            .find(|(one, _)| one == name)
            .map(|(_, number)| *number)
    };
    for (name, number) in &new {
        match of(&old, name) {
            Some(before) => found.extend(change(name, &json!(before), &json!(number), true)),
            None => found.push(
                json!({"what": name, "from": "none", "to": written(&[*number]), "better": true}),
            ),
        }
    }
    for (name, number) in &old {
        if of(&new, name).is_none() {
            found.push(
                json!({"what": name, "from": written(&[*number]), "to": "none", "better": false}),
            );
        }
    }
    found
}

fn sold(item: &Value) -> bool {
    item["gold"]["purchasable"] == true
        && [SUMMONERS_RIFT, HOWLING_ABYSS]
            .iter()
            .any(|&map| item["maps"][map] == true)
}

/// The champions and items that changed. Both sides are `championFull.json` and `item.json`.
/// `None` if one of them is not.
pub fn compare(old: [&Value; 2], new: [&Value; 2]) -> Option<Value> {
    let data = |file: &Value| -> Option<Map<String, Value>> {
        file["data"]
            .as_object()
            .filter(|all| !all.is_empty())
            .cloned()
    };
    let (old_champions, old_items) = (data(old[0])?, data(old[1])?);
    let (new_champions, new_items) = (data(new[0])?, data(new[1])?);
    let mut champions = Vec::new();
    for (alias, now) in &new_champions {
        let Some(id) = now["key"].as_str().and_then(|key| key.parse::<i64>().ok()) else {
            continue;
        };
        let Some(before) = old_champions.get(alias) else {
            champions.push(json!({"id": id, "name": now["name"], "new": true, "changes": []}));
            continue;
        };
        let changes = champion(before, now);
        if !changes.is_empty() {
            champions.push(json!({"id": id, "name": now["name"], "changes": changes}));
        }
    }
    let nothing = Value::Null;
    let mut items = Vec::new();
    for (id, now) in &new_items {
        let before = old_items.get(id).unwrap_or(&nothing);
        let Ok(number) = id.parse::<i64>() else {
            continue;
        };
        if !sold(now) {
            continue;
        }
        if !sold(before) {
            items.push(json!({"id": number, "name": now["name"], "new": true, "changes": []}));
            continue;
        }
        let changes = item(before, now);
        if !changes.is_empty() {
            items.push(json!({"id": number, "name": now["name"], "changes": changes}));
        }
    }
    for (id, before) in &old_items {
        let gone = sold(before) && !new_items.get(id).is_some_and(sold);
        if let (true, Ok(number)) = (gone, id.parse::<i64>()) {
            items.push(json!({"id": number, "name": before["name"], "gone": true, "changes": []}));
        }
    }
    Some(json!({"champions": champions, "items": items}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_patch_before() {
        let all = |list: &[&str]| -> Vec<String> { list.iter().map(|&v| v.to_owned()).collect() };
        let versions = all(&["16.24.2", "16.24.1", "16.23.1", "16.22.1"]);
        assert_eq!(last_two(&versions), Some(("16.24.2", "16.23.1")));
        assert_eq!(
            last_two(&all(&["17.1.1", "16.24.1"])),
            Some(("17.1.1", "16.24.1"))
        );
        assert_eq!(last_two(&all(&["16.24.1"])), None);
    }

    #[test]
    fn tells_what_changed() {
        let champion = |hp: f64, cooldown: Value, cost: Value| {
            json!({"data": {"Sample": {"key": "7", "name": "Sample", "stats": {"hp": hp, "armor": 30},
                "spells": [{"id": "SampleQ", "cooldown": cooldown, "cost": cost}]}}})
        };
        let item = |price: i64, haste: i64, more: &str, sold: bool| {
            json!({"gold": {"total": price, "purchasable": sold}, "name": "Sword", "maps": {"11": true},
                "description": format!("<mainText><stats><attention>{haste}</attention> Ability Haste{more}</stats> 99 more")})
        };
        let old_items = json!({"data": {"1": item(3000, 15, "", true), "2": item(5, 5, "", true),
            "3": item(9, 9, "", true), "5": item(9, 9, "", false)}});
        let new_items = json!({"data": {"1": item(2900, 20, "<br><attention>10%</attention> Attack Speed", true),
            "2": item(5, 5, "", true), "4": item(9, 9, "", true), "5": item(8, 9, "", false)}});
        let old = champion(600.0, json!([10, 9, 8]), json!([50, 50]));
        let new = champion(610.5, json!([10, 9, 7]), json!([0, 0]));
        let found = compare([&old, &old_items], [&new, &new_items]).unwrap();
        assert_eq!(
            found["champions"],
            json!([{"id": 7, "name": "Sample", "changes": [
                {"what": "Health", "from": "600", "to": "610.5", "better": true},
                {"what": "Q cooldown", "from": "10 / 9 / 8", "to": "10 / 9 / 7", "better": true}]}])
        );
        assert_eq!(
            found["items"],
            json!([
                {"id": 1, "name": "Sword", "changes": [
                    {"what": "Price", "from": "3000", "to": "2900", "better": true},
                    {"what": "Ability Haste", "from": "15", "to": "20", "better": true},
                    {"what": "Attack Speed %", "from": "none", "to": "10", "better": true}]},
                {"id": 4, "name": "Sword", "new": true, "changes": []},
                {"id": 3, "name": "Sword", "gone": true, "changes": []},
            ])
        );
        assert!(compare([&old, &old_items], [&new, &json!({})]).is_none());
    }
}
