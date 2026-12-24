//! Understands what League's own local services report. Nothing here talks to them.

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
        })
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

/// The player's numbers and the objective timers, one line each, plus the Lolalytics link.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub lines: Vec<String>,
    pub url: Option<String>,
}

/// Reads four answers of the Live Client Data API. `None` while loading or spectating.
pub fn game(active: &Value, players: &Value, stats: &Value, events: &Value) -> Option<Game> {
    let id = active["riotId"].as_str().filter(|id| !id.is_empty())?;
    let players = players.as_array()?;
    let me = players.iter().find(|player| player["riotId"] == id)?;
    let time = stats["gameTime"].as_f64()?;
    let score = |name: &str| me["scores"][name].as_i64().unwrap_or(0);

    let cs = score("creepScore");
    let per_minute = cs as f64 / (time / 60.0).max(1.0);
    let mut lines = vec![
        format!("CS {cs}  ({per_minute:.1}/min)"),
        format!(
            "KDA {}/{}/{}",
            score("kills"),
            score("deaths"),
            score("assists")
        ),
        format!("Gold {:.0}", active["currentGold"].as_f64().unwrap_or(0.0)),
    ];
    // Other modes have different timers.
    let standard = matches!(stats["gameMode"].as_str(), Some("CLASSIC" | "PRACTICETOOL"));
    if standard && stats["mapNumber"].as_i64() == Some(SUMMONERS_RIFT) {
        let events = events["Events"].as_array().map_or(&[][..], Vec::as_slice);
        lines.extend(objective_lines(time, events, players));
    }

    let position = me["position"]
        .as_str()
        .filter(|p| !matches!(*p, "" | "NONE"));
    let enemy = position.and_then(|position| {
        players
            .iter()
            .find(|player| player["position"] == position && player["team"] != me["team"])
    });
    let url = internal_name(me).map(|name| lolalytics_url(name, enemy.and_then(internal_name)));
    Some(Game { lines, url })
}

/// `game_character_displayname_MonkeyKing` becomes `MonkeyKing`.
fn internal_name(player: &Value) -> Option<&str> {
    player["rawChampionName"]
        .as_str()?
        .rsplit('_')
        .next()
        .filter(|name| !name.is_empty())
}

/// Counts from the kills that the game announces to everyone.
fn objective_lines(time: f64, events: &[Value], players: &[Value]) -> [String; 2] {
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
    let line = |name: &str, spawn: f64| {
        let left = (spawn - time).ceil() as i64;
        if left > 0 {
            format!("{name} {}:{:02}", left / 60, left % 60)
        } else {
            format!("{name} is up")
        }
    };
    [line(dragon, dragon_at), line("Baron", baron_at)]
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
                   "position": "TOP",
                   "rawChampionName": format!("game_character_displayname_{champion}"),
                   "scores": {"kills": 3, "deaths": 1, "assists": 5, "creepScore": 80}})
        };
        game(
            &json!({"riotId": "Me#EUW", "currentGold": 1250.4}),
            &json!([
                player("Foe", "CHAOS", "Teemo"),
                player("Me", "ORDER", "Malphite")
            ]),
            &json!({"gameTime": time, "gameMode": mode, "mapNumber": 11}),
            &json!({"Events": events}),
        )
    }

    #[test]
    fn shows_numbers_and_first_spawns() {
        let game = sample(240.0, "CLASSIC", json!([])).unwrap();
        assert_eq!(
            game.lines,
            [
                "CS 80  (20.0/min)",
                "KDA 3/1/5",
                "Gold 1250",
                "Dragon 1:00",
                "Baron 16:00"
            ]
        );
        assert_eq!(
            game.url.as_deref(),
            Some("https://lolalytics.com/lol/malphite/vs/teemo/build/")
        );
        assert_eq!(
            sample(240.0, "SWIFTPLAY", json!([])).unwrap().lines.len(),
            3
        );
    }

    #[test]
    fn follows_dragons_and_baron() {
        let drake = |at: i64, killer: &str, kind: &str| json!({"EventName": "DragonKill", "EventTime": at, "KillerName": killer, "DragonType": kind});
        let timers = |time, events| sample(time, "CLASSIC", events).unwrap().lines[3..].to_vec();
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
    fn stays_quiet_without_a_player() {
        let error = json!({"errorCode": "RESOURCE_NOT_FOUND"});
        assert_eq!(game(&error, &error, &error, &error), None);
        assert_eq!(
            game(&json!({"riotId": ""}), &json!([]), &error, &error),
            None
        );
    }
}
