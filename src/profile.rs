//! Turns League's answers about ranks and matches into what the window shows.

use serde_json::{Value, json};

const BLUE: i64 = 100;

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Solo and Flex, in that order. A queue without a rank has an empty `tier`.
pub fn ranks(stats: &Value) -> Value {
    let queue = |kind: &str, name: &str| {
        let found = list(&stats["queues"])
            .iter()
            .find(|queue| queue["queueType"] == kind);
        let queue = found.unwrap_or(&Value::Null);
        let tier = queue["tier"].as_str().filter(|tier| *tier != "NONE");
        json!({
            "name": name,
            "tier": tier.unwrap_or(""),
            "division": queue["division"].as_str().filter(|d| *d != "NA").unwrap_or(""),
            "lp": number(&queue["leaguePoints"]),
            "wins": number(&queue["wins"]),
            "losses": number(&queue["losses"]),
        })
    };
    json!([
        queue("RANKED_SOLO_5x5", "Solo"),
        queue("RANKED_FLEX_SR", "Flex")
    ])
}

/// What the header shows about a player.
pub fn person(account: &Value, stats: &Value) -> Value {
    json!({
        "puuid": account["puuid"],
        "name": account["gameName"],
        "tag": account["tagLine"],
        "level": account["summonerLevel"],
        "icon": account["profileIconId"],
        "ranks": ranks(stats),
    })
}

fn identity<'a>(game: &'a Value, participant: &Value) -> &'a Value {
    list(&game["participantIdentities"])
        .iter()
        .find(|identity| identity["participantId"] == participant["participantId"])
        .map_or(&Value::Null, |identity| &identity["player"])
}

/// The numbers of one player in one match.
fn player(participant: &Value) -> Value {
    let stats = &participant["stats"];
    let items: Vec<i64> = (0..7)
        .map(|slot| number(&stats[format!("item{slot}")]))
        .collect();
    json!({
        "champion": number(&participant["championId"]),
        "level": number(&stats["champLevel"]),
        "kills": number(&stats["kills"]),
        "deaths": number(&stats["deaths"]),
        "assists": number(&stats["assists"]),
        "cs": number(&stats["totalMinionsKilled"]) + number(&stats["neutralMinionsKilled"]),
        "gold": number(&stats["goldEarned"]),
        "damage": number(&stats["totalDamageDealtToChampions"]),
        "vision": number(&stats["visionScore"]),
        "multikill": number(&stats["largestMultiKill"]),
        "items": items,
        "spells": [number(&participant["spell1Id"]), number(&participant["spell2Id"])],
        "keystone": number(&stats["perk0"]),
        "style": number(&stats["perkSubStyle"]),
    })
}

/// One line of the match list, from the point of view of `puuid`.
pub fn summary(game: &Value, puuid: &str) -> Option<Value> {
    let participants = game["participants"].as_array()?;
    let me = participants
        .iter()
        .find(|participant| identity(game, participant)["puuid"] == puuid)?;
    let stats = &me["stats"];
    let aborted = game["endOfGameResult"]
        .as_str()
        .is_some_and(|result| result.starts_with("Abort"));
    let result = if aborted || stats["gameEndedInEarlySurrender"] == true {
        "Remake"
    } else if stats["win"] == true {
        "Win"
    } else {
        "Loss"
    };
    let mut line = player(me);
    line["id"] = json!(game["gameId"].as_i64()?);
    line["at"] = json!(number(&game["gameCreation"]));
    line["length"] = json!(number(&game["gameDuration"]));
    line["queue"] = json!(number(&game["queueId"]));
    line["result"] = json!(result);
    line["custom"] = json!(game["gameType"] == "CUSTOM_GAME" || game["gameMode"] == "PRACTICETOOL");
    Some(line)
}

