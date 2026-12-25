//! Turns League's answers about ranks and matches into what the window shows.

use serde_json::{Value, json};
use std::collections::HashMap;

const BLUE: i64 = 100;

fn number(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// Number and name of a champion, by the name that the running game uses.
pub fn champion_by_alias<'a>(catalog: &'a Value, alias: &str) -> Option<(i64, &'a str)> {
    catalog["champion"]
        .as_object()?
        .iter()
        .find_map(|(id, one)| {
            let same = one["alias"].as_str()?.eq_ignore_ascii_case(alias);
            same.then_some((id.parse().ok()?, one["name"].as_str()?))
        })
}

/// What the user does on average.
#[derive(Clone, Debug, PartialEq)]
pub struct Usual {
    /// Per minute.
    pub cs: f64,
    pub kda: f64,
}

/// Averages over the last matches on Summoner's Rift: with this champion if there are enough, else
/// with all of them. The window counts in the same way, in `usual` of `core.js`.
pub fn usual(matches: &[Value], champion: i64) -> Option<Usual> {
    let lanes: Vec<&Value> = matches
        .iter()
        .filter(|one| {
            one["custom"] != true
                && matches!(one["result"].as_str(), Some("Win" | "Loss"))
                && matches!(number(&one["queue"]), 400 | 420 | 430 | 440 | 480 | 490)
        })
        .collect();
    let same: Vec<&Value> = lanes
        .iter()
        .copied()
        .filter(|one| number(&one["champion"]) == champion)
        .collect();
    let mut games = if same.len() >= 5 { same } else { lanes };
    games.truncate(30);
    let sum = |key: &str| games.iter().map(|one| number(&one[key])).sum::<i64>() as f64;
    let minutes = sum("length") / 60.0;
    (games.len() >= 3 && minutes > 0.0).then(|| Usual {
        cs: sum("cs") / minutes,
        kda: (sum("kills") + sum("assists")) / sum("deaths").max(1.0),
    })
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

/// Where the damage went and came from, and other totals that only the details show.
fn amounts(stats: &Value) -> Value {
    json!({
        "physical": number(&stats["physicalDamageDealtToChampions"]),
        "magic": number(&stats["magicDamageDealtToChampions"]),
        "true": number(&stats["trueDamageDealtToChampions"]),
        "taken": number(&stats["totalDamageTaken"]),
        "blocked": number(&stats["damageSelfMitigated"]),
        "healed": number(&stats["totalHeal"]),
        "towers": number(&stats["damageDealtToTurrets"]),
        "objectives": number(&stats["damageDealtToObjectives"]),
        "crowd": number(&stats["timeCCingOthers"]),
        "wards": number(&stats["wardsPlaced"]),
        "cleared": number(&stats["wardsKilled"]),
        "control": number(&stats["visionWardsBoughtInGame"]),
    })
}

/// All six runes, each with the three numbers that League counted for it.
fn runes(stats: &Value) -> Vec<Value> {
    (0..6)
        .filter_map(|slot| {
            let id = number(&stats[format!("perk{slot}")]);
            let counted: Vec<i64> = (1..4)
                .map(|n| number(&stats[format!("perk{slot}Var{n}")]))
                .collect();
            (id > 0).then(|| json!({"id": id, "counted": counted}))
        })
        .collect()
}

pub const ROLES: [&str; 5] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];

const SMITE: i64 = 11;

fn has_smite(participant: &Value) -> bool {
    [&participant["spell1Id"], &participant["spell2Id"]]
        .iter()
        .any(|spell| number(spell) == SMITE)
}

/// The lane at a place on Summoner's Rift: 0 top, 1 middle, 2 bottom. `None` in the jungle.
fn lane_at(position: &Value) -> Option<usize> {
    let (x, y) = (position["x"].as_i64()?, position["y"].as_i64()?);
    if (x - y).abs() < 2_200 {
        Some(1)
    } else if y > x && (x < 3_600 || y > 11_300) {
        Some(0)
    } else if x > y && (y < 3_600 || x > 11_300) {
        Some(2)
    } else {
        None
    }
}

