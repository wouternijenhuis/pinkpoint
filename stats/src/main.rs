//! Counts win rates, builds and counters from ranked games, with the user's own Riot API key.
//! Pinkpoint only reads the result file.

mod api;
mod changes;
mod count;
mod items;
mod limit;
mod quiet;
mod top;

use api::{Client, Stop};
use count::{ARAM, Count, RANKED_SOLO, Verdict, list};
use items::{HOWLING_ABYSS, Items, SUMMONERS_RIFT};
use quiet::Quiet;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use top::Top;

const USAGE: &str = "\
Usage: pinkpoint-stats [--platform euw1] [--tier EMERALD_PLUS] [--minutes N]

  --platform  euw1 eun1 tr1 ru me1 na1 br1 la1 la2 kr jp1 oc1 sg2 tw2 vn2 (default euw1)
  --tier      EMERALD_PLUS IRON BRONZE SILVER GOLD PLATINUM EMERALD DIAMOND
              (default EMERALD_PLUS: Emerald and everything above it)
  --minutes   stop after this many minutes (default: until Ctrl+C)

It needs your own Riot API key in %LOCALAPPDATA%\\Pinkpoint\\riot-key.txt.";

/// Platforms, with the region that serves their matches.
const PLATFORMS: [(&str, &str); 15] = [
    ("euw1", "europe"),
    ("eun1", "europe"),
    ("tr1", "europe"),
    ("ru", "europe"),
    ("me1", "europe"),
    ("na1", "americas"),
    ("br1", "americas"),
    ("la1", "americas"),
    ("la2", "americas"),
    ("kr", "asia"),
    ("jp1", "asia"),
    ("oc1", "sea"),
    ("sg2", "sea"),
    ("tw2", "sea"),
    ("vn2", "sea"),
];
/// Emerald and everything above it, counted together.
const PLUS: &str = "EMERALD_PLUS";
const TIERS: [&str; 8] = [
    PLUS, "IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND",
];
const DIVISIONS: [&str; 4] = ["I", "II", "III", "IV"];
/// These have no divisions, and Riot lists all their players at once.
const HIGHEST: [&str; 3] = ["master", "grandmaster", "challenger"];
/// Players on a page, as Riot does it for the lower tiers.
const PAGE: usize = 205;
/// Of so many players, one is asked for ARAM matches instead of ranked ones.
const ARAM_ONE_IN: usize = 4;
/// At one in so many players, somebody from the top of the ladder has a turn as well.
const TOP_ONE_IN: usize = 8;
/// The top of the ladder changes once a day.
const LADDER_AGAIN: Duration = Duration::from_secs(12 * 3600);
/// How often to look for a new patch, and how soon to try again without an answer.
const PATCH_AGAIN: Duration = Duration::from_secs(6 * 3600);
const RETRY: Duration = Duration::from_secs(1200);
/// How long the item data of an older patch is used before looking for the right one.
const ITEMS_AGAIN: Duration = Duration::from_secs(3600);
/// Saving often would only wear the disk: the files are tens of megabytes.
const SAVE_EVERY: Duration = Duration::from_secs(600);
/// How often a page is tried again if Riot has a problem. That is more than an hour.
const PAGE_TRIES: u32 = 60;
/// The first result comes sooner, so that there is something to see.
const FIRST_SAVE: u64 = 25;
const HISTORY_SECONDS: u64 = 14 * 24 * 60 * 60;
/// How many of the user's own matches Pinkpoint gets when it asks, and how many Riot tells at once.
const OLDER: usize = 300;
const OLDER_PAGE: usize = 100;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    platform: &'static str,
    region: &'static str,
    tier: &'static str,
    minutes: Option<u64>,
    /// Without a choice of server or tier, an earlier count goes on.
    chosen: bool,
    /// Ends together with this program, even if that one crashes.
    with: Option<u32>,
}

