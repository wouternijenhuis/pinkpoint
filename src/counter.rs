//! Switches the separate `pinkpoint-stats` program on and off. It counts win rates with the user's
//! own Riot key, and is not part of the download. Without it, none of this does anything.

use crate::shell;
use serde_json::{Value, json};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};
use std::thread::{self, Thread};
use std::time::{Duration, Instant, UNIX_EPOCH};
use std::{env, fs};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW, EVENT_MODIFY_STATE, OpenEventW, OpenMutexW,
    SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows_sys::w;

/// After it stopped by itself, it gets another chance after this long.
const AGAIN: Duration = Duration::from_secs(60);

/// What came of the last question about older matches, for the window.
static OLDER: Mutex<Value> = Mutex::new(Value::Null);

static WANTED: AtomicBool = AtomicBool::new(false);
static WATCH: OnceLock<Thread> = OnceLock::new();

fn program() -> Option<PathBuf> {
    let program = env::current_exe()
        .ok()?
        .with_file_name("pinkpoint-stats.exe");
    program.is_file().then_some(program)
}

/// When the key was saved, in milliseconds since 1970. The key itself is never read here.
fn key_saved() -> Option<u64> {
    let file = shell::data_folder()?.join("riot-key.txt");
    let saved = fs::metadata(file).ok()?.modified().ok()?;
    let since = saved.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// What the program wrote last: its state, since when, and when its key was saved.
fn status() -> Value {
    shell::data_folder()
        .and_then(|folder| fs::read(folder.join("statistics-status.json")).ok())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

/// Asks for the numbers of older matches of the account that played in `known`. The program does it
/// between its own requests, because Riot's limit is for both together.
pub fn ask_older(known: &Value) -> Option<()> {
    let folder = shell::data_folder()?;
    let file = folder.join("history-wanted.json");
    let new = file.with_extension("new");
    fs::write(&new, known.to_string()).ok()?;
    fs::rename(new, file).ok()?;
    *OLDER.lock().unwrap_or_else(PoisonError::into_inner) = Value::Null;
    Some(())
}

/// The answer: the number of the match that was asked with, and those of the older ones.
pub fn take_older() -> Option<(i64, Vec<i64>)> {
    let file = shell::data_folder()?.join("history-found.json");
    let text = fs::read(&file).ok()?;
    fs::remove_file(&file).ok()?;
    let found: Value = serde_json::from_slice(&text).ok()?;
    let ids: Option<Vec<i64>> = found["ids"]
        .as_array()
        .map(|ids| ids.iter().filter_map(Value::as_i64).collect());
    *OLDER.lock().unwrap_or_else(PoisonError::into_inner) =
        json!(ids.as_ref().map_or(-1, |ids| ids.len() as i64));
    let known = found["match"].as_str()?.split_once('_')?.1.parse().ok()?;
    Some((known, ids?))
}

/// Another key is needed before it makes sense to try again.
fn is_refused() -> bool {
    let status = status();
    status["state"] == "refused" && status["key"].as_u64() == key_saved()
}

fn is_running() -> bool {
    // SAFETY: the name is static, and the handle is closed.
    unsafe {
        let copy = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, w!("Local\\pinkpoint-stats"));
        !copy.is_null() && CloseHandle(copy) != 0
    }
}

/// It saves what it has and ends.
fn ask_to_stop() {
    // SAFETY: the name is static, and the handle is closed.
    unsafe {
        let stop = OpenEventW(EVENT_MODIFY_STATE, 0, w!("Local\\pinkpoint-stats-stop"));
        if !stop.is_null() {
            SetEvent(stop);
            CloseHandle(stop);
        }
    }
}

fn start() -> Option<Child> {
    Command::new(program()?)
        .args(["--with", &std::process::id().to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn()
        .ok()
}

fn watch() {
    let mut child: Option<Child> = None;
    let mut started: Option<Instant> = None;
    loop {
        let ended = child
            .as_mut()
            .is_none_or(|child| !matches!(child.try_wait(), Ok(None)));
        let running = !ended || is_running();
        if WANTED.load(Ordering::SeqCst) {
            let soon = started.is_some_and(|at| at.elapsed() < AGAIN);
            if !running && !soon && key_saved().is_some() && !is_refused() {
                child = start();
                started = Some(Instant::now());
            }
            thread::park_timeout(Duration::from_secs(5));
        } else if running {
            // Asked more than once, because a program that just started may not listen yet.
            ask_to_stop();
            thread::park_timeout(Duration::from_secs(1));
        } else {
            started = None;
            thread::park();
        }
    }
}

/// Follows the user's choice. Nothing runs until it is switched on for the first time.
pub fn set(wanted: bool) {
    WANTED.store(wanted, Ordering::SeqCst);
    if wanted || WATCH.get().is_some() {
        WATCH
            .get_or_init(|| thread::spawn(watch).thread().clone())
            .unpark();
    }
}

/// For the window.
pub fn describe() -> Value {
    let running = is_running();
    // Until the answer has been taken in, too.
    let asked = shell::data_folder().is_some_and(|folder| {
        ["history-wanted.json", "history-found.json"]
            .iter()
            .any(|name| folder.join(name).exists())
    });
    let state = status()["state"].clone();
    let shown = running || is_refused() || state == "failed";
    json!({
        "installed": program().is_some(),
        "key": key_saved().is_some(),
        "wanted": WANTED.load(Ordering::SeqCst),
        "running": running,
        "asked": asked,
        "older": *OLDER.lock().unwrap_or_else(PoisonError::into_inner),
        "state": if shown { state } else { Value::Null },
    })
}
