//! The count of the last two patches: what is added for a match, what is kept, and what Pinkpoint reads.
//! Nothing about players is kept: only champions, roles, numbers and the ids of counted matches.

use crate::items::Items;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};

pub const RANKED_SOLO: i64 = 420;
pub const ARAM: i64 = 450;
/// With this many ranked matches a patch stands on its own. Until then the one before it counts too.
const ENOUGH: u64 = 30_000;
/// The only role in ARAM.
const ANY: &str = "ANY";
const SHORTEST_SECONDS: i64 = 300;
const ROLES: [&str; 5] = ["TOP", "JUNGLE", "MIDDLE", "BOTTOM", "UTILITY"];
const START_ENDS_AT: i64 = 60_000;
/// How many of the most played combinations of a kind are kept per champion and role.
const KEPT: usize = 200;
/// The kinds of combinations, with how many of each go into the result.
const KINDS: [(&str, usize); 9] = [
    ("runes", 8),
    ("spells", 3),
    ("start", 3),
    ("boots", 3),
    ("core", 8),
    ("late", 8),
    ("skills", 5),
    ("versus", usize::MAX),
    ("duo", 120),
];
/// The kinds that are also counted per lane opponent. Few games are of one matchup, so these go by
/// the main choice: the keystone for runes and the first finished item for items.
const AGAINST: [&str; 6] = ["runes", "spells", "start", "boots", "core", "skills"];
/// With fewer games a matchup or a choice in it says nothing.
const MATCHUP_GAMES: u64 = 20;
const CHOICE_GAMES: u64 = 5;
const CHOICES: usize = 3;
/// Roles that play much of the game together.
const DUOS: [(&str, &str); 3] = [
    ("BOTTOM", "UTILITY"),
    ("JUNGLE", "TOP"),
    ("JUNGLE", "MIDDLE"),
];

/// Games and wins.
type Tally = [u64; 2];
/// A choice in the result, with how well it does.
type Scored = (f64, Value);

#[derive(Default)]
struct Role {
    total: Tally,
    /// Per kind, the tallies of each combination. A combination is written as numbers with commas,
    /// skills as `QWE QEW`, somebody to play with as `JUNGLE,64`, and a choice against a lane
    /// opponent as `17 runes 8437`.
    kinds: BTreeMap<String, BTreeMap<String, Tally>>,
}

fn add(tally: &mut Tally, won: bool) {
    tally[0] += 1;
    tally[1] += u64::from(won);
}

/// Everything that happened in a match, in order.
pub fn events(timeline: &Value) -> Vec<&Value> {
    list(&timeline["info"]["frames"])
        .iter()
        .flat_map(|frame| list(&frame["events"]))
        .collect()
}