/// The role of every player, by participant number: from where they stood early in the game, or
/// else from League's own words. Empty if either team is unclear, because a wrong matchup is worse
/// than none.
fn roles(participants: &[Value], frames: &[Value]) -> HashMap<i64, &'static str> {
    let mut found = HashMap::new();
    for team in [100, 200] {
        let players: Vec<&Value> = participants
            .iter()
            .filter(|one| number(&one["teamId"]) == team)
            .collect();
        match roles_by_place(&players, frames) {
            Some(team) => found.extend(team),
            None => return roles_by_name(participants),
        }
    }
    found
}

fn roles_by_place(team: &[&Value], frames: &[Value]) -> Option<Vec<(i64, &'static str)>> {
    /// Minutes in which players are usually in their own lane.
    const EARLY: std::ops::Range<usize> = 3..11;
    /// Of those, how many somebody has to be there.
    const ENOUGH: usize = 3;
    let (junglers, lanes): (Vec<&Value>, Vec<&Value>) = team.iter().partition(|one| has_smite(one));
    let ([jungler], [_, _, _, _]) = (junglers.as_slice(), lanes.as_slice()) else {
        return None;
    };
    let seen: Vec<[usize; 3]> = lanes
        .iter()
        .map(|one| {
            let mut seen = [0; 3];
            for frame in frames.get(EARLY).unwrap_or_default() {
                let players = frame["participantFrames"].as_object();
                let place = players
                    .into_iter()
                    .flat_map(|players| players.values())
                    .find(|player| player["participantId"] == one["participantId"])
                    .and_then(|player| lane_at(&player["position"]));
                if let Some(lane) = place {
                    seen[lane] += 1;
                }
            }
            seen
        })
        .collect();
    // Who was in the top and the middle lane most. The other two share the bottom lane.
    let (top, middle) = (0..4)
        .flat_map(|top| (0..4).map(move |middle| (top, middle)))
        .filter(|(top, middle)| top != middle)
        .max_by_key(|&(top, middle)| {
            (0..4)
                .map(|at| match at {
                    _ if at == top => seen[at][0],
                    _ if at == middle => seen[at][1],
                    _ => seen[at][2],
                })
                .sum::<usize>()
        })?;
    let mut bottom: Vec<usize> = (0..4).filter(|&at| at != top && at != middle).collect();
    bottom.sort_by_key(|&at| std::cmp::Reverse(number(&lanes[at]["stats"]["totalMinionsKilled"])));
    let clear = seen[top][0] >= ENOUGH
        && seen[middle][1] >= ENOUGH
        && bottom.iter().all(|&at| seen[at][2] >= ENOUGH);
    let id = |one: &Value| number(&one["participantId"]);
    clear.then(|| {
        vec![
            (id(jungler), "JUNGLE"),
            (id(lanes[top]), "TOP"),
            (id(lanes[middle]), "MIDDLE"),
            (id(lanes[bottom[0]]), "BOTTOM"),
            (id(lanes[bottom[1]]), "UTILITY"),
        ]
    })
}

/// League often calls the top lane "jungle" too, so Smite decides. Empty unless both teams have
/// each role exactly once.
fn roles_by_name(participants: &[Value]) -> HashMap<i64, &'static str> {
    let mut found = HashMap::new();
    for participant in participants {
        let place = &participant["timeline"];
        let role = match (place["lane"].as_str(), place["role"].as_str()) {
            _ if has_smite(participant) => "JUNGLE",
            (_, Some("SUPPORT" | "DUO_SUPPORT")) => "UTILITY",
            (Some("TOP" | "JUNGLE"), _) => "TOP",
            (Some("MIDDLE" | "MID"), _) => "MIDDLE",
            (Some("BOTTOM" | "BOT"), _) => "BOTTOM",
            _ => return HashMap::new(),
        };
        found.insert(number(&participant["participantId"]), role);
    }
    let complete = participants.len() == 10
        && [100, 200].iter().all(|&team| {
            ROLES.iter().all(|role| {
                participants
                    .iter()
                    .filter(|one| number(&one["teamId"]) == team)
                    .filter(|one| found.get(&number(&one["participantId"])) == Some(role))
                    .count()
                    == 1
            })
        });
    if complete { found } else { HashMap::new() }
}

/// The totals of one player at a minute: CS and gold.
fn totals_at(frames: &[Value], minute: usize, participant: i64) -> Option<(i64, i64)> {
    let players = frames.get(minute)?["participantFrames"].as_object()?;
    let one = players
        .values()
        .find(|one| number(&one["participantId"]) == participant)?;
    let cs = number(&one["minionsKilled"]) + number(&one["jungleMinionsKilled"]);
    Some((cs, number(&one["totalGold"])))
}

