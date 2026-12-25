//! Checks a file with win rates that came from somebody else, before the window shows it.

use serde_json::Value;
use std::ops::RangeInclusive;

/// Far more than a full count needs.
pub const LARGEST_FILE: usize = 32 * 1024 * 1024;
/// JavaScript counts exactly up to here.
const LARGEST_NUMBER: u64 = 1 << 53;
/// In milliseconds since 1970, some time in 2096.
const LATEST: u64 = 4_000_000_000_000;
const ROLES: [&str; 5] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];

/// The statistics in `text`. `None` if anything in it is not what the `stats` program writes, so
/// that the window can rely on every part.
pub fn read(text: &[u8]) -> Option<Value> {
    if text.len() > LARGEST_FILE {
        return None;
    }
    let all: Value = serde_json::from_slice(text).ok()?;
    is_file(&all).then_some(all)
}

fn is_file(all: &Value) -> bool {
    let is_aram = |aram: &Value| {
        has_only(aram, &["matches", "champions"])
            && is_number(&aram["matches"])
            && are_champions(&aram["champions"], &["ANY"])
    };
    has_only(
        all,
        &[
            "format",
            "platform",
            "tier",
            "patch",
            "patches",
            "updated",
            "matches",
            "bans",
            "champions",
            "aram",
        ],
    ) && all["format"] == 1
        && ["platform", "tier", "patch"]
            .into_iter()
            .all(|name| is_word(&all[name]))
        && (all["patches"].is_null() || is_list(&all["patches"], 1..=2, is_word))
        && all["updated"].as_u64().is_some_and(|at| at < LATEST)
        && is_number(&all["matches"])
        && all["matches"] != 0
        && all["bans"].as_object().is_some_and(|bans| {
            bans.iter()
                .all(|(id, count)| is_champion(id) && is_number(count))
        })
        && are_champions(&all["champions"], &ROLES)
        && (all["aram"].is_null() || is_aram(&all["aram"]))
}

fn has_only(value: &Value, names: &[&str]) -> bool {
    value
        .as_object()
        .is_some_and(|group| group.keys().all(|name| names.contains(&name.as_str())))
}

fn is_number(value: &Value) -> bool {
    value.as_u64().is_some_and(|number| number < LARGEST_NUMBER)
}

/// A short name without signs, such as `EMERALD_PLUS` or `16.24`.
fn is_word(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        (1..=24).contains(&text.len())
            && text
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._".contains(&byte))
    })
}

fn is_list(value: &Value, length: RangeInclusive<usize>, good: impl Fn(&Value) -> bool) -> bool {
    value
        .as_array()
        .is_some_and(|list| length.contains(&list.len()) && list.iter().all(good))
}

fn is_champion(id: &str) -> bool {
    id.parse::<u32>()
        .is_ok_and(|number| number.to_string() == id)
}

fn is_tally(value: &Value) -> bool {
    is_number(&value["games"])
        && is_number(&value["wins"])
        && value["games"].as_u64() > Some(0)
        && value["wins"].as_u64() <= value["games"].as_u64()
}

fn is_role(role: &Value) -> bool {
    let list = |kind: &str, names: &[&str], good: &dyn Fn(&Value) -> bool| {
        is_list(&role[kind], 0..=1000, |one| {
            is_tally(one)
                && one.as_object().is_some_and(|group| {
                    group.keys().all(|name| {
                        ["games", "wins"].contains(&name.as_str()) || names.contains(&name.as_str())
                    })
                })
                && good(one)
        })
    };
    let items = |kind| {
        list(kind, &["ids"], &|one| {
            is_list(&one["ids"], 1..=20, is_number)
        })
    };
    has_only(
        role,
        &[
            "games", "wins", "runes", "spells", "start", "boots", "core", "late", "skills",
            "versus",
        ],
    ) && is_tally(role)
        && ["spells", "start", "boots", "core", "late"]
            .into_iter()
            .all(items)
        && list("runes", &["primary", "secondary", "runes"], &|one| {
            is_number(&one["primary"])
                && is_number(&one["secondary"])
                && is_list(&one["runes"], 9..=9, is_number)
        })
        && list("skills", &["start", "max"], &|one| {
            is_word(&one["start"]) && is_word(&one["max"])
        })
        && list("versus", &["id"], &|one| is_number(&one["id"]))
}

fn are_champions(value: &Value, roles: &[&str]) -> bool {
    value.as_object().is_some_and(|champions| {
        champions.iter().all(|(id, all)| {
            is_champion(id)
                && has_only(all, roles)
                && all.as_object().is_some_and(|all| all.values().all(is_role))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_only_what_the_program_writes() {
        let role = json!({"games": 40, "wins": 21, "spells": [], "start": [], "boots": [], "late": [],
            "runes": [{"primary": 8000, "secondary": 8300, "runes": [1, 2, 3, 4, 5, 6, 7, 8, 9], "games": 4, "wins": 2}],
            "core": [{"ids": [3068], "games": 9, "wins": 9}],
            "skills": [{"start": "QEW", "max": "QEW", "games": 9, "wins": 0}],
            "versus": [{"id": 17, "games": 3, "wins": 1}]});
        let good = json!({"format": 1, "platform": "euw1", "tier": "EMERALD_PLUS", "patch": "16.24",
            "patches": ["16.24"], "updated": 5, "matches": 9, "bans": {"17": 2},
            "champions": {"54": {"TOP": role}}, "aram": {"matches": 0, "champions": {}}});
        assert_eq!(read(good.to_string().as_bytes()), Some(good.clone()));
        for (path, value) in [
            ("/format", json!(2)),
            ("/matches", json!(0)),
            ("/tier", json!("<b>")),
            ("/patch", json!(null)),
            ("/champions", json!([])),
            ("/champions/54/TOP", json!(null)),
            ("/champions/54/TOP/wins", json!(41)),
            ("/champions/54/TOP/games", json!(-1)),
            ("/champions/54/TOP/runes/0/runes", json!([1])),
            ("/champions/54/TOP/core/0/ids", json!("x")),
            ("/champions/54/TOP/versus", json!({})),
            ("/aram/champions", json!(5)),
            ("/aram/matches", json!("5")),
            ("/patches", json!("16.24")),
            ("/updated", json!(u64::MAX)),
            ("/bans/17", json!({"toString": 1})),
            ("/champions/54/TOP/core/0/ids/0", json!({"valueOf": 1})),
            ("/champions/54/TOP/runes/0/runes/3", json!("x")),
            (
                "/champions/54",
                json!({"NOPE": good["champions"]["54"]["TOP"]}),
            ),
            ("/champions", json!({"054": {}})),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert_eq!(read(bad.to_string().as_bytes()), None, "{path}");
        }
        for name in ["same", "version", "shared"] {
            let mut bad = good.clone();
            bad[name] = json!(1);
            assert_eq!(read(bad.to_string().as_bytes()), None, "{name}");
        }
        assert_eq!(read(b"{"), None);
    }
}