fn numbers(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

fn read_numbers(text: &str) -> Vec<i64> {
    text.split(',').filter_map(|one| one.parse().ok()).collect()
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

/// `16.24` of `16.24.123.4567`, in a form that compares as numbers.
pub fn patch_of(version: &str) -> Option<(u32, u32)> {
    let mut parts = version.split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// The patch and queue of a match, if it is one that counts.
fn countable(game: &Value) -> Option<((u32, u32), i64)> {
    let info = &game["info"];
    let players = list(&info["participants"]);
    let queue = info["queueId"].as_i64()?;
    let counts = matches!(queue, RANKED_SOLO | ARAM)
        && info["gameDuration"].as_i64()? >= SHORTEST_SECONDS
        && players.len() == 10
        && players
            .iter()
            .all(|player| player["gameEndedInEarlySurrender"] != true);
    counts.then(|| Some((patch_of(info["gameVersion"].as_str()?)?, queue)))?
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

/// What one player took and bought.
pub struct Choices {
    pub start: Vec<i64>,
    pub boots: Option<i64>,
    pub finished: Vec<i64>,
    pub skills: Option<(String, String)>,
    pub runes: Option<Vec<i64>>,
    pub spells: Option<[i64; 2]>,
}

impl Choices {
    pub fn of(player: &Value, events: &[&Value], items: &Items) -> Self {
        let number = player["participantId"].as_i64();
        let own: Vec<&Value> = events
            .iter()
            .copied()
            .filter(|event| number.is_some() && event["participantId"].as_i64() == number)
            .collect();
        let build = build(&own, items);
        let spells = [&player["summoner1Id"], &player["summoner2Id"]].map(Value::as_i64);
        Self {
            start: build.start,
            boots: build.boots,
            finished: build.finished,
            skills: skills(&own),
            runes: runes(&player["perks"]),
            spells: match spells {
                [Some(one), Some(two)] => Some([one.min(two), one.max(two)]),
                _ => None,
            },
        }
    }
}

/// The champion with the same role in the other team.
pub fn opponent(players: &[Value], player: &Value) -> Option<i64> {
    players
        .iter()
        .find(|other| {
            other["teamId"] != player["teamId"] && other["teamPosition"] == player["teamPosition"]
        })
        .and_then(|other| other["championId"].as_i64())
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

/// The totals of one kind of match.
#[derive(Default)]
struct Board {
    matches: u64,
    bans: BTreeMap<String, u64>,
    champions: BTreeMap<String, BTreeMap<String, Role>>,
}

struct Patch {
    number: (u32, u32),
    ranked: Board,
    aram: Board,
    /// The matches that were counted.
    seen: BTreeSet<String>,
}

/// What to do with a match, before its timeline is fetched.
#[derive(Debug, PartialEq, Eq)]
pub enum Verdict {
    Count,
    Skip,
    /// Older than what is counted, and so are the matches before it.
    TooOld,
}

pub struct Count {
    pub platform: String,
    pub tier: String,
    /// At most two, the newest first.
    patches: Vec<Patch>,
    /// Matches that do not count and need not be asked for again.
    skipped: BTreeSet<String>,
    /// Where in the list of players to go on: page and group.
    pub place: (u32, u32),
}

fn patch_name((major, minor): (u32, u32)) -> String {
    format!("{major}.{minor}")
}

impl Count {
    pub fn new(platform: &str, tier: &str) -> Self {
        Self {
            platform: platform.to_owned(),
            tier: tier.to_owned(),
            patches: Vec::new(),
            skipped: BTreeSet::new(),
            place: (1, 0),
        }
    }

    /// The patches that go into the result.
    fn shown(&self) -> &[Patch] {
        match self.patches.first() {
            Some(newest) if newest.ranked.matches >= ENOUGH => &self.patches[..1],
            _ => &self.patches,
        }
    }

    /// Ranked and ARAM matches in the result.
    pub fn matches(&self) -> (u64, u64) {
        self.shown().iter().fold((0, 0), |(ranked, aram), patch| {
            (ranked + patch.ranked.matches, aram + patch.aram.matches)
        })
    }

    /// The patches in the result that have matches, such as `16.24 and 16.23`.
    pub fn patches(&self) -> Vec<String> {
        self.shown()
            .iter()
            .filter(|patch| patch.ranked.matches + patch.aram.matches > 0)
            .map(|patch| patch_name(patch.number))
            .collect()
    }

    pub fn patch_of(game: &Value) -> Option<String> {
        countable(game).map(|(patch, _)| patch_name(patch))
    }

    pub fn seen(&self, id: &str) -> bool {
        self.skipped.contains(id) || self.patches.iter().any(|patch| patch.seen.contains(id))
    }

    /// Looks at a match before its timeline is fetched. A newer patch pushes out the oldest one.
    pub fn verdict(&mut self, id: &str, game: &Value) -> Verdict {
        if self.seen(id) {
            return Verdict::Skip;
        }
        let Some((number, _)) = countable(game) else {
            self.skipped.insert(id.to_owned());
            return Verdict::Skip;
        };
        let newest = self.patches.first().map(|patch| patch.number);
        if self.shown().iter().any(|patch| patch.number == number) {
            return Verdict::Count;
        }
        let patch = Patch {
            number,
            ranked: Board::default(),
            aram: Board::default(),
            seen: BTreeSet::new(),
        };
        // The second one is not always the patch right before the newest, if nothing ran in between.
        let is_second = self
            .patches
            .get(1)
            .is_none_or(|second| number > second.number);
        if newest.is_none_or(|newest| number > newest) {
            self.patches.insert(0, patch);
            self.patches.truncate(2);
            self.skipped.clear();
            return Verdict::Count;
        }
        if is_second && self.patches[0].ranked.matches < ENOUGH {
            self.patches.truncate(1);
            self.patches.push(patch);
            return Verdict::Count;
        }
        self.skipped.insert(id.to_owned());
        Verdict::TooOld
    }

    /// Adds a match. `false` if it was not counted.
    pub fn add(&mut self, id: &str, game: &Value, timeline: &Value, items: &Items) -> bool {
        if self.verdict(id, game) != Verdict::Count {
            return false;
        }
        let Some((number, queue)) = countable(game) else {
            return false;
        };
        let Some(patch) = self.patches.iter_mut().find(|patch| patch.number == number) else {
            return false;
        };
        let events = events(timeline);
        // Without events the builds would be empty while the games are counted.
        if events.is_empty() {
            return false;
        }
        patch.seen.insert(id.to_owned());
        let ranked = queue == RANKED_SOLO;
        let board = if ranked {
            &mut patch.ranked
        } else {
            &mut patch.aram
        };
        board.add(&game["info"], &events, items, ranked);
        true
    }

    /// Forgets the rarest combinations, so that the files stay small.
    pub fn prune(&mut self) {
        for patch in &mut self.patches {
            patch.ranked.prune();
            patch.aram.prune();
        }
    }

    /// Everything that is needed to go on later.
    pub fn work(&self) -> Value {
        let patches: Vec<Value> = self
            .patches
            .iter()
            .map(|patch| {
                json!({"number": patch.number, "ranked": patch.ranked.work(),
                    "aram": patch.aram.work(), "seen": patch.seen})
            })
            .collect();
        json!({
            "format": 2,
            "platform": self.platform,
            "tier": self.tier,
            "patches": patches,
            "skipped": self.skipped,
            "place": self.place,
        })
    }

    /// `None` if this is not a file written by `work`.
    pub fn from_work(mut work: Value) -> Option<Self> {
        if work["format"] != 2 {
            return None;
        }
        let mut take = |name: &str| work[name].take();
        let Value::Array(patches) = take("patches") else {
            return None;
        };
        Some(Self {
            platform: serde_json::from_value(take("platform")).ok()?,
            tier: serde_json::from_value(take("tier")).ok()?,
            skipped: serde_json::from_value(take("skipped")).ok()?,
            place: serde_json::from_value(take("place")).ok()?,
            patches: patches
                .into_iter()
                .map(|mut patch| {
                    Some(Patch {
                        number: serde_json::from_value(patch["number"].take()).ok()?,
                        ranked: Board::from_work(patch["ranked"].take())?,
                        aram: Board::from_work(patch["aram"].take())?,
                        seen: serde_json::from_value(patch["seen"].take()).ok()?,
                    })
                })
                .collect::<Option<_>>()?,
        })
    }

    /// The file that Pinkpoint reads.
    pub fn result(&self, updated: u64) -> Value {
        let (mut ranked, mut aram) = (Board::default(), Board::default());
        for patch in self.shown() {
            ranked.join(&patch.ranked);
            aram.join(&patch.aram);
        }
        let patches = self.patches();
        json!({
            "format": 1,
            "platform": self.platform,
            "tier": self.tier,
            "patch": patches.first().cloned().unwrap_or_default(),
            "patches": patches,
            "updated": updated,
            "matches": ranked.matches,
            "bans": ranked.bans,
            "champions": ranked.result(),
            "aram": {"matches": aram.matches, "champions": aram.result()},
            "change": self.change(),
        })
    }

    /// The last two patches beside each other. Null until both have matches.
    fn change(&self) -> Value {
        let side = |patch: &Patch| {
            json!({"patch": patch_name(patch.number), "ranked": patch.ranked.totals(),
                "aram": patch.aram.totals()})
        };
        match self.patches.as_slice() {
            [now, before] if now.ranked.matches > 0 && before.ranked.matches > 0 => {
                json!({"now": side(now), "before": side(before)})
            }
            _ => Value::Null,
        }
    }
}

impl Board {
    fn add(&mut self, info: &Value, events: &[&Value], items: &Items, ranked: bool) {
        self.matches += 1;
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
            let position = if ranked {
                player["teamPosition"].as_str().unwrap_or_default()
            } else {
                ANY
            };
            let champion = player["championId"].as_i64().unwrap_or(0);
            if (ranked && !ROLES.contains(&position)) || champion <= 0 {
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
            // Nobody has a lane in ARAM.
            let opponent = opponent(players, player).filter(|_| ranked);
            let mut count = |kind: &str, key: String| {
                if let Some(opponent) =
                    opponent.filter(|_| AGAINST.contains(&kind) && kind != "core")
                {
                    let choice = format!("{opponent} {kind} {}", main_choice(kind, &key));
                    let against = role.kinds.entry("against".to_owned()).or_default();
                    add(against.entry(choice).or_default(), won);
                }
                let kind = role.kinds.entry(kind.to_owned()).or_default();
                add(kind.entry(key).or_default(), won);
            };

            let choices = Choices::of(player, events, items);
            // The first item counts too if the game ended before the third.
            if let (Some(opponent), Some(first)) = (opponent, choices.finished.first()) {
                count("against", format!("{opponent} core {first}"));
            }
            if !choices.start.is_empty() {
                count("start", numbers(&choices.start));
            }
            if let Some(boots) = choices.boots {
                count("boots", boots.to_string());
            }
            if let Some(core) = choices.finished.get(..3) {
                count("core", numbers(core));
            }
            for &item in choices.finished.iter().skip(3) {
                count("late", item.to_string());
            }
            if let Some((start, max)) = choices.skills {
                count("skills", format!("{start} {max}"));
            }
            if let Some(runes) = choices.runes {
                count("runes", numbers(&runes));
            }
            if let Some(spells) = choices.spells {
                count("spells", numbers(&spells));
            }
            if !ranked {
                continue;
            }
            if let Some(opponent) = opponent {
                count("versus", opponent.to_string());
            }
            for other in players {
                let role = other["teamPosition"].as_str().unwrap_or_default();
                let is_duo = DUOS.contains(&(position, role)) || DUOS.contains(&(role, position));
                let mate = other["championId"].as_i64().unwrap_or(0);
                if is_duo && other["teamId"] == player["teamId"] && mate > 0 {
                    count("duo", format!("{role},{mate}"));
                }
            }
        }
    }

    fn join(&mut self, other: &Self) {
        let sum = |to: &mut Tally, from: &Tally| {
            to[0] += from[0];
            to[1] += from[1];
        };
        self.matches += other.matches;
        for (id, bans) in &other.bans {
            *self.bans.entry(id.clone()).or_default() += bans;
        }
        for (id, roles) in &other.champions {
            for (name, role) in roles {
                let champion = self.champions.entry(id.clone()).or_default();
                let to = champion.entry(name.clone()).or_default();
                sum(&mut to.total, &role.total);
                for (kind, combinations) in &role.kinds {
                    let kind = to.kinds.entry(kind.clone()).or_default();
                    for (key, tally) in combinations {
                        sum(kind.entry(key.clone()).or_default(), tally);
                    }
                }
            }
        }
    }

    fn prune(&mut self) {
        for role in self.champions.values_mut().flat_map(BTreeMap::values_mut) {
            for (name, combinations) in &mut role.kinds {
                if ["versus", "duo", "against"].contains(&name.as_str())
                    || combinations.len() <= KEPT
                {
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

    fn each(&self, value: impl Fn(&Role) -> Value) -> Map<String, Value> {
        let roles = |roles: &BTreeMap<String, Role>| -> Map<String, Value> {
            roles
                .iter()
                .map(|(name, role)| (name.clone(), value(role)))
                .collect()
        };
        self.champions
            .iter()
            .map(|(id, all)| (id.clone(), Value::Object(roles(all))))
            .collect()
    }

    fn result(&self) -> Map<String, Value> {
        self.each(role_result)
    }

    /// Only games and wins, without builds.
    fn totals(&self) -> Value {
        json!({"matches": self.matches, "bans": self.bans,
            "champions": self.each(|role| json!({"games": role.total[0], "wins": role.total[1]}))})
    }

    fn work(&self) -> Value {
        let champions = self.each(|role| json!({"total": role.total, "kinds": role.kinds}));
        json!({"matches": self.matches, "bans": self.bans, "champions": champions})
    }

    fn from_work(mut work: Value) -> Option<Self> {
        let mut board = Self {
            matches: serde_json::from_value(work["matches"].take()).ok()?,
            bans: serde_json::from_value(work["bans"].take()).ok()?,
            champions: BTreeMap::new(),
        };
        let Value::Object(champions) = work["champions"].take() else {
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
                board
                    .champions
                    .entry(id.clone())
                    .or_default()
                    .insert(name, role);
            }
        }
        Some(board)
    }
}

fn role_result(role: &Role) -> Value {
    let mut result = json!({"games": role.total[0], "wins": role.total[1]});
    for (kind, most) in KINDS {
        let mut ranked: Vec<(&String, &Tally)> =
            role.kinds.get(kind).into_iter().flatten().collect();
        ranked.sort_by_key(|(_, tally)| std::cmp::Reverse(tally[0]));
        // A jungler has pairs with two roles, and each has its own room.
        let mut taken: BTreeMap<&str, usize> = BTreeMap::new();
        result[kind] = ranked
            .into_iter()
            .filter(|(key, _)| {
                let mate = key.split_once(',').filter(|_| kind == "duo");
                let taken = taken.entry(mate.map_or("", |(role, _)| role)).or_default();
                *taken += 1;
                *taken <= most
            })
            .map(|(key, tally)| entry(kind, key, tally))
            .collect();
    }
    result["matchups"] = Value::Object(matchups(role));
    result
}

fn entry(kind: &str, key: &str, &[games, wins]: &Tally) -> Value {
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
        "duo" => {
            let (role, id) = key.split_once(',').unwrap_or_default();
            json!({"role": role, "id": read_numbers(id).first()})
        }
        _ => json!({"ids": read_numbers(key)}),
    };
    entry["games"] = games.into();
    entry["wins"] = wins.into();
    entry
}

/// The part of a combination that is counted per lane opponent.
fn main_choice<'a>(kind: &str, key: &'a str) -> &'a str {
    let part = match kind {
        // After the two trees.
        "runes" => key.split(',').nth(2),
        "core" => key.split(',').next(),
        _ => Some(key),
    };
    part.unwrap_or(key)
}

/// A win rate that is pulled towards what is expected, as strongly as `weight` games would.
fn pulled(&[games, wins]: &Tally, expected: f64, weight: f64) -> f64 {
    (wins as f64 + weight * expected) / (games as f64 + weight)
}

/// Per lane opponent the choices that win most, best first, in the form of a role. The games are
/// those of the main choice in this matchup. Its other runes and items are the combination that
/// wins most against everybody.
fn matchups(role: &Role) -> Map<String, Value> {
    let nothing = BTreeMap::new();
    let kind = |name: &str| role.kinds.get(name).unwrap_or(&nothing);
    let usual = pulled(&role.total, 0.5, 50.0);
    // Per kind and main choice: how it does against everybody, and its best combination.
    let mut general: BTreeMap<(&str, &str), (Tally, &str, f64)> = BTreeMap::new();
    for name in AGAINST {
        for (key, tally) in kind(name) {
            let score = pulled(tally, usual, 50.0);
            let of = general
                .entry((name, main_choice(name, key)))
                .or_insert(([0, 0], key, score));
            of.0[0] += tally[0];
            of.0[1] += tally[1];
            if score > of.2 {
                (of.1, of.2) = (key, score);
            }
        }
    }
    // The lanes themselves were counted longer than the choices in them.
    let mut told: BTreeMap<(&str, &str), u64> = BTreeMap::new();
    for (key, tally) in kind("against") {
        let mut parts = key.splitn(3, ' ');
        if let (Some(opponent), Some(name)) = (parts.next(), parts.next()) {
            *told.entry((opponent, name)).or_default() += tally[0];
        }
    }
    let mut found: BTreeMap<&str, BTreeMap<&str, Vec<Scored>>> = BTreeMap::new();
    for (key, tally) in kind("against") {
        let mut parts = key.splitn(3, ' ');
        let (Some(opponent), Some(name), Some(choice)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some(lane) = kind("versus").get(opponent) else {
            continue;
        };
        let Some((all, best, _)) = general.get(&(name, choice)) else {
            continue;
        };
        if told.get(&(opponent, name)) < Some(&MATCHUP_GAMES) || tally[0] < CHOICE_GAMES {
            continue;
        }
        let harder = pulled(lane, usual, 50.0) - usual;
        let expected = (pulled(all, usual, 50.0) + harder).clamp(0.05, 0.95);
        let score = pulled(tally, expected, 30.0);
        // Not a good choice, even if nothing else was tried often enough.
        if score < usual + harder {
            continue;
        }
        let of = found.entry(opponent).or_default().entry(name).or_default();
        of.push((score, entry(name, best, tally)));
    }
    found
        .into_iter()
        .map(|(opponent, mut kinds)| {
            let lane = kind("versus")[opponent];
            let mut result = json!({"games": lane[0], "wins": lane[1]});
            for name in AGAINST {
                let mut list = kinds.remove(name).unwrap_or_default();
                list.sort_by(|a, b| b.0.total_cmp(&a.0));
                let best = list.into_iter().take(CHOICES).map(|(_, one)| one);
                result[name] = best.collect();
            }
            (opponent.to_owned(), result)
        })
        .collect()
}

#[cfg(test)]
pub mod tests;