/// Everything about one match. `timeline` may be missing.
pub fn detail(game: &Value, timeline: &Value, puuid: &str) -> Option<Value> {
    let participants = game["participants"].as_array()?;
    let team_of = |id: &Value| {
        participants
            .iter()
            .find(|participant| participant["participantId"] == *id)
            .map(|participant| number(&participant["teamId"]))
    };
    let mut mine = Value::Null;
    let mut teams = Vec::new();
    let mut ids: Vec<i64> = participants
        .iter()
        .map(|participant| number(&participant["teamId"]))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let totals = list(&game["teams"])
            .iter()
            .find(|team| number(&team["teamId"]) == id)
            .unwrap_or(&Value::Null);
        let mut players = Vec::new();
        for participant in participants {
            if number(&participant["teamId"]) != id {
                continue;
            }
            let who = identity(game, participant);
            let mut entry = player(participant);
            let me = who["puuid"] == puuid;
            entry["me"] = json!(me);
            // Empty when League hides the player. The page then shows the champion instead.
            entry["name"] = json!(who["gameName"].as_str().unwrap_or(""));
            entry["tag"] = json!(who["tagLine"].as_str().unwrap_or(""));
            entry["puuid"] = json!(who["puuid"].as_str().unwrap_or(""));
            if me {
                mine = entry.clone();
                let runes: Vec<i64> = (0..6)
                    .map(|slot| number(&participant["stats"][format!("perk{slot}")]))
                    .filter(|&rune| rune > 0)
                    .collect();
                mine["runes"] = json!(runes);
                mine["primary"] = json!(number(&participant["stats"]["perkPrimaryStyle"]));
                mine["team"] = json!(id);
            }
            players.push(entry);
        }
        let total = |key: &str| {
            players
                .iter()
                .map(|player| number(&player[key]))
                .sum::<i64>()
        };
        let (kills, gold) = (total("kills"), total("gold"));
        teams.push(json!({
            "id": id,
            "win": totals["win"] == "Win",
            "kills": kills,
            "gold": gold,
            "towers": number(&totals["towerKills"]),
            "dragons": number(&totals["dragonKills"]),
            "barons": number(&totals["baronKills"]),
            "players": players,
        }));
    }

    let my_team = mine["team"].as_i64().unwrap_or(BLUE);
    let frames = list(&timeline["frames"]);
    // How much gold my team was ahead, once a minute.
    let lead: Vec<i64> = frames
        .iter()
        .filter_map(|frame| frame["participantFrames"].as_object())
        .map(|players| {
            players.values().fold(0, |lead, player| {
                let gold = number(&player["totalGold"]);
                match team_of(&player["participantId"]) {
                    Some(team) if team == my_team => lead + gold,
                    Some(_) => lead - gold,
                    None => lead,
                }
            })
        })
        .collect();
    let events: Vec<Value> = frames
        .iter()
        .flat_map(|frame| list(&frame["events"]))
        .filter_map(|event| {
            let (what, team) = match event["type"].as_str()? {
                "ELITE_MONSTER_KILL" => (
                    monster(event["monsterType"].as_str()?, &event["monsterSubType"])?,
                    team_of(&event["killerId"])?,
                ),
                // Here `teamId` is the side that lost the building.
                "BUILDING_KILL" => {
                    let what = match event["buildingType"].as_str()? {
                        "TOWER_BUILDING" => "Tower",
                        "INHIBITOR_BUILDING" => "Inhibitor",
                        _ => return None,
                    };
                    let loser = event["teamId"].as_i64()?;
                    (what, 300 - loser)
                }
                _ => return None,
            };
            Some(json!({
                "at": number(&event["timestamp"]) / 1000,
                "what": what,
                "mine": team == my_team,
            }))
        })
        .collect();

    Some(json!({
        "id": number(&game["gameId"]),
        "length": number(&game["gameDuration"]),
        "queue": number(&game["queueId"]),
        "me": mine,
        "teams": teams,
        "lead": lead,
        "events": events,
    }))
}

fn monster(kind: &str, sub: &Value) -> Option<&'static str> {
    Some(match (kind, sub.as_str().unwrap_or("")) {
        ("DRAGON", "ELDER_DRAGON") => "Elder Dragon",
        ("DRAGON", "FIRE_DRAGON") => "Infernal Drake",
        ("DRAGON", "WATER_DRAGON") => "Ocean Drake",
        ("DRAGON", "EARTH_DRAGON") => "Mountain Drake",
        ("DRAGON", "AIR_DRAGON") => "Cloud Drake",
        ("DRAGON", "HEXTECH_DRAGON") => "Hextech Drake",
        ("DRAGON", "CHEMTECH_DRAGON") => "Chemtech Drake",
        ("DRAGON", _) => "Dragon",
        ("BARON_NASHOR", _) => "Baron",
        ("RIFTHERALD", _) => "Rift Herald",
        ("HORDE", _) => "Voidgrub",
        _ => return None,
    })
}