/// `None` if the usage is to be shown.
fn options(arguments: &[String]) -> Option<Options> {
    let mut options = Options {
        platform: "euw1",
        region: "europe",
        tier: PLUS,
        minutes: None,
        chosen: false,
        with: None,
    };
    let mut arguments = arguments.iter();
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
        options.chosen |= matches!(name.as_str(), "--platform" | "--tier");
        match name.as_str() {
            "--platform" => {
                (options.platform, options.region) = PLATFORMS
                    .into_iter()
                    .find(|(platform, _)| platform.eq_ignore_ascii_case(value))?;
            }
            "--tier" => {
                options.tier = TIERS
                    .into_iter()
                    .find(|tier| tier.eq_ignore_ascii_case(value))?;
            }
            "--minutes" => options.minutes = Some(value.parse().ok().filter(|&n| n > 0)?),
            "--with" => options.with = Some(value.parse().ok()?),
            _ => return None,
        }
    }
    Some(options)
}

/// Ids go into request paths, so anything unexpected is left out.
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// A match such as `EUW1_123`, with its server and the region that serves it.
fn place_of(id: &str) -> Option<(&str, &'static str, &'static str)> {
    let (server, number) = id.split_once('_')?;
    let (platform, region) = PLATFORMS
        .into_iter()
        .find(|(platform, _)| platform.eq_ignore_ascii_case(server))?;
    number.parse::<u64>().ok()?;
    Some((id, platform, region))
}

fn since_1970() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn json_answer(answer: Option<Vec<u8>>) -> Option<Value> {
    serde_json::from_slice(&answer?).ok()
}

/// Writes a new file first, so stopping at any time never leaves half a file behind.
fn write(file: &Path, value: &Value) -> std::io::Result<()> {
    let new = file.with_extension("new");
    let mut handle = fs::File::create(&new)?;
    handle.write_all(value.to_string().as_bytes())?;
    handle.sync_all()?;
    drop(handle);
    fs::rename(new, file)
}

fn work_file(folder: &Path) -> PathBuf {
    folder.join("statistics-work.json")
}

fn top_file(folder: &Path) -> PathBuf {
    folder.join("top-builds.json")
}

fn save(folder: &Path, count: &mut Count) {
    count.prune();
    let mut saved = write(&work_file(folder), &count.work());
    // An empty count would replace a result that is still of use.
    if saved.is_ok() && count.matches() != (0, 0) {
        let updated = since_1970().as_millis() as u64;
        saved = write(&folder.join("statistics.json"), &count.result(updated));
    }
    if let Err(error) = saved {
        println!("Could not save the statistics: {error}");
    }
}

/// The groups of players of a tier, with their place in Riot's lists.
fn groups(tier: &str) -> Vec<String> {
    let divided = |tier: &str| {
        DIVISIONS
            .map(|division| format!("/lol/league/v4/entries/RANKED_SOLO_5x5/{tier}/{division}"))
    };
    if tier != PLUS {
        return divided(tier).into();
    }
    let highest =
        HIGHEST.map(|tier| format!("/lol/league/v4/{tier}leagues/by-queue/RANKED_SOLO_5x5"));
    [divided("EMERALD"), divided("DIAMOND")]
        .into_iter()
        .flatten()
        .chain(highest)
        .collect()
}

