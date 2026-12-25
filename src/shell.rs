//! Small helpers around Windows: text, processes, start-up entry and the settings file.

use pinkpoint::config::Config;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{env, fs};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, RegisterHotKey, UnregisterHotKey,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, SW_SHOWNORMAL};
use windows_sys::w;

/// Text as Windows wants it: UTF-16 with a closing zero.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// The first program in the public process list that `wanted` accepts, by number and file name.
/// The programs themselves are never opened.
fn find_program(mut wanted: impl FnMut(u32, &str) -> bool) -> Option<String> {
    // SAFETY: the snapshot is closed below, and `entry` has its size set.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return None;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut found = None;
        let mut more = Process32FirstW(snapshot, &mut entry) != 0;
        while more {
            let name = &entry.szExeFile;
            let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
            let name = String::from_utf16_lossy(&name[..end]);
            if wanted(entry.th32ProcessID, &name) {
                found = Some(name);
                break;
            }
            more = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
        found
    }
}

/// File name of the program that owns a window.
pub fn exe_of(window: HWND) -> Option<String> {
    let mut id = 0;
    // SAFETY: `id` outlives the call.
    unsafe { GetWindowThreadProcessId(window, &mut id) };
    (id != 0).then(|| find_program(|program, _| program == id))?
}

pub fn is_running(wanted: impl Fn(&str) -> bool) -> bool {
    find_program(|_, exe| wanted(exe)).is_some()
}

/// Opens a web page in the user's own browser.
pub fn open_url(url: &str) {
    // SAFETY: the address ends with a zero and outlives the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            wide(url).as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

/// Shows a file in its folder.
pub fn show_file(file: &Path) {
    let choice = wide(&format!("/select,\"{}\"", file.display()));
    // SAFETY: both texts end with a zero and outlive the call.
    unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            w!("explorer.exe"),
            choice.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

const RUN_KEY: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: *const u16 = w!("Pinkpoint");

pub fn starts_with_windows() -> bool {
    // SAFETY: asks only whether the value exists.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            RRF_RT_REG_SZ,
            null_mut(),
            null_mut(),
            null_mut(),
        ) == 0
    }
}

pub fn set_starts_with_windows(on: bool) {
    // SAFETY: `command` outlives the call and its size is given in bytes.
    unsafe {
        if !on {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE);
        } else if let Ok(exe) = env::current_exe() {
            let command = wide(&format!("\"{}\"", exe.display()));
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                RUN_VALUE,
                REG_SZ,
                command.as_ptr().cast(),
                (command.len() * 2) as u32,
            );
        }
    }
}

/// Points the start-up entry at this exe again, in case the user moved it.
pub fn refresh_start_entry() {
    if starts_with_windows() {
        set_starts_with_windows(true);
    }
}

/// Whether Pinkpoint has its own hotkeys right now.
pub static HOTKEYS_HELD: AtomicBool = AtomicBool::new(false);

/// Whether another program uses Ctrl+Alt+`key`. Pinkpoint itself holds its keys only while a game is
/// in front.
pub fn is_hotkey_taken(key: char) -> bool {
    const TRIAL: i32 = 9;
    if HOTKEYS_HELD.load(Ordering::Relaxed) {
        return false;
    }
    // SAFETY: without a window, the key belongs to this thread, which gives it back at once.
    unsafe {
        let free = RegisterHotKey(null_mut(), TRIAL, MOD_CONTROL | MOD_ALT, key as u32) != 0;
        if free {
            UnregisterHotKey(null_mut(), TRIAL);
        }
        !free
    }
}

/// Where larger files go: matches, pictures and the window's own storage.
pub fn data_folder() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Pinkpoint"))
}

fn config_path() -> Option<PathBuf> {
    Some(PathBuf::from(env::var_os("APPDATA")?).join("Pinkpoint\\config.txt"))
}

pub fn load_config() -> Config {
    config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .map_or_else(Config::default, |text| Config::parse(&text))
}

/// A setting that cannot be saved still works until the app closes.
pub fn save_config(config: &Config) {
    if let Some(path) = config_path() {
        let _ = fs::create_dir_all(path.parent().unwrap());
        let _ = fs::write(path, config.to_text());
    }
}