/// Names of everything that the window mentions, and where League keeps the pictures.
pub fn catalog(
    champions: &Value,
    items: &Value,
    runes: &Value,
    styles: &Value,
    spells: &Value,
    queues: &Value,
) -> Value {
    let table = |entries: &Value, icon: &str| {
        list(entries)
            .iter()
            .filter_map(|entry| {
                let id = entry["id"].as_i64()?.to_string();
                Some((id, json!({"name": entry["name"], "icon": entry[icon]})))
            })
            .collect::<serde_json::Map<_, _>>()
    };
    json!({
        "champion": table(champions, "squarePortraitPath"),
        "item": table(items, "iconPath"),
        "rune": table(runes, "iconPath"),
        "style": table(styles, "iconPath"),
        "spell": table(spells, "iconPath"),
        "queue": table(queues, ""),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn participant(id: i64, team: i64, win: bool) -> Value {
        json!({
            "participantId": id, "teamId": team, "championId": 20 + id,
            "spell1Id": 4, "spell2Id": 14,
            "stats": {"kills": id, "deaths": 2, "assists": 3, "win": win, "champLevel": 18,
                "totalMinionsKilled": 200, "neutralMinionsKilled": 12, "goldEarned": 10_000,
                "item0": 3157, "item6": 3340, "perk0": 8008, "perk1": 9111,
                "perkPrimaryStyle": 8000, "perkSubStyle": 8400},
        })
    }

    fn sample() -> Value {
        json!({
            "gameId": 77, "gameCreation": 1_700_000_000_000_i64, "gameDuration": 1800,
            "queueId": 420, "gameMode": "CLASSIC", "gameType": "MATCHED_GAME",
            "endOfGameResult": "GameComplete",
            "participants": [participant(1, 100, false), participant(2, 200, true)],
            "participantIdentities": [
                {"participantId": 1, "player": {"puuid": "", "gameName": "", "tagLine": ""}},
                {"participantId": 2, "player": {"puuid": "me", "gameName": "Me", "tagLine": "X"}},
            ],
            "teams": [{"teamId": 100, "win": "Fail", "towerKills": 1},
                      {"teamId": 200, "win": "Win", "towerKills": 9, "dragonKills": 3}],
        })
    }

    #[test]
    fn reads_ranks() {
        let stats = json!({"queues": [
            {"queueType": "RANKED_SOLO_5x5", "tier": "GOLD", "division": "II",
             "leaguePoints": 31, "wins": 40, "losses": 38}]});
        let ranks = ranks(&stats);
        assert_eq!(ranks[0]["tier"], "GOLD");
        assert_eq!(ranks[0]["lp"], 31);
        assert_eq!(ranks[1]["tier"], "");
    }

    #[test]
    fn summarises_a_match_for_the_right_player() {
        let line = summary(&sample(), "me").unwrap();
        assert_eq!(line["result"], "Win");
        assert_eq!(line["champion"], 22);
        assert_eq!(line["cs"], 212);
        assert_eq!(line["items"], json!([3157, 0, 0, 0, 0, 0, 3340]));
        assert_eq!(line["custom"], false);
        assert_eq!(summary(&sample(), "someone else"), None);
        assert_eq!(summary(&json!({"errorCode": "x"}), "me"), None);
    }

    #[test]
    fn remakes_are_neither_won_nor_lost() {
        let mut game = sample();
        game["participants"][1]["stats"]["gameEndedInEarlySurrender"] = json!(true);
        assert_eq!(summary(&game, "me").unwrap()["result"], "Remake");
        let mut game = sample();
        game["endOfGameResult"] = json!("Abort_Unexpected");
        assert_eq!(summary(&game, "me").unwrap()["result"], "Remake");
    }

    #[test]
    fn practice_is_marked() {
        let mut game = sample();
        game["gameMode"] = json!("PRACTICETOOL");
        assert_eq!(summary(&game, "me").unwrap()["custom"], true);
    }

    #[test]
    fn details_have_both_teams_and_the_timeline() {
        let timeline = json!({"frames": [
            {"participantFrames": {"1": {"participantId": 1, "totalGold": 500},
                                   "2": {"participantId": 2, "totalGold": 500}}, "events": []},
            {"participantFrames": {"1": {"participantId": 1, "totalGold": 900},
                                   "2": {"participantId": 2, "totalGold": 1500}}, "events": [
                {"type": "ELITE_MONSTER_KILL", "monsterType": "DRAGON",
                 "monsterSubType": "FIRE_DRAGON", "killerId": 2, "timestamp": 61_500},
                {"type": "BUILDING_KILL", "buildingType": "TOWER_BUILDING", "teamId": 200,
                 "timestamp": 70_000},
                {"type": "ELITE_MONSTER_KILL", "monsterType": "NEW_THING", "killerId": 1},
                {"type": "CHAMPION_KILL", "timestamp": 1}]},
        ]});
        let detail = detail(&sample(), &timeline, "me").unwrap();
        assert_eq!(detail["teams"].as_array().unwrap().len(), 2);
        assert_eq!(detail["teams"][1]["win"], true);
        assert_eq!(detail["teams"][1]["dragons"], 3);
        assert_eq!(detail["teams"][0]["players"][0]["name"], "");
        assert_eq!(detail["me"]["runes"], json!([8008, 9111]));
        assert_eq!(detail["lead"], json!([0, 600]));
        assert_eq!(
            detail["events"],
            json!([{"at": 61, "what": "Infernal Drake", "mine": true},
                   {"at": 70, "what": "Tower", "mine": false}])
        );
    }

    #[test]
    fn details_work_without_a_timeline() {
        let detail = detail(&sample(), &json!({"errorCode": "x"}), "me").unwrap();
        assert_eq!(detail["lead"], json!([]));
        assert_eq!(detail["events"], json!([]));
    }

    #[test]
    fn catalog_is_looked_up_by_number() {
        let nothing = Value::Null;
        let runes = json!([{"id": 8008, "name": "Lethal Tempo", "iconPath": "/a.png"}, {}]);
        let catalog = catalog(&nothing, &nothing, &runes, &nothing, &nothing, &nothing);
        assert_eq!(catalog["rune"]["8008"]["name"], "Lethal Tempo");
        assert_eq!(catalog["item"], json!({}));
    }
}