/// What the timeline tells about one player, small enough to keep for every match. `null` as long
/// as League has no timeline.
fn moments(game: &Value, frames: &[Value], me: i64, foe: Option<i64>) -> Value {
    if frames.is_empty() {
        return Value::Null;
    }
    // The last frame is the end of the game, not a whole minute.
    let whole = usize::try_from(number(&game["gameDuration"]) / 60).unwrap_or(0);
    let at = |minute: usize, who: Option<i64>| {
        who.filter(|_| minute <= whole)
            .and_then(|who| totals_at(frames, minute, who))
    };
    let deaths: Vec<i64> = frames
        .iter()
        .flat_map(|frame| list(&frame["events"]))
        .filter(|event| event["type"] == "CHAMPION_KILL" && number(&event["victimId"]) == me)
        .map(|event| number(&event["timestamp"]) / 1000)
        .collect();
    json!({
        "cs10": at(10, Some(me)).map(|(cs, _)| cs),
        "foe_cs10": at(10, foe).map(|(cs, _)| cs),
        "gold15": at(15, Some(me)).map(|(_, gold)| gold),
        "foe_gold15": at(15, foe).map(|(_, gold)| gold),
        "deaths": deaths,
    })
}

/// What the match list lacks and only the full match tells: role, lane opponent, team totals and
/// a few moments. `timeline` may be missing.
pub fn matchup(game: &Value, timeline: &Value, puuid: &str) -> Option<Value> {
    let frames = list(&timeline["frames"]);
    let participants = game["participants"].as_array()?;
    let me = participants
        .iter()
        .find(|participant| identity(game, participant)["puuid"] == puuid)?;
    let roles = roles(participants, frames);
    let role = roles.get(&number(&me["participantId"]));
    let versus = participants.iter().find(|one| {
        role.is_some()
            && one["teamId"] != me["teamId"]
            && roles.get(&number(&one["participantId"])) == role
    });
    let total = |key: &str| -> i64 {
        participants
            .iter()
            .filter(|one| one["teamId"] == me["teamId"])
            .map(|one| number(&one["stats"][key]))
            .sum()
    };
    // Named here because the match list only knows the player. For "played with" on the first page.
    let mates: Vec<Value> = participants
        .iter()
        .filter(|one| one["teamId"] == me["teamId"])
        .map(|one| identity(game, one))
        .filter(|who| who["puuid"] != puuid && !who["puuid"].as_str().unwrap_or("").is_empty())
        .map(|who| json!({"puuid": who["puuid"], "name": who["gameName"]}))
        .collect();
    Some(json!({
        "mates": mates,
        "role": role.unwrap_or(&""),
        "versus": versus.map_or(0, |one| number(&one["championId"])),
        "team_kills": total("kills"),
        "team_damage": total("totalDamageDealtToChampions"),
        "control": number(&me["stats"]["visionWardsBoughtInGame"]),
        "moments": moments(game, frames, number(&me["participantId"]),
            versus.map(|one| number(&one["participantId"]))),
    }))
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
    line["team"] = json!(number(&me["teamId"]));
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
    let frames = list(&timeline["frames"]);
    let roles = roles(participants, frames);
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
            let stats = &participant["stats"];
            let number_of = number(&participant["participantId"]);
            entry["id"] = json!(number_of);
            entry["role"] = json!(roles.get(&number_of).unwrap_or(&""));
            entry["primary"] = json!(number(&stats["perkPrimaryStyle"]));
            entry["runes"] = json!(runes(stats));
            entry["totals"] = amounts(stats);
            entry["me"] = json!(me);
            // Empty when League hides the player. The page then shows the champion instead.
            entry["name"] = json!(who["gameName"].as_str().unwrap_or(""));
            entry["tag"] = json!(who["tagLine"].as_str().unwrap_or(""));
            entry["puuid"] = json!(who["puuid"].as_str().unwrap_or(""));
            if me {
                mine = entry.clone();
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
            "heralds": number(&totals["riftHeraldKills"]),
            "grubs": number(&totals["hordeKills"]),
            "inhibitors": number(&totals["inhibitorKills"]),
            "bans": list(&totals["bans"])
                .iter()
                .map(|ban| number(&ban["championId"]))
                .filter(|&champion| champion > 0)
                .collect::<Vec<_>>(),
            "players": players,
        }));
    }

    let my_team = mine["team"].as_i64().unwrap_or(BLUE);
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
            // Who took part. The page shows it only for the player whose match this is.
            let mut who = list(&event["assistingParticipantIds"]).to_vec();
            who.push(event["killerId"].clone());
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
                "who": who,
                "x": number(&event["position"]["x"]),
                "y": number(&event["position"]["y"]),
            }))
        })
        .collect();
    let kills: Vec<Value> = frames
        .iter()
        .flat_map(|frame| list(&frame["events"]))
        .filter(|event| event["type"] == "CHAMPION_KILL")
        .map(|event| {
            json!({
                "at": number(&event["timestamp"]) / 1000,
                "killer": number(&event["killerId"]),
                "victim": number(&event["victimId"]),
                "assists": event["assistingParticipantIds"].as_array().cloned().unwrap_or_default(),
                "x": number(&event["position"]["x"]),
                "y": number(&event["position"]["y"]),
            })
        })
        .collect();

    Some(json!({
        "id": number(&game["gameId"]),
        "length": number(&game["gameDuration"]),
        "queue": number(&game["queueId"]),
        "me": mine,
        "teams": teams,
        "map": number(&game["mapId"]),
        "lead": lead,
        "events": events,
        "kills": kills,
        "series": series(frames),
    }))
}