/// The count so far. A damaged file is kept aside and a new count starts.
fn load(folder: &Path, options: &mut Options) -> Result<Count, String> {
    let file = work_file(folder);
    let new = || Count::new(options.platform, options.tier);
    let text = match fs::read(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(new()),
        Err(error) => return Err(format!("Could not read {}: {error}", file.display())),
    };
    let read = serde_json::from_slice(&text)
        .ok()
        .and_then(Count::from_work);
    let Some(count) = read else {
        let aside = file.with_extension("damaged");
        fs::rename(&file, &aside)
            .map_err(|error| format!("Could not move {}: {error}", file.display()))?;
        println!(
            "The earlier count is damaged or of an older version. It is now {}",
            aside.display()
        );
        return Ok(new());
    };
    let platform = PLATFORMS.into_iter().find(|one| one.0 == count.platform);
    let tier = TIERS.into_iter().find(|&tier| tier == count.tier);
    if let (false, Some(platform), Some(tier)) = (options.chosen, platform, tier) {
        (options.platform, options.region) = platform;
        options.tier = tier;
    }
    if count.platform != options.platform || count.tier != options.tier {
        return Err(format!(
            "The earlier count is of {} {}. Run with --platform {} --tier {} to go on with it, \
             or delete {} to start again.",
            count.platform,
            count.tier,
            count.platform,
            count.tier,
            file.display()
        ));
    }
    Ok(count)
}

/// The items of one patch on both maps, and when to look again if they are of another patch.
struct PatchItems {
    rift: Items,
    abyss: Items,
    again: Option<Instant>,
}

struct Run {
    client: Client,
    count: Count,
    folder: PathBuf,
    options: Options,
    items: HashMap<String, PatchItems>,
    top: Top,
    /// When to ask for the ladder and for a new patch again.
    ladder_at: Instant,
    patch_at: Instant,
    started: Instant,
    counted: u64,
    saved: Instant,
}

