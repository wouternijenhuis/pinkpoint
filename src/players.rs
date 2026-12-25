//! Players that the user looks up: by Riot ID, on the ladder, or from the list of those they follow.

use serde_json::{Value, json};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Ladders that League has, with how the page calls the queue.
pub const QUEUES: [&str; 2] = ["RANKED_SOLO_5x5", "RANKED_FLEX_SR"];
pub const TIERS: [&str; 3] = ["CHALLENGER", "GRANDMASTER", "MASTER"];
/// Players in one answer. League tells their names in one request.
pub const PAGE: usize = 50;
const MOST_FOLLOWED: usize = 100;

/// Splits `Name#TAG`. `None` if it cannot be a Riot ID.
pub fn riot_id(text: &str) -> Option<(&str, &str)> {
    let (name, tag) = text.trim().rsplit_once('#')?;
    let (name, tag) = (name.trim(), tag.trim());
    let fits = |part: &str, longest: usize| {
        (1..=longest).contains(&part.chars().count()) && !part.chars().any(char::is_control)
    };
    (fits(name, 24) && fits(tag, 8)).then_some((name, tag))
}

/// Text that is safe as a value in an address.
pub fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

/// One page of a ladder, without names, and how many players the ladder has.
pub fn ladder(answer: &Value, from: usize) -> Option<(Vec<Value>, usize)> {
    let mut all: Vec<&Value> = answer["divisions"]
        .as_array()?
        .iter()
        .filter_map(|division| division["standings"].as_array())
        .flatten()
        .collect();
    all.sort_by_key(|one| one["position"].as_i64());
    let page = all
        .iter()
        .skip(from)
        .take(PAGE)
        .map(|one| {
            json!({"puuid": one["puuid"], "summoner": one["summonerId"], "place": one["position"],
                "lp": one["leaguePoints"], "wins": one["wins"], "losses": one["losses"]})
        })
        .collect();
    Some((page, all.len()))
}

/// Puts names from League beside the players of a page.
pub fn with_names(page: &mut [Value], names: &Value) {
    for one in page {
        let known = names
            .as_array()
            .into_iter()
            .flatten()
            .find(|name| name["puuid"] == one["puuid"]);
        if let Some(known) = known {
            one["name"] = known["gameName"].clone();
            one["tag"] = known["tagLine"].clone();
            one["icon"] = known["profileIconId"].clone();
        }
    }
}

/// The players the user follows, last added first. `None` if the file cannot be read now.
pub fn followed(file: &Path) -> Option<Vec<Value>> {
    let text = match fs::read(file) {
        Ok(text) => text,
        Err(error) => return (error.kind() == ErrorKind::NotFound).then(Vec::new),
    };
    if let Ok(all) = serde_json::from_slice(&text) {
        return Some(all);
    }
    // Kept aside, because it may still be repaired by hand.
    fs::rename(file, file.with_extension("damaged")).ok()?;
    Some(Vec::new())
}

/// Adds or removes a player. `None` if nothing was saved.
pub fn follow(file: &Path, player: &Value, wanted: bool) -> Option<Vec<Value>> {
    let text = |name: &str| player[name].as_str().filter(|text| !text.is_empty());
    let mut all = followed(file)?;
    let puuid = text("puuid")?;
    all.retain(|one| one["puuid"] != puuid);
    if wanted {
        if all.len() >= MOST_FOLLOWED {
            return None;
        }
        let icon = player["icon"].as_i64().unwrap_or(0);
        all.insert(
            0,
            json!({"puuid": puuid, "name": text("name")?, "tag": text("tag")?, "icon": icon}),
        );
    }
    let copy = file.with_extension("new");
    fs::create_dir_all(file.parent()?).ok()?;
    fs::write(&copy, json!(all).to_string()).ok()?;
    fs::rename(copy, file).ok()?;
    Some(all)
}

const OLDEST_BUILD_MS: i64 = 45 * 24 * 60 * 60 * 1000;

/// Leaves out builds from long ago, and roles without any.
pub fn drop_old(roles: &mut Value, now: i64) {
    let Some(roles) = roles.as_object_mut() else {
        return;
    };
    roles.retain(|_, builds| {
        let Some(builds) = builds.as_array_mut() else {
            return false;
        };
        builds.retain(|one| now - one["at"].as_i64().unwrap_or(0) < OLDEST_BUILD_MS);
        !builds.is_empty()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_riot_id() {
        assert_eq!(riot_id(" Some One #EUW "), Some(("Some One", "EUW")));
        assert_eq!(riot_id("a#b#c"), Some(("a#b", "c")));
        for wrong in ["", "name", "#EUW", "name#", "a\nb#c", "name#waytoolong"] {
            assert_eq!(riot_id(wrong), None, "{wrong}");
        }
        assert_eq!(encode("Zoë &=1/.."), "Zo%C3%AB%20%26%3D1%2F..");
    }

    #[test]
    fn shows_a_ladder_by_place() {
        let one = |place: i64| {
            json!({"puuid": format!("p{place}"), "summonerId": place, "position": place,
                "leaguePoints": 9, "wins": 3, "losses": 1, "summonerName": ""})
        };
        let places: Vec<Value> = (1..=60).rev().map(one).collect();
        let answer = json!({"divisions": [{"standings": places}]});
        let (mut page, all) = ladder(&answer, 0).unwrap();
        assert_eq!((page.len(), all), (PAGE, 60));
        assert_eq!(page[0]["place"], 1);
        assert_eq!(ladder(&answer, 50).unwrap().0.len(), 10);
        assert_eq!(ladder(&answer, 90).unwrap().0.len(), 0);
        assert!(ladder(&json!({"errorCode": "x"}), 0).is_none());
        with_names(
            &mut page,
            &json!([{"puuid": "p2", "gameName": "Two", "tagLine": "T", "profileIconId": 5}]),
        );
        assert_eq!(page[1]["name"], "Two");
        assert!(page[0]["name"].is_null());
    }

    #[test]
    fn keeps_whom_the_user_follows() {
        let folder = std::env::temp_dir().join(format!("pinkpoint-players-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let file = folder.join("players.json");
        assert_eq!(followed(&file), Some(Vec::new()));
        let player = |id: &str| json!({"puuid": id, "name": "N", "tag": "T", "icon": 3, "more": 1});
        follow(&file, &player("a"), true).unwrap();
        follow(&file, &player("b"), true).unwrap();
        assert_eq!(follow(&file, &player("a"), true).unwrap().len(), 2);
        let all = followed(&file).unwrap();
        assert_eq!(
            all[0],
            json!({"puuid": "a", "name": "N", "tag": "T", "icon": 3})
        );
        assert!(follow(&file, &json!({"puuid": "c"}), true).is_none());
        follow(&file, &json!({"puuid": "a"}), false).unwrap();
        assert_eq!(followed(&file).unwrap().len(), 1);
        fs::write(&file, "{").unwrap();
        assert_eq!(followed(&file), Some(Vec::new()));
        assert!(folder.join("players.damaged").exists());
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn leaves_out_old_builds() {
        let mut roles = json!({"TOP": [{"at": 9}, {"at": 1}], "JUNGLE": [{"at": 1}], "MIDDLE": 5});
        drop_old(&mut roles, 5 + OLDEST_BUILD_MS);
        assert_eq!(roles, json!({"TOP": [{"at": 9}]}));
        let mut nothing = Value::Null;
        drop_old(&mut nothing, 1);
        assert!(nothing.is_null());
    }
}
