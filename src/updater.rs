//! Asks GitHub for a newer version, and puts it in place when the user says so.

use crate::companion::{Companion, View};
use crate::http::{Failure, Web};
use crate::{lcu, shell, tray};
use pinkpoint::update::{self, LARGEST, Release, Version};
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{env, fs, io, thread};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP, WM_COMMAND};

/// Tells the main window that a new version was found.
pub const WM_UPDATE: u32 = WM_APP + 6;
/// Tells a new version to wait for the old one to close.
pub const UPDATED: &str = "--updated";
/// The same for the old version, when Windows refused to start the new one.
pub const REFUSED: &str = "--update-refused";

const API: &str = "api.github.com";
const SITE: &str = "github.com";
const REPOSITORY: &str = "wouternijenhuis/pinkpoint";
pub const RELEASES: &str = "https://github.com/wouternijenhuis/pinkpoint/releases";
const LONGEST_LIST: u64 = 2 * 1024 * 1024;
/// Windows may still be connecting right after it started.
const FIRST_LOOK: Duration = Duration::from_secs(20);
/// After a look that failed or was put off.
const RETRY: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Checking,
    Downloading,
    Restarting,
}

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Checking => "checking",
            Self::Downloading => "downloading",
            Self::Restarting => "restarting",
        }
    }
}

struct State {
    stage: Stage,
    release: Option<Release>,
    /// Why the last thing that the user asked for did not work.
    problem: Option<&'static str>,
    /// When GitHub last answered, in milliseconds since 1970.
    checked: u64,
    /// The last version that the user got a message about.
    told: String,
}

impl State {
    /// A newer version that was found before Pinkpoint started, without its details.
    fn forgotten(&self) -> Option<&str> {
        let newer = Version::parse(&self.told).is_some_and(|told| told > current());
        (newer && self.release.is_none()).then_some(self.told.as_str())
    }
}

enum Wish {
    Look,
    Install,
    /// The user changed the daily look.
    Switched,
}

pub struct Updater {
    wishes: Sender<Wish>,
    state: Arc<Mutex<State>>,
    companion: Arc<Companion>,
    /// The window should go to the page with updates.
    show: AtomicBool,
}

fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("the version in Cargo.toml has three numbers")
}

impl Updater {
    pub fn new(window: HWND, companion: Arc<Companion>) -> Self {
        let (wishes, inbox) = channel();
        let notes = load_notes();
        let state = Arc::new(Mutex::new(State {
            stage: Stage::Idle,
            release: None,
            problem: None,
            checked: notes["checked"].as_u64().unwrap_or(0),
            told: notes["told"].as_str().unwrap_or("").to_owned(),
        }));
        let worker = Worker {
            state: state.clone(),
            companion: companion.clone(),
            window: window as isize,
        };
        thread::spawn(move || worker.run(&inbox));
        Self {
            wishes,
            state,
            companion,
            show: AtomicBool::new(false),
        }
    }

    pub fn look(&self) {
        let _ = self.wishes.send(Wish::Look);
    }

    pub fn install(&self) {
        let _ = self.wishes.send(Wish::Install);
    }

    pub fn switched(&self) {
        let _ = self.wishes.send(Wish::Switched);
    }

    /// The newer version, if there is one.
    pub fn found(&self) -> Option<String> {
        let state = lock(&self.state);
        state.release.as_ref().map(|one| one.version.to_string())
    }

    /// The new version was put in place, but did not start.
    pub fn refused(&self) {
        lock(&self.state).problem =
            Some("Windows did not start the new version, so the old one is back.");
    }

    pub fn show(&self) {
        self.show.store(true, Ordering::Relaxed);
    }

    /// Whether the window should go to the page with updates. Answers yes only once.
    pub fn take_show(&self) -> bool {
        self.show.swap(false, Ordering::Relaxed)
    }

    pub fn describe(&self) -> Value {
        let state = lock(&self.state);
        json!({
            "stage": state.stage.name(),
            "release": state.release.as_ref().map(|release| json!({
                "version": release.version.to_string(),
                "notes": release.notes,
            })),
            "known": state.forgotten(),
            "problem": state.problem,
            "checked": state.checked,
            "busy": state.release.is_some() && playing(&self.companion),
        })
    }
}

fn now() -> u64 {
    lcu::now().unsigned_abs()
}