impl Run {
    /// The versions of Data Dragon, newest first.
    fn versions(&mut self) -> Result<Vec<String>, Stop> {
        let versions = json_answer(self.client.data_dragon("/api/versions.json")?);
        Ok(list(&versions.unwrap_or_default())
            .iter()
            .filter_map(Value::as_str)
            .filter(|version| version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
            .map(str::to_owned)
            .collect())
    }

    /// Writes down what the newest patch changed, once per patch.
    fn need_changes(&mut self) -> Result<(), Stop> {
        if Instant::now() < self.patch_at {
            return Ok(());
        }
        self.patch_at = Instant::now() + RETRY;
        let versions = self.versions()?;
        let Some((new, old)) = changes::last_two(&versions) else {
            return Ok(());
        };
        let file = self.folder.join("patch-changes.json");
        let known: Value = fs::read(&file)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        if known["format"] != 1 || known["now"] != new || known["before"] != old {
            let mut files = Vec::new();
            for version in [old, new] {
                for name in ["championFull", "item"] {
                    let path = format!("/cdn/{version}/data/en_US/{name}.json");
                    files.push(json_answer(self.client.data_dragon(&path)?).unwrap_or_default());
                }
            }
            let Some(mut found) = changes::compare([&files[0], &files[1]], [&files[2], &files[3]])
            else {
                return Ok(());
            };
            found["format"] = json!(1);
            found["before"] = json!(old);
            found["now"] = json!(new);
            if write(&file, &found).is_err() {
                return Ok(());
            }
        }
        self.patch_at = Instant::now() + PATCH_AGAIN;
        Ok(())
    }

    /// Asks who is at the top of the ladder.
    fn need_ladder(&mut self) -> Result<(), Stop> {
        if Instant::now() < self.ladder_at {
            return Ok(());
        }
        self.ladder_at = Instant::now() + RETRY;
        let mut players = Vec::new();
        for tier in top::TIERS {
            let path = format!(
                "/lol/league/v4/{}leagues/by-queue/RANKED_SOLO_5x5",
                tier.to_ascii_lowercase()
            );
            let Some(answer) = json_answer(self.client.riot(self.options.platform, &path)?) else {
                return Ok(());
            };
            players.extend(top::players(tier, &answer));
        }
        self.top.set_ladder(players);
        self.ladder_at = Instant::now() + LADDER_AGAIN;
        Ok(())
    }

    /// Looks at the newest matches of the next player at the top of the ladder.
    fn top_player(&mut self) -> Result<(), Stop> {
        self.need_ladder()?;
        let Some(puuid) = self.top.next().filter(|puuid| plain(puuid)) else {
            return Ok(());
        };
        let path =
            format!("/lol/champion-mastery/v4/champion-masteries/by-puuid/{puuid}/top?count=2");
        if let Some(mastery) = json_answer(self.client.riot(self.options.platform, &path)?) {
            self.top.set_mastery(&puuid, &mastery);
        }
        self.matches_of(&puuid, RANKED_SOLO, 10, true)
    }

    /// Counts the newest matches of a player.
    fn matches_of(
        &mut self,
        puuid: &str,
        queue: i64,
        most: u32,
        only_top: bool,
    ) -> Result<(), Stop> {
        let from = since_1970().as_secs().saturating_sub(HISTORY_SECONDS);
        let path = format!(
            "/lol/match/v5/matches/by-puuid/{puuid}/ids?queue={queue}&count={most}&startTime={from}"
        );
        // The newest match comes first.
        let ids = json_answer(self.client.riot(self.options.region, &path)?);
        for id in list(&ids.unwrap_or_default()) {
            let Some(id) = id.as_str().filter(|id| plain(id)) else {
                continue;
            };
            let done = self.count.seen(id) || only_top && self.top.seen(id);
            if !done && !self.one_match(id, only_top)? {
                break;
            }
        }
        Ok(())
    }

    /// Fetches the item data of a patch, once.
    fn need_items(&mut self, patch: &str) -> Result<bool, Stop> {
        if self
            .items
            .get(patch)
            .is_some_and(|items| items.again.is_none_or(|at| Instant::now() < at))
        {
            return Ok(true);
        }
        let versions = self.versions()?;
        let prefix = format!("{patch}.");
        // Data Dragon can be a little behind a new patch. Then its newest version is used.
        let Some(version) = versions
            .iter()
            .find(|version| version.starts_with(&prefix))
            .or(versions.first())
        else {
            return Ok(false);
        };
        let path = format!("/cdn/{version}/data/en_US/item.json");
        let file = json_answer(self.client.data_dragon(&path)?).unwrap_or_default();
        let maps = [SUMMONERS_RIFT, HOWLING_ABYSS].map(|map| Items::read(&file, map));
        let [Some(rift), Some(abyss)] = maps else {
            return Ok(false);
        };
        let again = (!version.starts_with(&prefix)).then(|| Instant::now() + ITEMS_AGAIN);
        let items = PatchItems { rift, abyss, again };
        self.items.insert(patch.to_owned(), items);
        Ok(true)
    }

    fn save(&mut self) {
        save(&self.folder, &mut self.count);
        let file = top_file(&self.folder);
        match self.top.file(since_1970().as_millis() as i64) {
            Some(builds) => {
                if let Err(error) = write(&file, &builds) {
                    println!("Could not save the builds of top players: {error}");
                }
            }
            // What is there is too old or from another server.
            None => drop(fs::remove_file(file)),
        }
        self.saved = Instant::now();
    }

    /// Answers Pinkpoint's question about older matches, if there is one.
    fn older(&mut self) -> Result<(), Stop> {
        let file = self.folder.join("history-wanted.json");
        let Ok(text) = fs::read(&file) else {
            return Ok(());
        };
        let wanted: Value = serde_json::from_slice(&text).unwrap_or_default();
        let ids = self.older_matches(&wanted)?;
        let found = json!({"wanted": wanted, "ids": ids});
        // Without a file to answer in, the question stays for the next time.
        if write(&self.folder.join("history-found.json"), &found).is_ok() {
            let _ = fs::remove_file(file);
        }
        Ok(())
    }

    /// The numbers of up to `OLDER` matches of the player of one match, newest first. `None` if
    /// Riot does not tell.
    fn older_matches(&mut self, wanted: &Value) -> Result<Option<Vec<i64>>, Stop> {
        let Some((id, platform, region)) = wanted["match"].as_str().and_then(place_of) else {
            return Ok(None);
        };
        let path = format!("/lol/match/v5/matches/{id}");
        let game = json_answer(self.client.riot(region, &path)?);
        let players = game
            .as_ref()
            .and_then(|game| game["info"]["participants"].as_array());
        let Some(puuid) = players
            .into_iter()
            .flatten()
            .find(|one| one["championId"] == wanted["champion"] && one["teamId"] == wanted["team"])
            .and_then(|one| one["puuid"].as_str())
            .filter(|puuid| plain(puuid))
        else {
            return Ok(None);
        };
        let mut found = Vec::new();
        for start in (0..OLDER).step_by(OLDER_PAGE) {
            let path = format!(
                "/lol/match/v5/matches/by-puuid/{puuid}/ids?start={start}&count={OLDER_PAGE}"
            );
            let Some(page) = json_answer(self.client.riot(region, &path)?) else {
                return Ok(None);
            };
            let page = page.as_array().cloned().unwrap_or_default();
            // Matches from another server cannot be opened in League.
            found.extend(page.iter().filter_map(|id| {
                let (server, number) = id.as_str()?.split_once('_')?;
                number
                    .parse::<i64>()
                    .ok()
                    .filter(|_| server.eq_ignore_ascii_case(platform))
            }));
            if page.len() < OLDER_PAGE {
                break;
            }
        }
        Ok(Some(found))
    }

    /// `false` if the older matches of the same player are not worth asking for.
    fn one_match(&mut self, id: &str, only_top: bool) -> Result<bool, Stop> {
        self.older()?;
        let path = format!("/lol/match/v5/matches/{id}");
        let Some(game) = json_answer(self.client.riot(self.options.region, &path)?) else {
            return Ok(true);
        };
        match self.count.verdict(id, &game) {
            Verdict::Count => {}
            Verdict::Skip => return Ok(true),
            Verdict::TooOld => return Ok(false),
        }
        let path = format!("{path}/timeline");
        let Some(timeline) = json_answer(self.client.riot(self.options.region, &path)?) else {
            return Ok(true);
        };
        let patch = Count::patch_of(&game).unwrap_or_default();
        if !self.need_items(&patch)? {
            println!("Could not get the item data from Data Dragon. Trying again in a minute.");
            self.client.pause(60_000)?;
            return Ok(true);
        }
        let Some(items) = self.items.get(&patch) else {
            return Ok(true);
        };
        let items = if game["info"]["queueId"] == ARAM {
            &items.abyss
        } else {
            &items.rift
        };
        self.top.add(&game, &timeline, items);
        // The top of the ladder is asked far more often than others. Counting that too would give
        // those few players a large part in the win rates.
        if only_top {
            self.top.set_seen(id);
            return Ok(true);
        }
        if !self.count.add(id, &game, &timeline, items) {
            return Ok(true);
        }
        self.counted += 1;
        if self.counted == FIRST_SAVE || self.saved.elapsed() >= SAVE_EVERY {
            self.save();
            let hours = self.started.elapsed().as_secs_f64() / 3600.0;
            let (ranked, aram) = self.count.matches();
            println!(
                "{ranked} ranked and {aram} ARAM matches of patch {}, {:.0} matches per hour",
                self.count.patches().join(" and "),
                self.counted as f64 / hours
            );
        }
        Ok(true)
    }

    /// The players on the current page of a group. `None` if Riot did not answer.
    fn players(&mut self, group: &str) -> Result<Option<Vec<String>>, Stop> {
        let page = self.count.place.0;
        let paged = group.contains("/entries/");
        let path = if paged {
            format!("{group}?page={page}")
        } else {
            group.to_owned()
        };
        let answer = json_answer(self.client.riot(self.options.platform, &path)?);
        let entries = answer.as_ref().and_then(|answer| {
            if paged {
                answer.as_array()
            } else {
                answer["entries"].as_array()
            }
        });
        let skip = if paged { 0 } else { (page as usize - 1) * PAGE };
        Ok(entries.map(|entries| {
            entries
                .iter()
                .skip(skip)
                .take(PAGE)
                .filter_map(|entry| entry["puuid"].as_str())
                .filter(|puuid| plain(puuid))
                .map(str::to_owned)
                .collect()
        }))
    }

    /// Goes through the players of the tier, page by page, until told to stop.
    fn collect(&mut self) -> Result<(), Stop> {
        let groups = groups(self.options.tier);
        let mut empty = 0;
        let mut counted_before = self.counted;
        let mut failed = 0;
        let rest = self.client.quiet.rest();
        if !rest.is_zero() {
            self.client.quiet.tell("resting");
            self.client.pause(rest.as_millis() as u64)?;
        }
        loop {
            self.client.ready()?;
            self.older()?;
            self.need_changes()?;
            let (page, group) = self.count.place;
            let group = (group as usize).min(groups.len() - 1);
            let players = self.players(&groups[group])?;
            // Going on without an answer would skip these players for weeks.
            if players.is_none() && (self.client.offline || failed < PAGE_TRIES) {
                failed += u32::from(!self.client.offline);
                self.client.pause(60_000)?;
                continue;
            }
            failed = 0;
            let players = players.unwrap_or_default();
            if players.is_empty() {
                empty += 1;
            }
            for (index, puuid) in players.iter().enumerate() {
                let aram = index % ARAM_ONE_IN == ARAM_ONE_IN - 1;
                let queue = if aram { ARAM } else { RANKED_SOLO };
                self.matches_of(puuid, queue, 20, false)?;
                if self.options.tier == PLUS && index % TOP_ONE_IN == 0 {
                    self.top_player()?;
                }
            }
            // The place is only kept when it is saved.
            let last = group + 1 == groups.len();
            self.count.place = if last {
                (page + 1, 0)
            } else {
                (page, group as u32 + 1)
            };
            if !last {
                continue;
            }
            // All groups were empty, so the last page has been passed.
            if empty == groups.len() {
                self.count.place = (1, 0);
                if self.counted == counted_before {
                    println!("No new matches. Looking again in a few minutes.");
                    self.client.pause(300_000)?;
                }
                counted_before = self.counted;
            }
            empty = 0;
        }
    }
}

fn run(mut options: Options) -> Result<(), String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set.")?;
    let folder = PathBuf::from(local).join("Pinkpoint");
    let key_file = folder.join("riot-key.txt");
    fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not make {}: {error}", folder.display()))?;
    // Looked at before reading, so a key that is saved in between counts as a newer one.
    let saved = fs::metadata(&key_file).and_then(|file| file.modified());
    let saved = saved.map_or(0, quiet::milliseconds);
    let quiet = Quiet::new(folder.join("statistics-status.json"), saved, options.with)
        .ok_or("Another copy is counting already.")?;
    let key = fs::read_to_string(&key_file).unwrap_or_default();
    let key = key.trim_start_matches('\u{feff}').trim();
    if !plain(key) {
        quiet.tell("refused");
        return Err(format!(
            "No usable Riot API key found. Get your own key at https://developer.riotgames.com \
             and save only the key in {}",
            key_file.display()
        ));
    }
    let count = load(&folder, &mut options).inspect_err(|_| quiet.tell("failed"))?;
    let started = Instant::now();
    let deadline = options
        .minutes
        .and_then(|minutes| started.checked_add(Duration::from_secs(minutes.saturating_mul(60))));
    let client = Client::new(key.to_owned(), deadline, quiet)
        .ok_or("Windows could not start a web connection.")?;
    println!(
        "Counting ranked and ARAM games of players in {} {}. Press Ctrl+C to stop.",
        options.platform, options.tier
    );
    let mut run = Run {
        client,
        count,
        top: Top::load(&top_file(&folder), options.platform),
        folder,
        options,
        items: HashMap::new(),
        ladder_at: started,
        patch_at: started,
        started,
        counted: 0,
        saved: started,
    };
    let stopped = run.collect();
    run.save();
    let refused = stopped == Err(Stop::Refused);
    run.client
        .quiet
        .tell(if refused { "refused" } else { "stopped" });
    if refused {
        return Err(format!(
            "Riot refuses the key, or it has expired. A development key lasts 24 hours. Put a \
             new key in {}",
            key_file.display()
        ));
    }
    let (ranked, aram) = run.count.matches();
    println!("Stopped with {ranked} ranked and {aram} ARAM matches.");
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    let Some(options) = options(&arguments) else {
        println!("{USAGE}");
        let asked = arguments.iter().any(|argument| argument == "--help");
        return if asked {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    };
    match run(options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Option<Options> {
        let arguments: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        options(&arguments)
    }

    #[test]
    fn reads_arguments() {
        let usual = parse("").unwrap();
        assert_eq!(
            (usual.platform, usual.region, usual.tier, usual.minutes),
            ("euw1", "europe", PLUS, None)
        );
        let other = parse("--platform OC1 --tier diamond --minutes 90").unwrap();
        assert_eq!(
            (other.platform, other.region, other.tier, other.minutes),
            ("oc1", "sea", "DIAMOND", Some(90))
        );
        assert_eq!(parse("--platform na1").unwrap().region, "americas");
        assert_eq!(parse("--platform kr").unwrap().region, "asia");
        for wrong in [
            "--help",
            "--tier MASTER",
            "--platform euw",
            "--minutes 0",
            "--minutes x",
            "--tier",
            "--key abc",
            "now",
        ] {
            assert_eq!(parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn finds_the_region_of_a_match() {
        assert_eq!(place_of("EUW1_12"), Some(("EUW1_12", "euw1", "europe")));
        for wrong in ["", "EUW1", "EUW1_", "EUW1_1/x", "MOON_1", "EUW1_1_2"] {
            assert_eq!(place_of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn lists_the_players_of_a_tier() {
        assert_eq!(groups("GOLD").len(), 4);
        let plus = groups(PLUS);
        assert_eq!(plus.len(), 11);
        assert!(plus[4].ends_with("/DIAMOND/I") && plus[8].contains("/masterleagues/"));
    }

    #[test]
    fn saves_and_goes_on() {
        let folder = std::env::temp_dir().join(format!("pinkpoint-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let mut options = parse("").unwrap();
        let mut count = load(&folder, &mut options).unwrap();
        save(&folder, &mut count);
        assert!(!folder.join("statistics.json").exists());

        let items = Items::read(&items::tests::made_up(), SUMMONERS_RIFT).unwrap();
        let game = count::tests::game("16.24.1");
        assert!(count.add("EUW1_1", &game, &count::tests::timeline(), &items));
        save(&folder, &mut count);
        save(&folder, &mut count);
        assert_eq!(load(&folder, &mut options).unwrap().matches(), (1, 0));
        // A choice that differs is refused. No choice goes on with the earlier one.
        assert!(load(&folder, &mut parse("--tier GOLD").unwrap()).is_err());
        assert!(load(&folder, &mut parse("--platform na1").unwrap()).is_err());
        let result = fs::read(folder.join("statistics.json")).unwrap();
        let result: Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(result["matches"], 1);
        for file in fs::read_dir(&folder).unwrap() {
            let text = fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("secret") && !text.contains("puuid"));
        }

        fs::write(work_file(&folder), "{\"format\":").unwrap();
        assert_eq!(load(&folder, &mut options).unwrap().matches(), (0, 0));
        assert!(folder.join("statistics-work.damaged").exists());

        save(&folder, &mut Count::new("kr", "GOLD"));
        let mut options = parse("").unwrap();
        assert_eq!(load(&folder, &mut options).unwrap().tier, "GOLD");
        assert_eq!((options.platform, options.region), ("kr", "asia"));
        fs::remove_dir_all(folder).unwrap();
    }
}
