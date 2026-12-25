//! The icon in the notification area and its menu.

use crate::shell;
use pinkpoint::art::Colour;
use pinkpoint::config::{Config, Shape};
use std::ptr::null;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetSystemMetrics, IMAGE_ICON,
    LR_SHARED, LoadImageW, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, PostMessageW,
    SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, SetMenuDefaultItem, TPM_RIGHTBUTTON,
    TrackPopupMenu, WM_APP, WM_NULL,
};

pub const WM_TRAY: u32 = WM_APP + 1;

pub const ID_ENABLED: usize = 1;
pub const ID_GAME: usize = 2;
pub const ID_AUTOSTART: usize = 3;
pub const ID_EXIT: usize = 4;
pub const ID_COMPANION: usize = 5;
pub const ID_LOLALYTICS: usize = 6;
pub const ID_OPEN: usize = 7;
pub const ID_UPDATE: usize = 9;
pub const ID_COLOUR: usize = 10;
pub const ID_SHAPE: usize = 20;
/// From here on, these are only in the window, not in the menu.
pub const ID_PANEL: usize = 30;
pub const ID_MOVE_PANELS: usize = 40;
pub const ID_PANELS_STAY: usize = 41;
pub const ID_PANELS_BACK: usize = 42;
pub const ID_UPDATES: usize = 43;
pub const ID_RESTART: usize = 44;
pub const ID_COUNTING: usize = 45;
/// Plus the number of the panel times the number of sizes, plus the size.
pub const ID_SIZE: usize = 100;
/// The same, for how solid it is.
pub const ID_SOLID: usize = 200;
/// Plus 256 for the second hotkey, plus the letter.
pub const ID_HOTKEY: usize = 1024;

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

pub fn add(window: HWND) {
    let mut data = icon_data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    for (to, from) in data.szTip.iter_mut().zip(shell::wide("Pinkpoint")) {
        *to = from;
    }
    // SAFETY: resource 1 is the app icon from build.rs. `data` outlives the call.
    unsafe {
        data.hIcon = LoadImageW(
            GetModuleHandleW(null()),
            1 as _,
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        Shell_NotifyIconW(NIM_ADD, &data);
    }
}

/// Shows a Windows notification from our icon.
pub fn notify(window: HWND, title: &str, text: &str) {
    let mut data = icon_data(window);
    data.uFlags = NIF_INFO;
    // Both fields start out as zeros, so leaving the last one alone ends the text.
    let copy = |field: &mut [u16], text: &str| {
        let room = field.len() - 1;
        for (to, from) in field[..room].iter_mut().zip(text.encode_utf16()) {
            *to = from;
        }
    };
    copy(&mut data.szInfoTitle, title);
    copy(&mut data.szInfo, text);
    // SAFETY: `data` outlives the call.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

pub fn remove(window: HWND) {
    // SAFETY: `data` outlives the call.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &icon_data(window)) };
}

/// Shows the menu. The choice arrives later as WM_COMMAND. `matchup` tells whether there is a
/// champion to look up, and `newer` is the version to update to.
pub fn show_menu(
    window: HWND,
    config: &Config,
    last_app: Option<&str>,
    matchup: bool,
    newer: Option<&str>,
) {
    // SAFETY: the menu is destroyed below, and AppendMenuW copies the text.
    unsafe {
        let menu = CreatePopupMenu();
        let item = |id: usize, text: &str, checked: bool| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
            AppendMenuW(menu, flags, id, shell::wide(text).as_ptr());
        };
        let heading = |text: &str| {
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, shell::wide(text).as_ptr());
        };
        let line = || {
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        };

        item(ID_OPEN, "Open Pinkpoint", false);
        SetMenuDefaultItem(menu, ID_OPEN as u32, 0);
        if let Some(version) = newer {
            item(ID_UPDATE, &format!("Update to {version}"), false);
        }
        line();
        item(ID_ENABLED, "Enabled\tCtrl+Alt+P", config.enabled);
        line();
        heading("Colour");
        for (index, colour) in Colour::ALL.into_iter().enumerate() {
            item(ID_COLOUR + index, colour.name(), config.colour == colour);
        }
        line();
        heading("Game overlay");
        for (index, shape) in Shape::ALL.into_iter().enumerate() {
            item(ID_SHAPE + index, shape.name(), config.shape == shape);
        }
        if let Some(app) = last_app {
            // A single & would underline the next letter instead of showing.
            let name = app.replace('&', "&&");
            item(ID_GAME, &format!("Use in {name}"), config.has_game(app));
        }
        line();
        item(ID_COMPANION, "League companion", config.companion);
        if matchup {
            item(ID_LOLALYTICS, "Open matchup on Lolalytics", false);
        }
        line();
        item(
            ID_AUTOSTART,
            "Start with Windows",
            shell::starts_with_windows(),
        );
        item(ID_EXIT, "Exit", false);

        let mut mouse = POINT { x: 0, y: 0 };
        GetCursorPos(&mut mouse);
        // Without these two calls the menu does not close when the user clicks elsewhere.
        SetForegroundWindow(window);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, mouse.x, mouse.y, 0, window, null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
    }
}
