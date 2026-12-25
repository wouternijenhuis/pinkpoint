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
            && are_champions(&aram["champions"], &["ANY"], is_role)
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
            "change",
        ],
    ) && all["format"] == 1
        && ["platform", "tier", "patch"]
            .into_iter()
            .all(|name| is_word(&all[name]))
        && (all["patches"].is_null() || is_list(&all["patches"], 1..=2, is_word))
        && all["updated"].as_u64().is_some_and(|at| at < LATEST)
        && is_number(&all["matches"])
        && all["matches"] != 0
        && are_bans(&all["bans"])
        && are_champions(&all["champions"], &ROLES, is_role)
        && (all["aram"].is_null() || is_aram(&all["aram"]))
        && (all["change"].is_null()
            || (has_only(&all["change"], &["now", "before"])
                && is_side(&all["change"]["now"])
                && is_side(&all["change"]["before"])))
}

fn are_bans(value: &Value) -> bool {
    value.as_object().is_some_and(|bans| {
        bans.iter()
            .all(|(id, count)| is_champion(id) && is_number(count))
    })
}

/// The totals of one patch, to compare with another.
fn is_side(side: &Value) -> bool {
    let is_total = |role: &Value| has_only(role, &["games", "wins"]) && is_tally(role);
    let is_board = |board: &Value, roles: &[&str]| {
        has_only(board, &["matches", "bans", "champions"])
            && is_number(&board["matches"])
            && are_bans(&board["bans"])
            && are_champions(&board["champions"], roles, is_total)
    };
    has_only(side, &["patch", "ranked", "aram"])
        && is_word(&side["patch"])
        && is_board(&side["ranked"], &ROLES)
        && is_board(&side["aram"], &["ANY"])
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
    // Counts from before 0.8 have no matchups.
    let matchups = role["matchups"].is_null()
        || role["matchups"].as_object().is_some_and(|all| {
            all.iter()
                .all(|(id, one)| is_champion(id) && is_build(one, &[]))
        });
    let more = ["late", "versus", "duo", "matchups"];
    matchups && is_build(role, &more)
}

/// The builds of a role, or of a matchup, which has no `more`.
fn is_build(role: &Value, more: &[&str]) -> bool {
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
    let names = [
        "games", "wins", "runes", "spells", "start", "boots", "core", "skills",
    ];
    has_only(role, &[&names[..], more].concat())
        && is_tally(role)
        && ["spells", "start", "boots", "core"].into_iter().all(items)
        && (more.is_empty() || items("late"))
        && list("runes", &["primary", "secondary", "runes"], &|one| {
            is_number(&one["primary"])
                && is_number(&one["secondary"])
                && is_list(&one["runes"], 9..=9, is_number)
        })
        && list("skills", &["start", "max"], &|one| {
            is_word(&one["start"]) && is_word(&one["max"])
        })
        && (more.is_empty() || list("versus", &["id"], &|one| is_number(&one["id"])))
        // Counts from before 0.8 have no pairs.
        && (role["duo"].is_null()
            || list("duo", &["role", "id"], &|one| {
                ROLES.iter().any(|role| one["role"] == *role) && is_number(&one["id"])
            }))
}

fn are_champions(value: &Value, roles: &[&str], good: impl Fn(&Value) -> bool) -> bool {
    value.as_object().is_some_and(|champions| {
        champions.iter().all(|(id, all)| {
            is_champion(id)
                && has_only(all, roles)
                && all.as_object().is_some_and(|all| all.values().all(&good))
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
            "versus": [{"id": 17, "games": 3, "wins": 1}],
            "duo": [{"role": "JUNGLE", "id": 64, "games": 3, "wins": 1}],
            "matchups": {"17": {"games": 20, "wins": 11, "runes": [], "spells": [], "start": [], "boots": [],
                "core": [{"ids": [3068], "games": 6, "wins": 4}], "skills": []}}});
        let side = |patch: &str| {
            json!({"patch": patch,
                "ranked": {"matches": 3, "bans": {"17": 1}, "champions": {"54": {"TOP": {"games": 3, "wins": 1}}}},
                "aram": {"matches": 0, "bans": {}, "champions": {}}})
        };
        let good = json!({"format": 1, "platform": "euw1", "tier": "EMERALD_PLUS", "patch": "16.24",
            "patches": ["16.24"], "updated": 5, "matches": 9, "bans": {"17": 2},
            "champions": {"54": {"TOP": role}}, "aram": {"matches": 0, "champions": {}},
            "change": {"now": side("16.24"), "before": side("16.23")}});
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
            ("/champions/54/TOP/duo/0/role", json!("ANY")),
            ("/champions/54/TOP/duo/0/id", json!("64")),
            ("/champions/54/TOP/matchups", json!([])),
            (
                "/champions/54/TOP/matchups/17",
                json!({"games": 20, "wins": 11}),
            ),
            (
                "/champions/54/TOP/matchups/17/core/0",
                json!({"ids": [1], "games": 1, "wins": 2}),
            ),
            ("/champions/54/TOP/matchups/17/core/0/ids", json!(["<b>"])),
            ("/change", json!(1)),
            ("/change/now", json!(null)),
            ("/change/now/patch", json!("<b>")),
            ("/change/before/ranked/champions/54/TOP/wins", json!(4)),
            (
                "/change/before/ranked/champions/54/TOP",
                json!({"games": 3, "wins": 1, "runes": []}),
            ),
            ("/change/before/aram/matches", json!(-1)),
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
