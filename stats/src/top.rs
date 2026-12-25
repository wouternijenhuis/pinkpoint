//! Recent builds of players at the top of the ladder. Who played them is not kept.

use crate::count::{Choices, events, list, opponent, patch_of};
use crate::items::Items;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

pub const TIERS: [&str; 2] = ["CHALLENGER", "GRANDMASTER"];
/// Matches per champion and role, the newest ones.
const KEPT: usize = 12;
const HOUR_MS: i64 = 60 * 60 * 1000;
const OLDEST_MS: i64 = 45 * 24 * 60 * 60 * 1000;
/// With so many times the points of their second champion, somebody mostly plays the first one.
const FAR_AHEAD: i64 = 2;

pub struct Player {
    puuid: String,
    tier: &'static str,
    points: i64,
    /// The champion they play far more than any other, if they were asked about it.
    main: Option<i64>,
}

#[derive(Default)]
pub struct Top {
    platform: String,
    /// By champion and role, the newest first.
    builds: BTreeMap<String, BTreeMap<String, Vec<Value>>>,
    ladder: Vec<Player>,
    /// Places in the ladder by account. Only in memory.
    places: HashMap<String, usize>,
    next: usize,
    /// Matches that were read for their builds only. Only in memory.
    seen: HashSet<String>,
}

/// The players in a list from Riot, highest first.
pub fn players(tier: &'static str, answer: &Value) -> Vec<Player> {
    let mut players: Vec<Player> = list(&answer["entries"])
        .iter()
        .filter_map(|entry| {
            Some(Player {
                puuid: entry["puuid"].as_str()?.to_owned(),
                tier,
                points: entry["leaguePoints"].as_i64().unwrap_or(0),
                main: None,
            })
        })
        .collect();
    players.sort_by_key(|player| std::cmp::Reverse(player.points));
    players
}

impl Top {
    /// Goes on with an earlier file. Builds from another server are left behind.
    pub fn load(file: &Path, platform: &str) -> Self {
        let mut top = Self {
            platform: platform.to_owned(),
            ..Self::default()
        };
        let earlier: Option<Value> = fs::read(file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok());
        if let Some(mut earlier) = earlier
            && earlier["format"] == 1
            && earlier["platform"] == platform
        {
            top.builds = serde_json::from_value(earlier["builds"].take()).unwrap_or_default();
            top.next = earlier["next"].as_u64().unwrap_or(0) as usize;
        }
        top
    }

    pub fn set_ladder(&mut self, mut players: Vec<Player>) {
        for player in &mut players {
            let before = self.places.get(&player.puuid);
            player.main = before.and_then(|&place| self.ladder[place].main);
        }
        self.places = players
            .iter()
            .enumerate()
            .map(|(place, player)| (player.puuid.clone(), place))
            .collect();
        self.ladder = players;
    }

    pub fn seen(&self, id: &str) -> bool {
        self.seen.contains(id)
    }

    pub fn set_seen(&mut self, id: &str) {
        self.seen.insert(id.to_owned());
    }

    /// Whose turn it is.
    pub fn next(&mut self) -> Option<String> {
        if self.ladder.is_empty() {
            return None;
        }
        let place = self.next % self.ladder.len();
        self.next = place + 1;
        Some(self.ladder[place].puuid.clone())
    }

    /// Takes the two champions with the most points of a player.
    pub fn set_mastery(&mut self, puuid: &str, mastery: &Value) {
        let Some(&place) = self.places.get(puuid) else {
            return;
        };
        let points = |at: usize| mastery[at]["championPoints"].as_i64().unwrap_or(0);
        let ahead = points(0) > 0 && points(0) >= FAR_AHEAD * points(1);
        self.ladder[place].main = mastery[0]["championId"].as_i64().filter(|_| ahead);
    }

    /// Keeps the builds of everybody in this match who is at the top of the ladder.
    pub fn add(&mut self, game: &Value, timeline: &Value, items: &Items) {
        let info = &game["info"];
        let players = list(&info["participants"]);
        let events = events(timeline);
        if events.is_empty() {
            return;
        }
        // The exact time and length could tell which match it was.
        let created = info["gameCreation"].as_i64().unwrap_or(0);
        let minutes = info["gameDuration"].as_i64().unwrap_or(0) / 60;
        for player in players {
            let place = player["puuid"].as_str().and_then(|id| self.places.get(id));
            let role = player["teamPosition"].as_str().unwrap_or_default();
            let (Some(&place), Some(champion), Some((major, minor)), false) = (
                place,
                player["championId"].as_i64(),
                info["gameVersion"].as_str().and_then(patch_of),
                role.is_empty(),
            ) else {
                continue;
            };
            let who = &self.ladder[place];
            let choices = Choices::of(player, &events, items);
            let Some(runes) = choices.runes else {
                continue;
            };
            let (first, order) = choices.skills.unwrap_or_default();
            let number = |name: &str| player[name].as_i64().unwrap_or(0);
            let build = json!({
                "at": created - created % HOUR_MS,
                "patch": format!("{major}.{minor}"),
                "length": minutes * 60,
                "tier": who.tier,
                "points": who.points,
                "main": who.main == Some(champion),
                "win": player["win"] == true,
                "kills": number("kills"),
                "deaths": number("deaths"),
                "assists": number("assists"),
                "versus": opponent(players, player).unwrap_or(0),
                "primary": runes[0],
                "secondary": runes[1],
                "runes": runes[2..],
                "spells": choices.spells.unwrap_or_default(),
                "start": choices.start,
                "boots": choices.boots.unwrap_or(0),
                "items": choices.finished,
                "first": first,
                "order": order,
            });
            let list = self
                .builds
                .entry(champion.to_string())
                .or_default()
                .entry(role.to_owned())
                .or_default();
            // A match can come by twice, after a restart or through another player.
            let same = [
                "at", "length", "versus", "kills", "deaths", "assists", "items",
            ];
            if list
                .iter()
                .any(|one| same.iter().all(|key| one[key] == build[key]))
            {
                continue;
            }
            list.push(build);
            list.sort_by_key(|one| std::cmp::Reverse(one["at"].as_i64()));
            list.truncate(KEPT);
        }
    }

