//! Counts win rates, builds and counters from ranked games, with the user's own Riot API key.
//! Pinkpoint only reads the result file.

mod api;
mod count;
mod items;
mod limit;

use api::{Client, Stop};
use count::Count;
use items::Items;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "\
Usage: pinkpoint-stats [--platform euw1] [--tier EMERALD] [--minutes N]

  --platform  euw1 eun1 tr1 ru me1 na1 br1 la1 la2 kr jp1 oc1 sg2 tw2 vn2 (default euw1)
  --tier      IRON BRONZE SILVER GOLD PLATINUM EMERALD DIAMOND (default EMERALD)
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
/// Master and above are listed differently and are left out.
const TIERS: [&str; 7] = [
    "IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND",
];
const DIVISIONS: [&str; 4] = ["I", "II", "III", "IV"];
/// How long the item data of an older patch is used before looking for the right one.
const ITEMS_AGAIN: Duration = Duration::from_secs(3600);
const SAVE_EVERY: u64 = 25;
const HISTORY_SECONDS: u64 = 14 * 24 * 60 * 60;

#[derive(Debug, PartialEq, Eq)]
struct Options {
    platform: &'static str,
    region: &'static str,
    tier: &'static str,
    minutes: Option<u64>,
}

/// `None` if the usage is to be shown.
fn options(arguments: &[String]) -> Option<Options> {
    let mut options = Options {
        platform: "euw1",
        region: "europe",
        tier: "EMERALD",
        minutes: None,
    };
    let mut arguments = arguments.iter();
    while let Some(name) = arguments.next() {
        let value = arguments.next()?;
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

fn save(folder: &Path, count: &mut Count) {
    count.prune();
    let mut saved = write(&work_file(folder), &count.work());
    // An empty count would replace a result that is still of use.
    if saved.is_ok() && count.matches > 0 {
        let updated = since_1970().as_millis() as u64;
        saved = write(&folder.join("statistics.json"), &count.result(updated));
    }
    if let Err(error) = saved {
        println!("Could not save the statistics: {error}");
    }
}

/// The count so far. A damaged file is kept aside and a new count starts.
fn load(folder: &Path, options: &Options) -> Result<Count, String> {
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
            "The earlier count was damaged. It is now {}",
            aside.display()
        );
        return Ok(new());
    };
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

struct Run {
    client: Client,
    count: Count,
    folder: PathBuf,
    options: Options,
    /// Item data, the patch it was fetched for, and when to look again if it was of another patch.
    items: Option<(String, Items, Option<Instant>)>,
    started: Instant,
    counted: u64,
}

impl Run {
    /// Fetches the item data of the current patch, once.
    fn need_items(&mut self) -> Result<bool, Stop> {
        let patch = self.count.patch().unwrap_or_default();
        if self.items.as_ref().is_some_and(|(of, _, again)| {
            *of == patch && again.is_none_or(|at| Instant::now() < at)
        }) {
            return Ok(true);
        }
        let versions = json_answer(self.client.data_dragon("/api/versions.json")?);
        let versions: Vec<&str> = versions
            .as_ref()
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let prefix = format!("{patch}.");
        // Data Dragon can be a little behind a new patch. Then its newest version is used.
        let Some(version) = versions
            .iter()
            .find(|version| version.starts_with(&prefix))
            .or(versions.first())
            .filter(|version| version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        else {
            return Ok(false);
        };
        let path = format!("/cdn/{version}/data/en_US/item.json");
        let file = json_answer(self.client.data_dragon(&path)?);
        let Some(items) = file.as_ref().and_then(Items::read) else {
            return Ok(false);
        };
        let again = (!version.starts_with(&prefix)).then(|| Instant::now() + ITEMS_AGAIN);
        self.items = Some((patch, items, again));
        Ok(true)
    }

    fn one_match(&mut self, id: &str) -> Result<(), Stop> {
        let path = format!("/lol/match/v5/matches/{id}");
        let Some(game) = json_answer(self.client.riot(self.options.region, &path)?) else {
            return Ok(());
        };
        if !self.count.wants(id, &game) {
            return Ok(());
        }
        let path = format!("{path}/timeline");
        let Some(timeline) = json_answer(self.client.riot(self.options.region, &path)?) else {
            return Ok(());
        };
        if !self.need_items()? {
            println!("Could not get the item data from Data Dragon. Trying again in a minute.");
            return self.client.pause(60_000);
        }
        let Some((_, items, _)) = &self.items else {
            return Ok(());
        };
        if !self.count.add(id, &game, &timeline, items) {
            return Ok(());
        }
        self.counted += 1;
        if self.counted.is_multiple_of(SAVE_EVERY) {
            save(&self.folder, &mut self.count);
            let hours = self.started.elapsed().as_secs_f64() / 3600.0;
            println!(
                "{} matches of patch {}, {:.0} matches per hour",
                self.count.matches,
                self.count.patch().unwrap_or_default(),
                self.counted as f64 / hours
            );
        }
        Ok(())
    }

    /// Goes through the players of the tier, page by page, until told to stop.
    fn collect(&mut self) -> Result<(), Stop> {
        let mut empty = 0;
        let mut counted_before = self.counted;
        loop {
            self.client.check_time()?;
            let (page, division) = self.count.place;
            let path = format!(
                "/lol/league/v4/entries/RANKED_SOLO_5x5/{}/{}?page={page}",
                self.options.tier,
                DIVISIONS[division as usize % 4]
            );
            let answer = json_answer(self.client.riot(self.options.platform, &path)?);
            let entries = answer.as_ref().and_then(Value::as_array);
            if entries.is_some_and(Vec::is_empty) {
                empty += 1;
            }
            for puuid in entries
                .into_iter()
                .flatten()
                .filter_map(|entry| entry["puuid"].as_str())
                .filter(|puuid| plain(puuid))
            {
                let from = since_1970().as_secs().saturating_sub(HISTORY_SECONDS);
                let path = format!(
                    "/lol/match/v5/matches/by-puuid/{puuid}/ids?queue=420&count=20&startTime={from}"
                );
                let ids = json_answer(self.client.riot(self.options.region, &path)?);
                for id in ids.as_ref().and_then(Value::as_array).into_iter().flatten() {
                    match id.as_str() {
                        Some(id) if plain(id) && !self.count.seen(id) => self.one_match(id)?,
                        _ => {}
                    }
                }
            }
            // The place is only kept when it is saved.
            let next = if division < 3 {
                (page, division + 1)
            } else {
                (page + 1, 0)
            };
            self.count.place = next;
            save(&self.folder, &mut self.count);
            if division < 3 {
                continue;
            }
            // All four divisions were empty, so the last page has been passed.
            if empty >= 4 {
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

fn run(options: Options) -> Result<(), String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set.")?;
    let folder = PathBuf::from(local).join("Pinkpoint");
    let key_file = folder.join("riot-key.txt");
    let key = fs::read_to_string(&key_file).unwrap_or_default();
    let key = key.trim_start_matches('\u{feff}').trim();
    if !plain(key) {
        return Err(format!(
            "No usable Riot API key found. Get your own key at https://developer.riotgames.com \
             and save only the key in {}",
            key_file.display()
        ));
    }
    fs::create_dir_all(&folder)
        .map_err(|error| format!("Could not make {}: {error}", folder.display()))?;
    let count = load(&folder, &options)?;
    let started = Instant::now();
    let deadline = options
        .minutes
        .and_then(|minutes| started.checked_add(Duration::from_secs(minutes.saturating_mul(60))));
    let client =
        Client::new(key.to_owned(), deadline).ok_or("Windows could not start a web connection.")?;
    println!(
        "Counting ranked solo games of {} {}. Press Ctrl+C to stop.",
        options.platform, options.tier
    );
    if count.matches > 0 {
        println!(
            "Going on with {} matches of patch {}.",
            count.matches,
            count.patch().unwrap_or_default()
        );
    }
    let mut run = Run {
        client,
        count,
        folder,
        options,
        items: None,
        started,
        counted: 0,
    };
    let stopped = run.collect();
    save(&run.folder, &mut run.count);
    match stopped {
        Err(Stop::Refused) => Err(format!(
            "Riot refuses the key, or it has expired. A development key lasts 24 hours. Put a \
             new key in {}",
            key_file.display()
        )),
        _ => {
            println!(
                "Stopped with {} matches of patch {}.",
                run.count.matches,
                run.count.patch().unwrap_or_else(|| "none".into())
            );
            Ok(())
        }
    }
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
            ("euw1", "europe", "EMERALD", None)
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
    fn saves_and_goes_on() {
        let folder = std::env::temp_dir().join(format!("pinkpoint-stats-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        let options = parse("").unwrap();
        let mut count = load(&folder, &options).unwrap();
        save(&folder, &mut count);
        assert!(!folder.join("statistics.json").exists());

        let items = Items::read(&items::tests::made_up()).unwrap();
        let game = count::tests::game("16.24.1");
        assert!(count.add("EUW1_1", &game, &count::tests::timeline(), &items));
        save(&folder, &mut count);
        save(&folder, &mut count);
        assert_eq!(load(&folder, &options).unwrap().matches, 1);
        assert!(load(&folder, &parse("--tier GOLD").unwrap()).is_err());
        let result = fs::read(folder.join("statistics.json")).unwrap();
        let result: Value = serde_json::from_slice(&result).unwrap();
        assert_eq!(result["matches"], 1);
        for file in fs::read_dir(&folder).unwrap() {
            let text = fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("secret") && !text.contains("puuid"));
        }

        fs::write(work_file(&folder), "{\"format\":").unwrap();
        assert_eq!(load(&folder, &options).unwrap().matches, 0);
        assert!(folder.join("statistics-work.damaged").exists());
        fs::remove_dir_all(folder).unwrap();
    }
}
