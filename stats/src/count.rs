//! The count of one patch: what is added for a match, what is kept, and what Pinkpoint reads.
//! Nothing about players is kept: only champions, roles, numbers and the ids of counted matches.

use crate::items::Items;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

const RANKED_SOLO: i64 = 420;
const SHORTEST_SECONDS: i64 = 300;
const ROLES: [&str; 5] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];
const START_ENDS_AT: i64 = 60_000;
/// How many of the most played combinations of a kind are kept per champion and role.
const KEPT: usize = 200;
/// The kinds of combinations, with how many of each go into the result.
const KINDS: [(&str, usize); 8] = [
    ("runes", 5),
    ("spells", 3),
    ("start", 3),
    ("boots", 3),
    ("core", 5),
    ("late", 8),
    ("skills", 3),
    ("versus", usize::MAX),
];

/// Games and wins.
type Tally = [u64; 2];

#[derive(Default)]
struct Role {
    total: Tally,
    /// Per kind, the tallies of each combination. A combination is written as numbers with commas,
    /// skills as `QWE QEW`.
    kinds: BTreeMap<String, BTreeMap<String, Tally>>,
}

fn add(tally: &mut Tally, won: bool) {
    tally[0] += 1;
    tally[1] += u64::from(won);
}

fn numbers(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn read_numbers(text: &str) -> Vec<i64> {
    text.split(',').filter_map(|one| one.parse().ok()).collect()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// `16.24` of `16.24.123.4567`, in a form that compares as numbers.
fn patch_of(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The patch of a match, if it is one that counts.
pub fn countable_patch(game: &Value) -> Option<(u32, u32)> {
    let info = &game["info"];
    let players = list(&info["participants"]);
    let counts = info["queueId"].as_i64() == Some(RANKED_SOLO)
        && info["gameDuration"].as_i64()? >= SHORTEST_SECONDS
        && players.len() == 10
        && players
            .iter()
            .all(|player| player["gameEndedInEarlySurrender"] != true);
    counts.then(|| patch_of(info["gameVersion"].as_str()?))?
}

/// What one player bought, in order, without the purchases and sales that were undone.
fn trades(events: &[&Value]) -> Vec<(i64, i64, bool)> {
    let mut trades: Vec<(i64, i64, bool)> = Vec::new();
    for event in events {
        let at = event["timestamp"].as_i64().unwrap_or(0);
        let item = event["itemId"].as_i64().unwrap_or(0);
        match event["type"].as_str() {
            Some("ITEM_PURCHASED") => trades.push((at, item, true)),
            Some("ITEM_SOLD") => trades.push((at, item, false)),
            Some("ITEM_UNDO") => {
                // `beforeId` is a purchase that is taken back, `afterId` a sale.
                for (field, bought) in [("beforeId", true), ("afterId", false)] {
                    let id = event[field].as_i64().unwrap_or(0);
                    let last = trades
                        .iter()
                        .rposition(|&(_, item, kind)| item == id && kind == bought);
                    if let Some(last) = last {
                        trades.remove(last);
                    }
                }
            }
            _ => {}
        }
    }
    trades
}

struct Build {
    start: Vec<i64>,
    boots: Option<i64>,
    /// Finished items in the order they were first bought.
    finished: Vec<i64>,
}

fn build(events: &[&Value], items: &Items) -> Build {
    let mut build = Build {
        start: Vec::new(),
        boots: None,
        finished: Vec::new(),
    };
    for (at, item, bought) in trades(events) {
        if at < START_ENDS_AT && !items.trinkets.contains(&item) {
            if bought {
                build.start.push(item);
            } else if let Some(held) = build.start.iter().position(|&one| one == item) {
                build.start.remove(held);
            }
        }
        if !bought {
            continue;
        }
        if items.boots.contains(&item) {
            build.boots.get_or_insert(item);
        } else if items.finished.contains(&item) && !build.finished.contains(&item) {
            build.finished.push(item);
        }
    }
    build.start.sort_unstable();
    build
}

/// The first three levels, and the order in which Q, W and E got their five points. Those that
/// did not get there follow by points, and the one that had them first leads.
fn skills(events: &[&Value]) -> Option<(String, String)> {
    const NAMES: [char; 4] = ['Q', 'W', 'E', 'R'];
    let mut first = String::new();
    let mut points = [0u32; 3];
    let mut reached = [usize::MAX; 3];
    let levels = events
        .iter()
        .filter(|event| event["type"] == "SKILL_LEVEL_UP" && event["levelUpType"] != "EVOLVE");
    for (order, event) in levels.enumerate() {
        let Some(slot @ 1..=4) = event["skillSlot"].as_u64() else {
            continue;
        };
        let skill = slot as usize - 1;
        if first.len() < 3 {
            first.push(NAMES[skill]);
        }
        if skill < 3 && points[skill] < 5 {
            points[skill] += 1;
            reached[skill] = order;
        }
    }
    if first.len() < 3 {
        return None;
    }
    let mut order = [0usize, 1, 2];
    order.sort_by_key(|&skill| (std::cmp::Reverse(points[skill]), reached[skill]));
    Some((first, order.map(|skill| NAMES[skill]).iter().collect()))
}

/// Primary tree, secondary tree, four primary runes, two secondary ones and the three shards.
fn runes(perks: &Value) -> Option<Vec<i64>> {
    let style = |name: &str| {
        list(&perks["styles"])
            .iter()
            .find(|style| style["description"] == name)
    };
    let (primary, secondary) = (style("primaryStyle")?, style("subStyle")?);
    let mut runes = vec![primary["style"].as_i64()?, secondary["style"].as_i64()?];
    for (tree, count) in [(primary, 4), (secondary, 2)] {
        let chosen = list(&tree["selections"]);
        if chosen.len() != count {
            return None;
        }
        for one in chosen {
            runes.push(one["perk"].as_i64()?);
        }
    }
    for shard in ["offense", "flex", "defense"] {
        runes.push(perks["statPerks"][shard].as_i64()?);
    }
    Some(runes)
}

pub struct Count {
    pub platform: String,
    pub tier: String,
    patch: Option<(u32, u32)>,
    pub matches: u64,
    bans: BTreeMap<String, u64>,
    champions: BTreeMap<String, BTreeMap<String, Role>>,
    /// Matches of this patch that were counted, and others that need not be asked for again.
    seen: BTreeSet<String>,
    /// Where in the list of players to go on: page and division.
    pub place: (u32, u32),
}

impl Count {
    pub fn new(platform: &str, tier: &str) -> Self {
        Self {
            platform: platform.to_owned(),
            tier: tier.to_owned(),
            patch: None,
            matches: 0,
            bans: BTreeMap::new(),
            champions: BTreeMap::new(),
            seen: BTreeSet::new(),
            place: (1, 0),
        }
    }

    pub fn patch(&self) -> Option<String> {
        self.patch.map(|(major, minor)| format!("{major}.{minor}"))
    }

    pub fn seen(&self, id: &str) -> bool {
        self.seen.contains(id)
    }

    /// Looks at a match before its timeline is fetched. `false` if it is not to be counted. A
    /// newer patch starts the count again.
    pub fn wants(&mut self, id: &str, game: &Value) -> bool {
        if self.seen(id) {
            return false;
        }
        let patch = countable_patch(game);
        if patch.is_none() || patch < self.patch {
            self.seen.insert(id.to_owned());
            return false;
        }
        if patch > self.patch {
            let place = self.place;
            *self = Self::new(&self.platform, &self.tier);
            self.patch = patch;
            self.place = place;
        }
        true
    }

    /// Adds a match. `false` if it was not counted.
    pub fn add(&mut self, id: &str, game: &Value, timeline: &Value, items: &Items) -> bool {
        if !self.wants(id, game) {
            return false;
        }
        let events: Vec<&Value> = list(&timeline["info"]["frames"])
            .iter()
            .flat_map(|frame| list(&frame["events"]))
            .collect();
        // Without events the builds would be empty while the games are counted.
        if events.is_empty() {
            return false;
        }
        self.seen.insert(id.to_owned());
        self.matches += 1;

        let info = &game["info"];
        let banned: HashSet<i64> = list(&info["teams"])
            .iter()
            .flat_map(|team| list(&team["bans"]))
            .filter_map(|ban| ban["championId"].as_i64())
            .filter(|&champion| champion > 0)
            .collect();
        for champion in banned {
            *self.bans.entry(champion.to_string()).or_default() += 1;
        }

        let players = list(&info["participants"]);
        for player in players {
            let position = player["teamPosition"].as_str().unwrap_or_default();
            let champion = player["championId"].as_i64().unwrap_or(0);
            if !ROLES.contains(&position) || champion <= 0 {
                continue;
            }
            let won = player["win"] == true;
            let role = self
                .champions
                .entry(champion.to_string())
                .or_default()
                .entry(position.to_owned())
                .or_default();
            add(&mut role.total, won);
            let mut count = |kind: &str, key: String| {
                let kind = role.kinds.entry(kind.to_owned()).or_default();
                add(kind.entry(key).or_default(), won);
            };

            let number = player["participantId"].as_i64();
            let own: Vec<&Value> = events
                .iter()
                .copied()
                .filter(|event| number.is_some() && event["participantId"].as_i64() == number)
                .collect();
            let build = build(&own, items);
            if !build.start.is_empty() {
                count("start", numbers(&build.start));
            }
            if let Some(boots) = build.boots {
                count("boots", boots.to_string());
            }
            if let Some(core) = build.finished.get(..3) {
                count("core", numbers(core));
            }
            for &item in build.finished.iter().skip(3) {
                count("late", item.to_string());
            }
            if let Some((start, max)) = skills(&own) {
                count("skills", format!("{start} {max}"));
            }
            if let Some(runes) = runes(&player["perks"]) {
                count("runes", numbers(&runes));
            }
            let spells = [&player["summoner1Id"], &player["summoner2Id"]];
            if let [Some(one), Some(two)] = spells.map(Value::as_i64) {
                count("spells", numbers(&[one.min(two), one.max(two)]));
            }
            let opponent = players
                .iter()
                .find(|other| {
                    other["teamId"] != player["teamId"] && other["teamPosition"] == position
                })
                .and_then(|other| other["championId"].as_i64());
            if let Some(opponent) = opponent {
                count("versus", opponent.to_string());
            }
        }
        true
    }

    /// Forgets the rarest combinations, so that the files stay small.
    pub fn prune(&mut self) {
        for role in self.champions.values_mut().flat_map(BTreeMap::values_mut) {
            for (name, combinations) in &mut role.kinds {
                if name == "versus" || combinations.len() <= KEPT {
                    continue;
                }
                let mut ranked: Vec<(String, Tally)> =
                    std::mem::take(combinations).into_iter().collect();
                ranked.sort_by_key(|(_, tally)| std::cmp::Reverse(tally[0]));
                ranked.truncate(KEPT);
                combinations.extend(ranked);
            }
        }
    }

    /// Everything that is needed to go on later.
    pub fn work(&self) -> Value {
        let champions: Map<String, Value> = self
            .champions
            .iter()
            .map(|(id, roles)| {
                let roles: Map<String, Value> = roles
                    .iter()
                    .map(|(name, role)| {
                        let role = json!({"total": role.total, "kinds": role.kinds});
                        (name.clone(), role)
                    })
                    .collect();
                (id.clone(), Value::Object(roles))
            })
            .collect();
        json!({
            "format": 1,
            "platform": self.platform,
            "tier": self.tier,
            "patch": self.patch,
            "matches": self.matches,
            "bans": self.bans,
            "champions": champions,
            "seen": self.seen,
            "place": self.place,
        })
    }

    /// `None` if this is not a file written by `work`.
    pub fn from_work(mut work: Value) -> Option<Self> {
        if work["format"] != 1 {
            return None;
        }
        let mut take = |name: &str| work[name].take();
        let mut count = Self {
            platform: serde_json::from_value(take("platform")).ok()?,
            tier: serde_json::from_value(take("tier")).ok()?,
            patch: serde_json::from_value(take("patch")).ok()?,
            matches: serde_json::from_value(take("matches")).ok()?,
            bans: serde_json::from_value(take("bans")).ok()?,
            champions: BTreeMap::new(),
            seen: serde_json::from_value(take("seen")).ok()?,
            place: serde_json::from_value(take("place")).ok()?,
        };
        let Value::Object(champions) = take("champions") else {
            return None;
        };
        for (id, roles) in champions {
            let Value::Object(roles) = roles else {
                return None;
            };
            for (name, mut role) in roles {
                let role = Role {
                    total: serde_json::from_value(role["total"].take()).ok()?,
                    kinds: serde_json::from_value(role["kinds"].take()).ok()?,
                };
                count
                    .champions
                    .entry(id.clone())
                    .or_default()
                    .insert(name, role);
            }
        }
        Some(count)
    }

    /// The file that Pinkpoint reads.
    pub fn result(&self, updated: u64) -> Value {
        let champions: Map<String, Value> = self
            .champions
            .iter()
            .map(|(id, roles)| {
                let roles: Map<String, Value> = roles
                    .iter()
                    .map(|(name, role)| (name.clone(), role_result(role)))
                    .collect();
                (id.clone(), Value::Object(roles))
            })
            .collect();
        json!({
            "format": 1,
            "platform": self.platform,
            "tier": self.tier,
            "patch": self.patch().unwrap_or_default(),
            "updated": updated,
            "matches": self.matches,
            "bans": self.bans,
            "champions": champions,
        })
    }
}

fn role_result(role: &Role) -> Value {
    let mut result = json!({"games": role.total[0], "wins": role.total[1]});
    for (kind, most) in KINDS {
        let mut ranked: Vec<(&String, &Tally)> =
            role.kinds.get(kind).into_iter().flatten().collect();
        ranked.sort_by_key(|(_, tally)| std::cmp::Reverse(tally[0]));
        result[kind] = ranked
            .into_iter()
            .take(most)
            .map(|(key, &[games, wins])| {
                let mut entry = match kind {
                    "runes" => {
                        let ids = read_numbers(key);
                        let tree = |at: usize| ids.get(at).copied().unwrap_or(0);
                        json!({"primary": tree(0), "secondary": tree(1),
                            "runes": ids.get(2..).unwrap_or_default()})
                    }
                    "skills" => {
                        let (start, max) = key.split_once(' ').unwrap_or_default();
                        json!({"start": start, "max": max})
                    }
                    "versus" => json!({"id": read_numbers(key).first()}),
                    _ => json!({"ids": read_numbers(key)}),
                };
                entry["games"] = games.into();
                entry["wins"] = wins.into();
                entry
            })
            .collect();
    }
    result
}

#[cfg(test)]
pub mod tests;