    /// The file for Pinkpoint, without builds from long ago. `None` if there is nothing in it.
    pub fn file(&mut self, now: i64) -> Option<Value> {
        for roles in self.builds.values_mut() {
            for list in roles.values_mut() {
                list.retain(|one| now - one["at"].as_i64().unwrap_or(0) < OLDEST_MS);
            }
            roles.retain(|_, list| !list.is_empty());
        }
        self.builds.retain(|_, roles| !roles.is_empty());
        (!self.builds.is_empty()).then(|| {
            json!({"format": 1, "platform": self.platform, "updated": now, "next": self.next,
                "builds": self.builds})
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::count::tests::{game, timeline};
    use crate::items::{SUMMONERS_RIFT, tests::made_up};

    fn with_ladder() -> Top {
        let mut top = Top::load(Path::new("not there"), "euw1");
        let ladder = json!({"entries": [
            {"puuid": "secret-puuid-7", "leaguePoints": 900},
            {"puuid": "secret-puuid-0", "leaguePoints": 1400}]});
        top.set_ladder(players("CHALLENGER", &ladder));
        top
    }

    #[test]
    fn keeps_builds_but_not_who_played_them() {
        let items = Items::read(&made_up(), SUMMONERS_RIFT).unwrap();
        let mut top = with_ladder();
        assert_eq!(top.next().as_deref(), Some("secret-puuid-0"));
        assert_eq!(top.next().as_deref(), Some("secret-puuid-7"));
        assert_eq!(top.next().as_deref(), Some("secret-puuid-0"));
        let mastery = |second: i64| {
            json!([{"championId": 11, "championPoints": 900},
                {"championId": 5, "championPoints": second}])
        };
        top.set_mastery("secret-puuid-0", &mastery(450));
        let mut one = game("16.24.1");
        for at in 1..=20 {
            one["info"]["gameCreation"] = json!(at * HOUR_MS + 5);
            top.add(&one, &timeline(), &items);
        }
        // The same match again changes nothing.
        top.add(&one, &timeline(), &items);
        let file = top.file(100).unwrap();
        let builds = &file["builds"]["11"]["TOP"];
        assert_eq!(builds.as_array().unwrap().len(), KEPT);
        let newest = &builds[0];
        assert_eq!(newest["at"], 20 * HOUR_MS);
        assert_eq!(builds[1]["at"], 19 * HOUR_MS);
        assert_eq!(newest["main"], true);
        assert_eq!(newest["length"].as_i64().unwrap() % 60, 0);
        assert_eq!(newest["items"], json!([6672, 3031, 3094, 3072, 6673]));
        assert_eq!(newest["versus"], 21);
        assert_eq!(newest["order"], "QEW");
        assert_eq!(file["builds"].as_object().unwrap().len(), 2);
        assert!(!file.to_string().contains("secret"));

        top.set_mastery("secret-puuid-0", &mastery(451));
        one["info"]["gameCreation"] = json!(30 * HOUR_MS);
        top.add(&one, &timeline(), &items);
        let file = top.file(100).unwrap();
        assert_eq!(file["builds"]["11"]["TOP"][0]["main"], false);
        assert!(top.file(30 * HOUR_MS + OLDEST_MS).is_none());
    }

    #[test]
    fn goes_on_with_its_file() {
        let file = std::env::temp_dir().join(format!("pinkpoint-top-{}", std::process::id()));
        let items = Items::read(&made_up(), SUMMONERS_RIFT).unwrap();
        let mut top = with_ladder();
        top.next();
        top.add(&game("16.24.1"), &timeline(), &items);
        let written = top.file(5).unwrap();
        fs::write(&file, written.to_string()).unwrap();
        assert_eq!(Top::load(&file, "euw1").file(5), Some(written));
        assert_eq!(Top::load(&file, "kr").file(5), None);
        fs::write(&file, "{").unwrap();
        assert_eq!(Top::load(&file, "euw1").file(5), None);
        fs::remove_file(file).unwrap();
    }
}
