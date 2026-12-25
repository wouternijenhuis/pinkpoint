//! Keeps the program out of the way: one copy at a time, asleep while League runs a game, and it
//! stops when Pinkpoint or Ctrl+C asks.

use serde_json::{Value, json};
use std::cell::Cell;
use std::fs;
use std::path::PathBuf;
use std::ptr::null;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::{
    CTRL_CLOSE_EVENT, CTRL_LOGOFF_EVENT, CTRL_SHUTDOWN_EVENT, SetConsoleCtrlHandler,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, SetEvent,
    WaitForSingleObject,
};
use windows_sys::w;

const GAME: &str = "League of Legends.exe";
/// How often it looks whether a game has started or ended.
const LOOK_EVERY: Duration = Duration::from_secs(5);

/// Riot counts the requests of the last two minutes, in milliseconds.
const LIMIT: u64 = 121_000;

static STOP: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

pub struct Quiet {
    stop: HANDLE,
    status: PathBuf,
    /// When the key was saved that this run uses. Pinkpoint compares it with the file.
    key: u64,
    state: Cell<&'static str>,
    looked: Cell<Option<(Instant, bool)>>,
}

/// Ctrl+C, a closed console window and Windows shutting down all end in a last save.
unsafe extern "system" fn asked(kind: u32) -> i32 {
    // SAFETY: the event stays open until the program ends.
    let told = unsafe { SetEvent(STOP.load(Ordering::SeqCst)) };
    if matches!(
        kind,
        CTRL_CLOSE_EVENT | CTRL_LOGOFF_EVENT | CTRL_SHUTDOWN_EVENT
    ) {
        // Windows ends the program when this returns. It ends by itself after saving, and
        // Windows allows about five seconds.
        std::thread::sleep(Duration::from_secs(10));
    }
    told
}

impl Quiet {
    /// `None` if another copy is counting already. The names are also in Pinkpoint.
    pub fn new(status: PathBuf, key: u64, with: Option<u32>) -> Option<Self> {
        // SAFETY: the names are static. Both handles stay open until the program ends.
        let stop = unsafe {
            let copy = CreateMutexW(null(), 0, w!("Local\\pinkpoint-stats"));
            if copy.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
                return None;
            }
            let stop = CreateEventW(null(), 1, 0, w!("Local\\pinkpoint-stats-stop"));
            if stop.is_null() {
                return None;
            }
            STOP.store(stop, Ordering::SeqCst);
            SetConsoleCtrlHandler(Some(asked), 1);
            if let Some(with) = with {
                std::thread::spawn(move || {
                    let program = OpenProcess(PROCESS_SYNCHRONIZE, 0, with);
                    if !program.is_null() {
                        WaitForSingleObject(program, INFINITE);
                    }
                    SetEvent(STOP.load(Ordering::SeqCst));
                });
            }
            stop
        };
        Some(Self {
            stop,
            status,
            key,
            state: Cell::new(""),
            looked: Cell::new(None),
        })
    }

    /// Sleeps. `false` as soon as somebody asks to stop.
    pub fn sleep(&self, time: Duration) -> bool {
        let time = u32::try_from(time.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the event is open.
        unsafe { WaitForSingleObject(self.stop, time) != WAIT_OBJECT_0 }
    }

    /// How long the requests of the run before this one still count for Riot's limit.
    pub fn rest(&self) -> Duration {
        let last: Value = fs::read(&self.status)
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default();
        let ago = last["at"].as_u64().map_or(LIMIT, |at| now().abs_diff(at));
        // Each key has its own limit.
        if last["key"] == self.key {
            Duration::from_millis(LIMIT.saturating_sub(ago))
        } else {
            Duration::ZERO
        }
    }

    pub fn in_game(&self) -> bool {
        if let Some((at, playing)) = self.looked.get()
            && at.elapsed() < LOOK_EVERY
        {
            return playing;
        }
        let playing = is_running(GAME);
        self.looked.set(Some((Instant::now(), playing)));
        playing
    }

    /// Tells Pinkpoint what is going on. Written only when it changes.
    pub fn tell(&self, state: &'static str) {
        if self.state.replace(state) == state {
            return;
        }
        let text = json!({"state": state, "at": now(), "key": self.key}).to_string();
        // Only a line of text in the window depends on it.
        let _ = fs::write(&self.status, text);
    }
}

fn now() -> u64 {
    milliseconds(SystemTime::now())
}

pub fn milliseconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Reads the public process list. No program is opened.
fn is_running(wanted: &str) -> bool {
    // SAFETY: the snapshot is closed below, and `entry` has its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = false;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more && !found {
            let name = &entry.szExeFile;
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            found = String::from_utf16_lossy(&name[..end]).eq_ignore_ascii_case(wanted);
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rests_after_an_earlier_run_with_the_same_key() {
        let status = std::env::temp_dir().join(format!("pinkpoint-rest-{}", std::process::id()));
        let quiet = |key| Quiet {
            stop: std::ptr::null_mut(),
            status: status.clone(),
            key,
            state: Cell::new(""),
            looked: Cell::new(None),
        };
        assert_eq!(quiet(1).rest(), Duration::ZERO);
        quiet(1).tell("stopped");
        assert!(quiet(1).rest() > Duration::from_secs(100));
        assert_eq!(quiet(2).rest(), Duration::ZERO);
        fs::write(&status, r#"{"state": "stopped", "at": 5, "key": 1}"#).unwrap();
        assert_eq!(quiet(1).rest(), Duration::ZERO);
        fs::remove_file(status).unwrap();
    }

    #[test]
    fn finds_a_running_program() {
        let own = std::env::current_exe().unwrap();
        assert!(is_running(own.file_name().unwrap().to_str().unwrap()));
        assert!(!is_running("no such program.exe"));
    }
}