fn lock(state: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a restart would get in the way: a game is open, or League is starting one.
fn playing(companion: &Companion) -> bool {
    let starting = match companion.view() {
        View::Draft { .. } | View::Loading { .. } | View::Game(..) => true,
        View::Waiting { phase, .. } => phase == "ReadyCheck" || phase == "GameStart",
        View::Nothing => false,
    };
    let config = shell::load_config();
    starting || shell::is_running(|exe| config.has_game(exe))
}

struct Worker {
    state: Arc<Mutex<State>>,
    companion: Arc<Companion>,
    window: isize,
}

impl Worker {
    fn run(&self, inbox: &Receiver<Wish>) {
        remove_leftovers();
        let started = Instant::now();
        let mut tried = None;
        loop {
            let wish = if shell::load_config().updates {
                let retry = tried.map_or(FIRST_LOOK.saturating_sub(started.elapsed()), |tried| {
                    RETRY.saturating_sub(Instant::elapsed(&tried))
                });
                let wait = self.due().max(retry);
                // The clock stands still while the PC sleeps, so the time is checked each hour.
                match inbox.recv_timeout(wait.min(RETRY)) {
                    Err(RecvTimeoutError::Timeout) if wait > RETRY => continue,
                    wish => wish,
                }
            } else {
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match wish {
                Ok(Wish::Look) => self.look(true),
                // The old exe has moved away by then, so there is nothing left to do here.
                Ok(Wish::Install) if self.install() => return,
                Ok(Wish::Install | Wish::Switched) => {}
                Err(RecvTimeoutError::Timeout) => {
                    tried = Some(Instant::now());
                    // A message would only be in the way during a game.
                    if !playing(&self.companion) {
                        self.look(false);
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Time until the next look. A version that was found before a restart is looked up again.
    fn due(&self) -> Duration {
        let state = lock(&self.state);
        if state.forgotten().is_some() {
            return Duration::ZERO;
        }
        Duration::from_millis(update::wait(now(), state.checked))
    }

    fn set(&self, stage: Stage, problem: Option<&'static str>) {
        let mut state = lock(&self.state);
        state.stage = stage;
        state.problem = problem;
    }

    fn look(&self, asked: bool) {
        {
            let mut state = lock(&self.state);
            state.stage = Stage::Checking;
            if asked {
                state.problem = None;
            }
        }
        let answer = Web::new().ok_or(Failure::Offline).and_then(|web| {
            let path = format!("/repos/{REPOSITORY}/releases?per_page=20");
            web.get(API, &path, LONGEST_LIST)
        });
        let list = answer.and_then(|text| {
            serde_json::from_slice::<Value>(&text)
                .ok()
                .filter(Value::is_array)
                .ok_or(Failure::Wrong)
        });
        let list = match list {
            Ok(list) => list,
            Err(failure) => {
                let mut state = lock(&self.state);
                state.stage = Stage::Idle;
                if asked {
                    state.problem = Some(reason(failure));
                }
                return;
            }
        };
        let release = update::newest(&list, current());
        let tell = {
            let mut state = lock(&self.state);
            state.stage = Stage::Idle;
            state.checked = now();
            // GitHub answers again. Other problems, such as a refused start, stay.
            let answers = [Failure::Offline, Failure::Status(403), Failure::Wrong].map(reason);
            state.problem = state.problem.filter(|problem| !answers.contains(problem));
            state.release = release;
            let version = state.release.as_ref().map(|one| one.version.to_string());
            let tell = version
                .as_ref()
                .is_some_and(|version| *version != state.told);
            state.told = version.unwrap_or_default();
            save_notes(&state);
            tell
        };
        // Somebody who asked is already looking at the answer.
        if tell && !asked {
            self.post(WM_UPDATE, 0);
        }
    }

    /// Whether the new version is in place.
    fn install(&self) -> bool {
        let Some(release) = lock(&self.state).release.clone() else {
            return false;
        };
        if playing(&self.companion) {
            return false;
        }
        self.set(Stage::Downloading, None);
        let result = download(&release).and_then(|file| {
            // The download takes a moment, and a game may have started in the meantime.
            if playing(&self.companion) {
                return Err("A game started. You can update after it.");
            }
            put_in_place(&file)
        });
        match result {
            Ok(()) => {
                self.set(Stage::Restarting, None);
                self.post(WM_COMMAND, tray::ID_RESTART);
                true
            }
            Err(problem) => {
                self.set(Stage::Idle, Some(problem));
                false
            }
        }
    }

    fn post(&self, message: u32, id: usize) {
        // SAFETY: posts plain numbers to our own window.
        unsafe { PostMessageW(self.window as HWND, message, id, 0) };
    }
}

fn reason(failure: Failure) -> &'static str {
    match failure {
        Failure::Offline => "GitHub did not answer. Check your internet connection.",
        Failure::Status(403 | 429) => "GitHub asks to wait. Try again in an hour.",
        Failure::Status(_) | Failure::Wrong => {
            "GitHub gave an answer that does not help. Try again later."
        }
    }
}

/// The new exe, only if it is exactly the file that the release describes.
fn download(release: &Release) -> Result<Vec<u8>, &'static str> {
    let web = Web::new().ok_or(reason(Failure::Offline))?;
    let file = web
        .get(SITE, &release.path(REPOSITORY), release.size.min(LARGEST))
        .map_err(reason)?;
    if file.len() as u64 != release.size || sha256(&file) != Some(release.sha256) {
        return Err("The download was damaged, so nothing was changed. Try again.");
    }
    Ok(file)
}

fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut hash = [0; 32];
    // SAFETY: both sizes belong to their buffers. SHA-256 gives 32 bytes.
    let status = unsafe {
        BCryptHash(
            BCRYPT_SHA256_ALG_HANDLE,
            null(),
            0,
            data.as_ptr(),
            u32::try_from(data.len()).ok()?,
            hash.as_mut_ptr(),
            32,
        )
    };
    (status == 0).then_some(hash)
}

/// The exe itself, or a file beside it.
fn beside(exe: &Path, ending: &str) -> PathBuf {
    let mut name = OsString::from(exe);
    name.push(ending);
    name.into()
}

/// Windows lets a running exe change its name, but not its contents.
fn put_in_place(file: &[u8]) -> Result<(), &'static str> {
    let exe = env::current_exe().map_err(|_| "Pinkpoint cannot find its own file.")?;
    swap(&exe, file).map_err(|error| {
        if error.kind() == io::ErrorKind::PermissionDenied {
            shell::open_url(RELEASES);
            "Pinkpoint may not change files in its own folder. Download the new version from the page that opened."
        } else {
            "The new version could not be saved, so nothing was changed. Is the disk full?"
        }
    })
}

fn swap(exe: &Path, file: &[u8]) -> io::Result<()> {
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    let result = fs::write(&new, file)
        .and_then(|()| fs::rename(exe, &old))
        .and_then(|()| {
            fs::rename(&new, exe).inspect_err(|_| {
                let _ = fs::rename(&old, exe);
            })
        });
    if result.is_err() {
        let _ = fs::remove_file(&new);
    }
    result
}

/// Starts the new version. If Windows refuses that, the old one comes back.
pub fn restart() {
    let Ok(exe) = env::current_exe() else { return };
    let start = |reason| Command::new(&exe).arg(reason).spawn();
    if start(UPDATED).is_err() && fs::rename(beside(&exe, ".old"), &exe).is_ok() {
        let _ = start(REFUSED);
    }
}

/// The old exe stays locked for a moment after it closed.
fn remove_leftovers() {
    let Ok(exe) = env::current_exe() else { return };
    let _ = fs::remove_file(beside(&exe, ".new"));
    let old = beside(&exe, ".old");
    for _ in 0..20 {
        match fs::remove_file(&old) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                thread::sleep(Duration::from_millis(250));
            }
            _ => return,
        }
    }
}

fn notes_path() -> Option<PathBuf> {
    Some(shell::data_folder()?.join("update.json"))
}

fn load_notes() -> Value {
    notes_path()
        .and_then(|path| fs::read(path).ok())
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default()
}

fn save_notes(state: &State) {
    if let Some(path) = notes_path() {
        let _ = fs::create_dir_all(path.parent().unwrap());
        let text = json!({"checked": state.checked, "told": state.told}).to_string();
        let _ = fs::write(path, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_checksum_of_abc() {
        let expected = [
            0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae,
            0x22, 0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61,
            0xf2, 0x00, 0x15, 0xad,
        ];
        assert_eq!(sha256(b"abc"), Some(expected));
    }

    #[test]
    fn swaps_files_and_puts_them_back() {
        let folder = env::temp_dir().join(format!("pinkpoint-swap-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("Pinkpoint.exe");
        fs::write(&exe, "one").unwrap();
        swap(&exe, b"two").unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"two");
        assert_eq!(fs::read(beside(&exe, ".old")).unwrap(), b"one");
        assert!(!beside(&exe, ".new").exists());

        // A folder in the place of the old exe makes the first rename fail.
        fs::remove_file(beside(&exe, ".old")).unwrap();
        fs::create_dir(beside(&exe, ".old")).unwrap();
        assert!(swap(&exe, b"three").is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"two");
        assert!(!beside(&exe, ".new").exists());
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    #[ignore = "asks GitHub"]
    fn reads_the_real_releases() {
        let path = format!("/repos/{REPOSITORY}/releases?per_page=20");
        let text = Web::new()
            .unwrap()
            .get(API, &path, LONGEST_LIST)
            .ok()
            .unwrap();
        let list = serde_json::from_slice(&text).unwrap();
        let release = update::newest(&list, Version::parse("0.0.1").unwrap()).unwrap();
        println!("{} of {} bytes", release.version, release.size);
        assert_eq!(download(&release).unwrap().len() as u64, release.size);
    }
}
