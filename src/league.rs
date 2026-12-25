//! Understands what League's own local services report. Nothing here talks to them.

use crate::profile::Usual;
use serde_json::{Value, json};

/// What the first version called its rune page.
const OLD_PAGE_NAME: &str = "Pinkpoint";

const SUMMONERS_RIFT: i64 = 11;

/// Where League is installed, from Riot's `product_settings.yaml`.
pub fn install_path(settings: &str) -> Option<&str> {
    let line = settings
        .lines()
        .find_map(|line| line.trim().strip_prefix("product_install_full_path:"))?;
    Some(line.trim().trim_matches('"')).filter(|path| !path.is_empty())
}

/// Port and password from the client's `lockfile`: `name:process:port:password:protocol`.
pub fn parse_lockfile(text: &str) -> Option<(u16, &str)> {
    let mut parts = text.trim().split(':').skip(2);
    Some((parts.next()?.parse().ok()?, parts.next()?))
}

pub fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for chunk in bytes.chunks(3) {
        let byte = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let group = byte(0) << 16 | byte(1) << 8 | byte(2);
        for i in 0..4 {
            if i <= chunk.len() {
                text.push(DIGITS[(group >> (18 - 6 * i)) as usize & 63].into());
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// What the player has picked, or is about to pick, in champion select.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub champion: i64,
    /// As the client writes it in rune requests, such as `TOP`. `NONE` in modes without roles.
    pub position: String,
}

pub fn pick(session: &Value) -> Option<Pick> {
    let cell = session["localPlayerCellId"].as_i64()?;
    let me = session["myTeam"]
        .as_array()?
        .iter()
        .find(|player| player["cellId"].as_i64() == Some(cell))?;
    let champion = [&me["championId"], &me["championPickIntent"]]
        .into_iter()
        .filter_map(Value::as_i64)
        .find(|&id| id > 0)?;
    let position = match me["assignedPosition"].as_str() {
        None | Some("") => "NONE".to_owned(),
        Some(position) => position.to_uppercase(),
    };
    Some(Pick { champion, position })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunePage {
    pub title: String,
    pub keystone: String,
    /// The smaller runes, to tell two pages with the same keystone apart.
    pub detail: String,
    primary: i64,
    secondary: i64,
    perks: Vec<i64>,
    /// Summoner spells that go with the page.
    pub spells: Vec<i64>,
}

fn numbers(value: &Value) -> Vec<i64> {
    let list = value.as_array().map_or(&[][..], Vec::as_slice);
    list.iter().filter_map(Value::as_i64).collect()
}

fn style_name(id: i64) -> &'static str {
    match id {
        8000 => "Precision",
        8100 => "Domination",
        8200 => "Sorcery",
        8300 => "Inspiration",
        8400 => "Resolve",
        _ => "Other",
    }
}

/// Riot's own recommended pages. Incomplete ones are left out.
pub fn rune_pages(recommended: &Value) -> Vec<RunePage> {
    let read = |page: &Value| {
        let runes = page["perks"].as_array()?;
        let perks: Vec<i64> = runes
            .iter()
            .filter_map(|rune| rune["id"].as_i64())
            .collect();
        if perks.len() != 9 {
            return None;
        }
        let secondary = page["secondaryPerkStyleId"].as_i64()?;
        let small: Vec<&str> = runes[1..6]
            .iter()
            .filter_map(|rune| rune["name"].as_str())
            .collect();
        let keystone = page["keystone"]["name"].as_str()?;
        Some(RunePage {
            title: format!("{keystone} + {}", style_name(secondary)),
            keystone: keystone.to_owned(),
            detail: small.join(", "),
            primary: page["primaryPerkStyleId"].as_i64()?,
            secondary,
            perks,
            spells: numbers(&page["summonerSpellIds"]),
        })
    };
    let pages = recommended.as_array().map_or(&[][..], Vec::as_slice);
    pages.iter().filter_map(read).collect()
}

impl RunePage {
    /// Numbers of the runes and trees, for the window.
    pub fn describe(&self) -> Value {
        json!({
            "title": self.title,
            "primary": self.primary,
            "secondary": self.secondary,
            "runes": self.perks,
            "keystone": self.keystone,
            "spells": self.spells,
        })
    }

    /// The opposite of `describe`, for a page that the window sends back.
    pub fn from_window(page: &Value) -> Option<Self> {
        let text = |key: &str| page[key].as_str().unwrap_or("").to_owned();
        let perks = numbers(&page["runes"]);
        let read = Self {
            title: text("title"),
            keystone: text("keystone"),
            detail: String::new(),
            primary: page["primary"].as_i64()?,
            secondary: page["secondary"].as_i64()?,
            perks,
            spells: numbers(&page["spells"]),
        };
        (read.perks.len() == 9 && !read.keystone.is_empty()).then_some(read)
    }

    pub fn to_json(&self, name: &str) -> String {
        json!({
            "name": name,
            "primaryStyleId": self.primary,
            "subStyleId": self.secondary,
            "selectedPerkIds": self.perks,
            "current": true,
        })
        .to_string()
    }
}

/// `wanted` in the order that keeps a spell on the key where the player already has it.
pub fn spell_order(current: [i64; 2], wanted: &[i64]) -> Option<[i64; 2]> {
    let &[first, second] = wanted else {
        return None;
    };
    if current[0] == second || current[1] == first {
        Some([second, first])
    } else {
        Some([first, second])
    }
}

/// Everything about champion select that the window shows. Names are left out, because League hides
/// them from the players too.
pub fn draft(session: &Value) -> Value {
    let list = |value: &Value| value.as_array().cloned().unwrap_or_default();
    let number = |value: &Value| value.as_i64().unwrap_or(0);
    let own_cell = number(&session["localPlayerCellId"]);
    // Rounds of actions, each a list.
    let actions: Vec<Value> = list(&session["actions"]).iter().flat_map(list).collect();
    let team = |players: &Value| -> Vec<Value> {
        list(players)
            .iter()
            .map(|player| {
                let cell = &player["cellId"];
                let has = |kind: &str, key: &str| {
                    actions.iter().any(|action| {
                        action["actorCellId"] == *cell
                            && action["type"] == kind
                            && action[key] == true
                    })
                };
                json!({
                    "me": number(cell) == own_cell,
                    "champion": number(&player["championId"]),
                    "planned": number(&player["championPickIntent"]),
                    "role": player["assignedPosition"].as_str().unwrap_or("").to_uppercase(),
                    "spells": [number(&player["spell1Id"]), number(&player["spell2Id"])],
                    "locked": has("pick", "completed"),
                    "picking": has("pick", "isInProgress"),
                    "banning": has("ban", "isInProgress"),
                    "can_ban": actions.iter().any(|action| {
                        action["actorCellId"] == *cell
                            && action["type"] == "ban"
                            && action["completed"] != true
                    }),
                })
            })
            .collect()
    };
    let bans = |key: &str, ours: bool| -> Vec<i64> {
        let told: Vec<i64> = numbers(&session["bans"][key]);
        let told: Vec<i64> = told.into_iter().filter(|&id| id > 0).collect();
        if !told.is_empty() {
            return told;
        }
        // The summary can come later than the bans themselves.
        actions
            .iter()
            .filter(|action| action["type"] == "ban" && action["completed"] == true)
            .filter(|action| action["isAllyAction"].as_bool().unwrap_or(true) == ours)
            .map(|action| number(&action["championId"]))
            .filter(|&id| id > 0)
            .collect()
    };
    let timer = &session["timer"];
    json!({
        "mine": team(&session["myTeam"]),
        "theirs": team(&session["theirTeam"]),
        "bans": {"mine": bans("myTeamBans", true), "theirs": bans("theirTeamBans", false)},
        "phase": timer["phase"].as_str().unwrap_or(""),
        "left": if timer["isInfinite"] == true { -1 } else { number(&timer["adjustedTimeLeftInPhase"]) },
        "total": number(&timer["totalTimeInPhase"]),
        "bench": list(&session["benchChampions"])
            .iter()
            .map(|one| number(&one["championId"]))
            .collect::<Vec<_>>(),
        "has_bench": session["benchEnabled"] == true,
        "rerolls": number(&session["rerollsRemaining"]),
        "queue": number(&session["queueId"]),
    })
}

/// The group that is about to play. `names` holds what is known about each account number.
pub fn lobby(lobby: &Value, names: &impl Fn(&str) -> Option<String>) -> Value {
    let members = lobby["members"].as_array().map_or(&[][..], Vec::as_slice);
    let own = &lobby["localMember"]["puuid"];
    json!({
        "queue": lobby["gameConfig"]["queueId"],
        "members": members.iter().map(|member| {
            let puuid = member["puuid"].as_str().unwrap_or("");
            let role = |key: &str| match member[key].as_str() {
                None | Some("UNSELECTED") => String::new(),
                Some(role) => role.to_owned(),
            };
            json!({
                "me": member["puuid"] == *own,
                "name": names(puuid).unwrap_or_default(),
                "icon": member["summonerIconId"],
                "level": member["summonerLevel"],
                "leader": member["isLeader"] == true,
                "bot": member["isBot"] == true,
                "roles": [role("firstPositionPreference"), role("secondPositionPreference")],
            })
        }).collect::<Vec<_>>(),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveTo {
    Replace(i64),
    NewPage,
    NoRoom,
}

/// `made` is the number and name of the page that Pinkpoint saved before. Only that page may be
/// overwritten. Once the user renames it, it is theirs. Only if nothing was saved yet, a page from
/// the first version is taken over.
pub fn save_target(pages: &Value, inventory: &Value, made: Option<(i64, &str)>) -> SaveTo {
    let ours = pages.as_array().and_then(|pages| {
        pages.iter().find(|page| {
            let ours = match made {
                Some((id, name)) => page["id"] == id && page["name"] == name,
                None => page["name"] == OLD_PAGE_NAME,
            };
            ours && page["isEditable"] == true && page["isTemporary"] != true
        })
    });
    if let Some(id) = ours.and_then(|page| page["id"].as_i64()) {
        SaveTo::Replace(id)
    } else if inventory["canAddCustomPage"] == true {
        SaveTo::NewPage
    } else {
        SaveTo::NoRoom
    }
}

/// Lolalytics' page for a champion, against `enemy` if that is known. Takes Riot's internal names.
pub fn lolalytics_url(champion: &str, enemy: Option<&str>) -> String {
    let slug = |name: &str| match name.to_lowercase().as_str() {
        "monkeyking" => "wukong".to_owned(),
        name => name.chars().filter(char::is_ascii_alphanumeric).collect(),
    };
    let versus = enemy.map_or(String::new(), |enemy| format!("vs/{}/", slug(enemy)));
    format!(
        "https://lolalytics.com/lol/{}/{versus}build/",
        slug(champion)
    )
}

/// What is known about the running game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// CS, KDA and gold, with more about each, for the panel in the game.
    pub lines: Vec<(String, String)>,
    /// Dragon and Baron, also for the panel. Empty outside Summoner's Rift.
    pub timers: Vec<String>,
    pub url: Option<String>,
    /// League's own names of the user's champion and of the lane opponent.
    pub champion: String,
    pub enemy: Option<String>,
    pub level: i64,
    /// What the user carries.
    pub items: Vec<i64>,
    /// The same and more, for the window.
    pub detail: Value,
}

/// Reads four answers of the Live Client Data API. `None` while loading or spectating. `usual` tells
/// what the user does on average with a champion.
pub fn game(
    active: &Value,
    players: &Value,
    stats: &Value,
    events: &Value,
    usual: impl FnOnce(&str) -> Option<Usual>,
) -> Option<Game> {
    let id = active["riotId"].as_str().filter(|id| !id.is_empty())?;
    let players = players.as_array()?;
    let me = players.iter().find(|player| player["riotId"] == id)?;
    let time = stats["gameTime"].as_f64()?;
    let score = |name: &str| me["scores"][name].as_i64().unwrap_or(0);

    let cs = score("creepScore");
    let per_minute = cs as f64 / (time / 60.0).max(1.0);
    let champion = internal_name(me).unwrap_or("").to_owned();
    let mode = stats["gameMode"].as_str().unwrap_or("");
    // Other modes have different timers, and nothing to compare with.
    let rift = matches!(mode, "CLASSIC" | "PRACTICETOOL" | "SWIFTPLAY")
        && stats["mapNumber"].as_i64() == Some(SUMMONERS_RIFT);
    let usual = if rift { usual(&champion) } else { None };
    let beside = |now: String, usual: Option<f64>| match usual {
        Some(usual) => format!("{now} · avg {usual:.1}"),
        None => now,
    };
    let [kills, deaths, assists] = ["kills", "deaths", "assists"].map(score);
    let kda = (kills + assists) as f64 / deaths.max(1) as f64;
    let gold = active["currentGold"].as_f64().unwrap_or(0.0);
    let lines = vec![
        (
            format!("CS {cs}"),
            beside(
                format!("{per_minute:.1}/min"),
                usual.as_ref().map(|one| one.cs),
            ),
        ),
        (
            format!("KDA {kills}/{deaths}/{assists}"),
            beside(format!("{kda:.1}"), usual.as_ref().map(|one| one.kda)),
        ),
        (format!("Gold {gold:.0}"), String::new()),
    ];
    let objectives = if rift {
        let events = events["Events"].as_array().map_or(&[][..], Vec::as_slice);
        if mode == "SWIFTPLAY" {
            swiftplay_times(events)
        } else {
            objective_times(events, players).to_vec()
        }
    } else {
        Vec::new()
    };
    let timers = objectives
        .iter()
        .map(|(name, spawn)| {
            let left = (spawn - time).ceil() as i64;
            if left > 0 {
                format!("{name} {}:{:02}", left / 60, left % 60)
            } else {
                format!("{name} is up")
            }
        })
        .collect();

    let position = me["position"]
        .as_str()
        .filter(|p| !matches!(*p, "" | "NONE"));
    let enemy = position.and_then(|position| {
        players
            .iter()
            .find(|player| player["position"] == position && player["team"] != me["team"])
    });
    let url = internal_name(me).map(|name| lolalytics_url(name, enemy.and_then(internal_name)));
    let shown = |player: &Value| {
        let score = |name: &str| player["scores"][name].as_f64().unwrap_or(0.0) as i64;
        json!({
            "me": std::ptr::eq(player, me),
            "ours": player["team"] == me["team"],
            "alias": internal_name(player),
            "champion": player["championName"],
            "role": player["position"].as_str().filter(|role| *role != "NONE").unwrap_or(""),
            "level": player["level"],
            "kills": score("kills"),
            "deaths": score("deaths"),
            "assists": score("assists"),
            "cs": score("creepScore"),
            "vision": score("wardScore"),
            "items": carried(player),
        })
    };
    let ability = |key: &str| {
        active["abilities"][key]["abilityLevel"]
            .as_i64()
            .unwrap_or(0)
    };
    let detail = json!({
        "time": time as i64,
        "mode": stats["gameMode"],
        "gold": gold as i64,
        "level": active["level"],
        "skills": {"Q": ability("Q"), "W": ability("W"), "E": ability("E"), "R": ability("R")},
        "players": players.iter().map(shown).collect::<Vec<_>>(),
        "objectives": objectives
            .iter()
            .map(|(name, spawn)| json!({"name": name, "at": *spawn as i64}))
            .collect::<Vec<_>>(),
    });
    Some(Game {
        lines,
        timers,
        url,
        champion,
        enemy: enemy.and_then(internal_name).map(str::to_owned),
        level: active["level"].as_i64().unwrap_or(0),
        items: carried(me),
        detail,
    })
}

/// Items of a player, in the order of the slots.
fn carried(player: &Value) -> Vec<i64> {
    let mut items: Vec<(i64, i64)> = player["items"]
        .as_array()
        .map_or(&[][..], Vec::as_slice)
        .iter()
        .filter_map(|item| Some((item["slot"].as_i64()?, item["itemID"].as_i64()?)))
        .collect();
    items.sort_unstable();
    items.into_iter().map(|(_, id)| id).collect()
}

/// Writes down items and skills while a game runs, because League's history does not tell their
/// order.
#[derive(Default)]
pub struct Watched {
    items: Vec<(i64, i64)>,
    skills: String,
    levels: [i64; 4],
    /// The game was already going, so the start is missing.
    late: bool,
    started: bool,
}

impl Watched {
    pub fn follow(&mut self, game: &Value) {
        let time = game["time"].as_i64().unwrap_or(0);
        let levels = ["Q", "W", "E", "R"].map(|key| game["skills"][key].as_i64().unwrap_or(0));
        if !self.started {
            self.started = true;
            self.late = time > 90 || levels.iter().sum::<i64>() > 1;
        }
        for (index, key) in ['Q', 'W', 'E', 'R'].into_iter().enumerate() {
            for _ in self.levels[index]..levels[index] {
                self.skills.push(key);
            }
        }
        self.levels = levels;
        let players = game["players"].as_array().map_or(&[][..], Vec::as_slice);
        let mine = players.iter().find(|player| player["me"] == true);
        for id in mine.map_or(Vec::new(), |me| numbers(&me["items"])) {
            if !self.items.iter().any(|(_, seen)| *seen == id) {
                self.items.push((time, id));
            }
        }
    }

    /// `None` if the start was missed, since half an order would mislead.
    pub fn build(&self) -> Option<Value> {
        (self.started && !self.late && !self.items.is_empty())
            .then(|| json!({"items": self.items, "skills": self.skills}))
    }
}

/// `game_character_displayname_MonkeyKing` becomes `MonkeyKing`.
fn internal_name(player: &Value) -> Option<&str> {
    player["rawChampionName"]
        .as_str()?
        .rsplit('_')
        .next()
        .filter(|name| !name.is_empty())
}

/// The times that Riot publishes for Swiftplay. The drakes, and Baron after its first kill, are left
/// out because Riot does not tell when they return.
fn swiftplay_times(events: &[Value]) -> Vec<(&'static str, f64)> {
    let last = |wanted: &dyn Fn(&Value) -> bool| {
        let times = events.iter().filter(|event| wanted(event));
        times
            .filter_map(|event| event["EventTime"].as_f64())
            .next_back()
    };
    let elder = last(&|event| event["EventName"] == "DragonKill" && event["DragonType"] == "Elder");
    let mut times = vec![("Elder", elder.map_or(15.0 * 60.0, |at| at + 6.0 * 60.0))];
    if last(&|event| event["EventName"] == "BaronKill").is_none() {
        times.push(("Baron", 12.0 * 60.0));
    }
    times
}

/// When dragon and Baron appear, in seconds. Counts from the kills that the game announces to
/// everyone.
fn objective_times(events: &[Value], players: &[Value]) -> [(&'static str, f64); 2] {
    let team_of = |name: &Value| {
        let name = name.as_str().filter(|name| !name.is_empty())?;
        let player = players.iter().find(|player| {
            [
                &player["riotIdGameName"],
                &player["summonerName"],
                &player["riotId"],
            ]
            .iter()
            .any(|known| **known == *name)
        })?;
        player["team"].as_str()
    };
    let (mut dragon, mut dragon_at, mut baron_at) = ("Dragon", 5.0 * 60.0, 20.0 * 60.0);
    let mut drakes = [0; 2];
    for event in events {
        let Some(at) = event["EventTime"].as_f64() else {
            continue;
        };
        match event["EventName"].as_str() {
            Some("BaronKill") => baron_at = at + 6.0 * 60.0,
            Some("DragonKill") => {
                match team_of(&event["KillerName"]) {
                    Some("ORDER") => drakes[0] += 1,
                    Some("CHAOS") => drakes[1] += 1,
                    _ => {}
                }
                // The fourth drake of one team brings the Elder Dragon.
                if event["DragonType"] == "Elder" || drakes.contains(&4) {
                    dragon = "Elder";
                }
                dragon_at = at + if dragon == "Elder" { 360.0 } else { 300.0 };
            }
            _ => {}
        }
    }
    [(dragon, dragon_at), ("Baron", baron_at)]
}

/// Some items get another number once they are complete. They still count as the item in the set.
pub fn owns(items: &[i64], wanted: i64) -> bool {
    items.iter().any(|&item| {
        let first = match item {
            3040 => 3003,
            3042 => 3004,
            3121 => 3119,
            3866 | 3867 | 3869 | 3870 | 3871 | 3876 | 3877 => 3865,
            _ => item,
        };
        item == wanted || first == wanted
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_client() {
        let settings = "locale: x\nproduct_install_full_path: \"D:/Riot Games/League\"\nz: 1\n";
        assert_eq!(install_path(settings), Some("D:/Riot Games/League"));
        assert_eq!(install_path("product_install_full_path: \"\""), None);
        assert_eq!(
            parse_lockfile("LeagueClient:123:53211:s3cret:https\n"),
            Some((53211, "s3cret"))
        );
        assert_eq!(parse_lockfile(""), None);
        assert_eq!(parse_lockfile("LeagueClient:123:notaport:x:https"), None);
    }

    #[test]
    fn base64_matches_known_values() {
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("riot:ab", "cmlvdDphYg=="),
        ] {
            assert_eq!(base64(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn reads_the_pick_and_falls_back_to_the_planned_one() {
        let session = |champion: i64, position: &str| {
            json!({"localPlayerCellId": 6, "myTeam": [
                {"cellId": 5, "championId": 1, "assignedPosition": "jungle"},
                {"cellId": 6, "championId": champion, "championPickIntent": 54,
                 "assignedPosition": position},
            ]})
        };
        let expect = |champion, position: &str| {
            Some(Pick {
                champion,
                position: position.to_owned(),
            })
        };
        assert_eq!(pick(&session(99, "utility")), expect(99, "UTILITY"));
        assert_eq!(pick(&session(0, "")), expect(54, "NONE"));
        assert_eq!(pick(&json!({"errorCode": "RPC_ERROR"})), None);
    }

    fn recommended(rune_count: i64) -> Value {
        let runes: Vec<Value> = (0..rune_count)
            .map(|i| json!({"id": 8000 + i, "name": format!("Rune {i}")}))
            .collect();
        json!([{"keystone": {"name": "Arcane Comet"}, "perks": runes,
                "primaryPerkStyleId": 8200, "secondaryPerkStyleId": 8300}])
    }

    #[test]
    fn reads_recommended_pages() {
        let pages = rune_pages(&recommended(9));
        assert_eq!(pages[0].title, "Arcane Comet + Inspiration");
        assert_eq!(pages[0].detail, "Rune 1, Rune 2, Rune 3, Rune 4, Rune 5");
        let saved: Value = serde_json::from_str(&pages[0].to_json("Lux - Arcane Comet")).unwrap();
        assert_eq!(saved["name"], "Lux - Arcane Comet");
        assert_eq!(saved["selectedPerkIds"].as_array().unwrap().len(), 9);
        assert!(rune_pages(&recommended(8)).is_empty());
        assert!(rune_pages(&json!({"errorCode": "x"})).is_empty());
    }

    #[test]
    fn only_overwrites_its_own_page() {
        let page = |name: &str, editable: bool| json!([{"id": 7, "name": name, "isEditable": editable, "isTemporary": false}]);
        let room = json!({"canAddCustomPage": true});
        let full = json!({"canAddCustomPage": false});
        let made = Some((7, "Lux - Comet"));
        let ours = page("Lux - Comet", true);
        assert_eq!(save_target(&ours, &full, made), SaveTo::Replace(7));
        // The same name on another page, or a page that the user renamed, is not ours.
        assert_eq!(
            save_target(&ours, &room, Some((8, "Lux - Comet"))),
            SaveTo::NewPage
        );
        assert_eq!(save_target(&ours, &room, None), SaveTo::NewPage);
        assert_eq!(
            save_target(&page("Mine", true), &full, made),
            SaveTo::NoRoom
        );
        // The page of the first version is taken over.
        assert_eq!(
            save_target(&page("Pinkpoint", true), &full, None),
            SaveTo::Replace(7)
        );
        // Only the first time. After that, a page with that name belongs to the user.
        assert_eq!(
            save_target(&page("Pinkpoint", true), &full, made),
            SaveTo::NoRoom
        );
        assert_eq!(
            save_target(&page("Pinkpoint", false), &full, None),
            SaveTo::NoRoom
        );
        assert_eq!(
            save_target(&Value::Null, &Value::Null, made),
            SaveTo::NoRoom
        );
    }

    #[test]
    fn makes_lolalytics_links() {
        assert_eq!(
            lolalytics_url("Malphite", Some("Teemo")),
            "https://lolalytics.com/lol/malphite/vs/teemo/build/"
        );
        assert_eq!(
            lolalytics_url("MonkeyKing", None),
            "https://lolalytics.com/lol/wukong/build/"
        );
    }

    fn sample(time: f64, mode: &str, events: Value) -> Option<Game> {
        let player = |name: &str, team: &str, champion: &str| {
            json!({"riotId": format!("{name}#EUW"), "riotIdGameName": name, "team": team,
                   "position": "TOP", "level": 9,
                   "items": [{"slot": 1, "itemID": 3047}, {"slot": 0, "itemID": 1054}],
                   "rawChampionName": format!("game_character_displayname_{champion}"),
                   "scores": {"kills": 3, "deaths": 1, "assists": 5, "creepScore": 80}})
        };
        game(
            &json!({"riotId": "Me#EUW", "currentGold": 1250.4, "level": 9,
                    "abilities": {"Q": {"abilityLevel": 3}, "Passive": {}}}),
            &json!([
                player("Foe", "CHAOS", "Teemo"),
                player("Me", "ORDER", "Malphite")
            ]),
            &json!({"gameTime": time, "gameMode": mode, "mapNumber": 11}),
            &json!({"Events": events}),
            |_| Some(Usual { cs: 6.84, kda: 3.0 }),
        )
    }

    #[test]
    fn shows_numbers_and_first_spawns() {
        let game = sample(240.0, "CLASSIC", json!([])).unwrap();
        let lines = [
            ("CS 80", "20.0/min · avg 6.8"),
            ("KDA 3/1/5", "8.0 · avg 3.0"),
            ("Gold 1250", ""),
        ];
        assert_eq!(game.lines, lines.map(|(a, b)| (a.to_owned(), b.to_owned())));
        assert_eq!((game.level, game.items), (9, vec![1054, 3047]));
        assert_eq!(game.enemy.as_deref(), Some("Teemo"));
        assert_eq!(game.timers, ["Dragon 1:00", "Baron 16:00"]);
        let me = &game.detail["players"][1];
        assert_eq!(
            (&me["me"], &me["alias"]),
            (&json!(true), &json!("Malphite"))
        );
        assert_eq!(me["items"], json!([1054, 3047]));
        assert_eq!(game.detail["skills"]["Q"], 3);
        assert!(!game.detail.to_string().contains("EUW"), "shows a name");
        assert_eq!(
            game.url.as_deref(),
            Some("https://lolalytics.com/lol/malphite/vs/teemo/build/")
        );
        let other = sample(240.0, "ARAM", json!([])).unwrap();
        assert!(other.timers.is_empty());
        assert_eq!(other.lines[0].1, "20.0/min");
    }

    #[test]
    fn knows_only_the_published_times_of_swiftplay() {
        let timers = |time, events| sample(time, "SWIFTPLAY", events).unwrap().timers;
        assert_eq!(timers(240.0, json!([])), ["Elder 11:00", "Baron 8:00"]);
        let events = json!([
            {"EventName": "DragonKill", "EventTime": 400, "DragonType": "Fire"},
            {"EventName": "BaronKill", "EventTime": 800},
            {"EventName": "DragonKill", "EventTime": 1000, "DragonType": "Elder"},
        ]);
        assert_eq!(timers(1000.0, events), ["Elder 6:00"]);
    }

    #[test]
    fn follows_dragons_and_baron() {
        let drake = |at: i64, killer: &str, kind: &str| json!({"EventName": "DragonKill", "EventTime": at, "KillerName": killer, "DragonType": kind});
        let timers = |time, events| sample(time, "CLASSIC", events).unwrap().timers;
        assert_eq!(
            timers(400.0, json!([drake(310, "Me", "Fire")])),
            ["Dragon 3:30", "Baron 13:20"]
        );
        let mut events = vec![
            drake(310, "Me", "Fire"),
            drake(620, "Foe", "Air"),
            drake(930, "Me", "Earth"),
            drake(1240, "Me", "Earth"),
        ];
        assert_eq!(timers(1240.0, json!(events))[0], "Dragon 5:00");
        events.push(drake(1550, "Me", "Earth"));
        events.push(json!({"EventName": "BaronKill", "EventTime": 1560}));
        assert_eq!(timers(1560.0, json!(events)), ["Elder 5:50", "Baron 6:00"]);
        assert_eq!(
            timers(2000.0, json!(events)),
            ["Elder is up", "Baron is up"]
        );
    }

    #[test]
    fn watches_a_whole_game() {
        let at = |time: i64, q: i64, w: i64, items: Value| {
            json!({"time": time, "skills": {"Q": q, "W": w},
                   "players": [{"me": false, "items": [9]}, {"me": true, "items": items}]})
        };
        let mut watched = Watched::default();
        watched.follow(&at(10, 0, 0, json!([1054])));
        watched.follow(&at(95, 1, 0, json!([1054])));
        watched.follow(&at(300, 1, 2, json!([1054, 3047])));
        assert_eq!(
            watched.build(),
            Some(json!({"items": [[10, 1054], [300, 3047]], "skills": "QWW"}))
        );
        let mut late = Watched::default();
        late.follow(&at(700, 3, 2, json!([1054])));
        assert_eq!(late.build(), None);
        assert_eq!(Watched::default().build(), None);
    }

    #[test]
    fn describes_the_draft_without_names() {
        let session = json!({
            "localPlayerCellId": 1, "queueId": 420,
            "myTeam": [
                {"cellId": 0, "championId": 0, "championPickIntent": 17, "assignedPosition": "jungle",
                 "gameName": "Hidden", "spell1Id": 0, "spell2Id": 0},
                {"cellId": 1, "championId": 54, "assignedPosition": "top", "spell1Id": 4, "spell2Id": 12}],
            "theirTeam": [{"cellId": 5, "championId": 99, "assignedPosition": ""}],
            "actions": [
                [{"actorCellId": 0, "type": "ban", "completed": true, "championId": 23, "isAllyAction": true},
                 {"actorCellId": 5, "type": "ban", "completed": true, "championId": 24, "isAllyAction": false}],
                [{"actorCellId": 1, "type": "pick", "completed": true, "championId": 54}],
                [{"actorCellId": 0, "type": "pick", "isInProgress": true, "championId": 0},
                 {"actorCellId": 1, "type": "ban", "completed": false, "championId": 0}]],
            "bans": {"myTeamBans": [], "theirTeamBans": []},
            "timer": {"phase": "BAN_PICK", "adjustedTimeLeftInPhase": 24000, "totalTimeInPhase": 30000}});
        let board = draft(&session);
        assert_eq!(board["mine"][0]["picking"], true);
        assert_eq!(board["mine"][0]["planned"], 17);
        assert_eq!(board["mine"][1]["me"], true);
        assert_eq!(board["mine"][1]["locked"], true);
        assert_eq!(board["mine"][0]["can_ban"], false);
        assert_eq!(board["mine"][1]["can_ban"], true);
        assert_eq!(board["bans"], json!({"mine": [23], "theirs": [24]}));
        assert_eq!(board["left"], 24000);
        assert!(!board.to_string().contains("Hidden"));
        assert_eq!(draft(&json!({}))["mine"], json!([]));
    }

    #[test]
    fn spells_stay_on_their_keys() {
        assert_eq!(spell_order([4, 14], &[4, 12]), Some([4, 12]));
        assert_eq!(spell_order([14, 4], &[4, 12]), Some([12, 4]));
        assert_eq!(spell_order([12, 14], &[4, 12]), Some([12, 4]));
        assert_eq!(spell_order([1, 3], &[4, 12]), Some([4, 12]));
        assert_eq!(spell_order([4, 12], &[]), None);
    }

    #[test]
    fn pages_come_back_from_the_window() {
        let page = &rune_pages(&recommended(9))[0];
        let back = RunePage::from_window(&page.describe()).unwrap();
        assert_eq!(back.to_json("x"), page.to_json("x"));
        let mut broken = page.describe();
        broken["runes"] = json!([1, 2]);
        assert_eq!(RunePage::from_window(&broken), None);
    }

    #[test]
    fn stays_quiet_without_a_player() {
        let error = json!({"errorCode": "RESOURCE_NOT_FOUND"});
        assert_eq!(game(&error, &error, &error, &error, |_| None), None);
        assert_eq!(
            game(&json!({"riotId": ""}), &json!([]), &error, &error, |_| None),
            None
        );
    }

    #[test]
    fn complete_items_count_as_the_chosen_one() {
        assert!(owns(&[3042], 3004) && owns(&[3042], 3042) && owns(&[3867], 3865));
        assert!(!owns(&[3004], 3042) && !owns(&[], 3004));
    }
}