/// Gold, experience, CS and level of every player, once a minute.
fn series(frames: &[Value]) -> Value {
    let mut players = serde_json::Map::new();
    for frame in frames {
        for (id, player) in frame["participantFrames"].as_object().into_iter().flatten() {
            let line = players
                .entry(id.clone())
                .or_insert_with(|| json!({"gold": [], "xp": [], "cs": [], "level": []}));
            let cs = number(&player["minionsKilled"]) + number(&player["jungleMinionsKilled"]);
            for (key, value) in [
                ("gold", number(&player["totalGold"])),
                ("xp", number(&player["xp"])),
                ("cs", cs),
                ("level", number(&player["level"])),
            ] {
                if let Some(values) = line[key].as_array_mut() {
                    values.push(json!(value));
                }
            }
        }
    }
    Value::Object(players)
}

/// Readable text from League's descriptions, which mix in their own tags and `@placeholders@`.
pub fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in text.chars() {
        match c {
            '<' => {
                tag = true;
                out.push(' ');
            }
            '>' if tag => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    let words: Vec<&str> = out
        .split_whitespace()
        .filter(|word| !word.contains('@') && !word.contains("{{"))
        .collect();
    let mut out = words.join(" ");
    for mark in [".", ",", ":", ";", ")", "%"] {
        out = out.replace(&format!(" {mark}"), mark);
    }
    out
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
pub const CATALOG_FORMAT: i64 = 2;

/// Title, abilities and art of one champion. Paths stay in it for `picture_path`.
pub fn champion(file: &Value) -> Option<Value> {
    let ability = |ability: &Value, key: &str| {
        json!({
            "key": key,
            "name": ability["name"],
            "text": plain(ability["description"].as_str().unwrap_or("")),
            "icon": ability["abilityIconPath"],
        })
    };
    let mut abilities = vec![ability(&file["passive"], "Passive")];
    for spell in list(&file["spells"]) {
        let key = spell["spellKey"].as_str().unwrap_or("").to_uppercase();
        abilities.push(ability(spell, &key));
    }
    let skin = &file["skins"][0];
    Some(json!({
        "id": file["id"].as_i64()?,
        "name": file["name"],
        "title": file["title"],
        "roles": file["roles"],
        "damage": file["tacticalInfo"]["damageType"],
        "abilities": abilities,
        "splash": skin["splashPath"],
    }))
}

pub fn catalog(
    champions: &Value,
    items: &Value,
    runes: &Value,
    styles: &Value,
    spells: &Value,
    queues: &Value,
) -> Value {
    let table = |entries: &Value, icon: &str, more: &dyn Fn(&Value, &mut Value)| {
        list(entries)
            .iter()
            .filter_map(|entry| {
                let id = entry["id"].as_i64()?.to_string();
                let mut line = json!({"name": entry["name"], "icon": entry[icon]});
                more(entry, &mut line);
                Some((id, line))
            })
            .collect::<serde_json::Map<_, _>>()
    };
    let text = |value: &Value| json!(plain(value.as_str().unwrap_or("")));
    let nothing = |_: &Value, _: &mut Value| {};
    let trees: Vec<Value> = list(styles)
        .iter()
        .map(|style| {
            let slots: Vec<&Value> = list(&style["slots"])
                .iter()
                .map(|slot| &slot["perks"])
                .collect();
            json!({"id": style["id"], "slots": slots})
        })
        .collect();
    json!({
        "format": CATALOG_FORMAT,
        "champion": table(champions, "squarePortraitPath", &|entry, line| {
            // The running game and Lolalytics use this name.
            line["alias"] = entry["alias"].clone();
        }),
        "item": table(items, "iconPath", &|entry, line| {
            line["text"] = text(&entry["description"]);
            line["price"] = json!(number(&entry["priceTotal"]));
            line["kinds"] = entry["categories"].clone();
            // Higher numbers are copies for other modes.
            line["shop"] = json!(
                entry["inStore"] == true
                    && entry["displayInItemSets"] != false
                    && number(&entry["priceTotal"]) > 0
                    && entry["requiredChampion"].as_str().unwrap_or("").is_empty()
                    && number(&entry["id"]) < 10_000
            );
            line["finished"] = json!(list(&entry["to"]).is_empty());
        }),
        "rune": table(runes, "iconPath", &|entry, line| {
            line["text"] = text(&entry["shortDesc"]);
            line["counts"] = entry["endOfGameStatDescs"].clone();
        }),
        "style": table(styles, "iconPath", &nothing),
        "spell": table(spells, "iconPath", &|entry, line| {
            line["text"] = text(&entry["description"]);
        }),
        "queue": table(queues, "", &nothing),
        "trees": trees,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn averages_prefer_the_same_champion() {
        let catalog = json!({"champion": {"62": {"alias": "MonkeyKing", "name": "Wukong"}}});
        assert_eq!(
            champion_by_alias(&catalog, "monkeyking"),
            Some((62, "Wukong"))
        );
        assert_eq!(champion_by_alias(&catalog, ""), None);
        let one = |champion: i64, cs: i64, queue: i64| {
            json!({"champion": champion, "cs": cs, "queue": queue, "length": 1200,
                   "kills": 4, "deaths": 2, "assists": 4, "result": "Win", "custom": false})
        };
        let mut matches = vec![one(1, 100, 420), one(1, 100, 420), one(1, 900, 450)];
        assert_eq!(usual(&matches, 1), None);
        matches.push(one(2, 160, 420));
        assert_eq!(usual(&matches, 1), Some(Usual { cs: 6.0, kda: 4.0 }));
        matches.extend([one(1, 100, 420), one(1, 100, 420), one(1, 100, 420)]);
        assert_eq!(usual(&matches, 1).unwrap().cs, 5.0);
    }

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
        assert_eq!(detail["me"]["runes"][0]["id"], 8008);
        assert_eq!(detail["me"]["runes"][1]["counted"], json!([0, 0, 0]));
        assert_eq!(detail["series"]["2"]["gold"], json!([500, 1500]));
        assert_eq!(detail["kills"].as_array().unwrap().len(), 1);
        assert_eq!(detail["lead"], json!([0, 600]));
        assert_eq!(
            detail["events"],
            json!([{"at": 61, "what": "Infernal Drake", "mine": true, "who": [2], "x": 0, "y": 0},
                   {"at": 70, "what": "Tower", "mine": false, "who": [null], "x": 0, "y": 0}])
        );
    }

    #[test]
    fn details_work_without_a_timeline() {
        let detail = detail(&sample(), &json!({"errorCode": "x"}), "me").unwrap();
        assert_eq!(detail["lead"], json!([]));
        assert_eq!(detail["events"], json!([]));
    }

    /// Ten players as League reports them, with the top laners marked as junglers.
    fn full_game() -> Value {
        let lanes = [
            ("JUNGLE", "NONE"),
            ("JUNGLE", "NONE"),
            ("MIDDLE", "SOLO"),
            ("BOTTOM", "CARRY"),
            ("BOTTOM", "SUPPORT"),
        ];
        let mut game = sample();
        let (mut participants, mut identities) = (Vec::new(), Vec::new());
        for index in 0..10 {
            let (lane, role) = lanes[index % 5];
            let id = index as i64 + 1;
            let mut one = participant(id, if index < 5 { 100 } else { 200 }, index < 5);
            one["timeline"] = json!({"lane": lane, "role": role});
            one["spell2Id"] = json!(if index % 5 == 1 { 11 } else { 14 });
            participants.push(one);
            identities.push(json!({"participantId": id, "player": {"puuid": format!("p{id}")}}));
        }
        game["participants"] = json!(participants);
        game["participantIdentities"] = json!(identities);
        game
    }

    #[test]
    fn finds_the_lane_opponent() {
        let mut game = full_game();
        let none = Value::Null;
        let top = matchup(&game, &none, "p1").unwrap();
        assert_eq!((&top["role"], &top["versus"]), (&json!("TOP"), &json!(26)));
        assert_eq!(top["team_kills"], 15);
        assert_eq!(matchup(&game, &none, "p7").unwrap()["role"], "JUNGLE");
        // Without a jungler on one side, nobody's lane is certain.
        game["participants"][1]["spell2Id"] = json!(4);
        let unsure = matchup(&game, &none, "p3").unwrap();
        assert_eq!(
            (&unsure["role"], &unsure["versus"]),
            (&json!(""), &json!(0))
        );
        assert_eq!(matchup(&sample(), &none, "me").unwrap()["role"], "");
    }

    #[test]
    fn places_correct_the_lanes_and_give_the_moments() {
        // League's words are wrong here: the top laners are "middle" and the supports have none.
        let mut game = full_game();
        let places = [
            (1500, 11_000),
            (7000, 5000),
            (7400, 7400),
            (12_500, 2000),
            (12_000, 1900),
        ];
        for index in 0..10 {
            let one = &mut game["participants"][index];
            one["timeline"] = json!({"lane": "MIDDLE", "role": "SOLO"});
            one["stats"]["totalMinionsKilled"] = json!(if index % 5 == 4 { 30 } else { 200 });
        }
        let frames: Vec<Value> = (0..=30)
            .map(|minute| {
                let players: serde_json::Map<String, Value> = (0..10)
                    .map(|index| {
                        let (x, y) = places[index % 5];
                        let per = if index < 5 { 7 } else { 6 };
                        (
                            format!("{}", index + 1),
                            json!({"participantId": index + 1,
                            "minionsKilled": minute * per, "jungleMinionsKilled": 1,
                            "totalGold": minute * per * 60, "position": {"x": x, "y": y}}),
                        )
                    })
                    .collect();
                json!({"participantFrames": players, "events": if minute == 4 {
                    json!([{"type": "CHAMPION_KILL", "victimId": 1, "timestamp": 245_000},
                           {"type": "CHAMPION_KILL", "victimId": 6, "timestamp": 246_000}])
                } else { json!([]) }})
            })
            .collect();
        let timeline = json!({"frames": frames});
        let top = matchup(&game, &timeline, "p1").unwrap();
        assert_eq!((&top["role"], &top["versus"]), (&json!("TOP"), &json!(26)));
        assert_eq!(
            top["moments"],
            json!({"cs10": 71, "foe_cs10": 61, "gold15": 6300, "foe_gold15": 5400, "deaths": [245]})
        );
        assert_eq!(matchup(&game, &timeline, "p10").unwrap()["role"], "UTILITY");
        assert_eq!(matchup(&game, &timeline, "p4").unwrap()["role"], "BOTTOM");
        // A game that ended before the minute has no number for it.
        game["gameDuration"] = json!(840);
        let short = matchup(&game, &timeline, "p1").unwrap();
        assert_eq!(short["moments"]["cs10"], 71);
        assert_eq!(short["moments"]["gold15"], Value::Null);
        assert_eq!(
            matchup(&game, &Value::Null, "p1").unwrap()["moments"],
            Value::Null
        );
    }

    #[test]
    fn descriptions_become_plain_text() {
        let text = "Gain <speed>10 Move Speed</speed>.<br><br>Now: +@f1@ <b>50</b> %";
        assert_eq!(plain(text), "Gain 10 Move Speed. Now: 50%");
        assert_eq!(plain("1 > 0"), "1 > 0");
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
