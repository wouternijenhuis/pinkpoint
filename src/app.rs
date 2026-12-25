//! Ties everything together: one hidden window, one thread, one message loop.

use crate::companion::{Companion, View, WM_COMPANION};
use crate::overlay::Overlay;
use crate::panel::{self, Content, Icon, Row, WM_PANEL, WM_PLACED};
use crate::updater::{self, Updater, WM_UPDATE};
use crate::{shell, system, tray, window};
use pinkpoint::art::Colour;
use pinkpoint::config::{Config, LEAGUE, Panel, PanelChoice, Shape};
use std::cell::{Cell, RefCell};
use std::env;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, WPARAM,
};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, Sleep};
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey,
};
use windows_sys::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_FOREGROUND,
    GetForegroundWindow, GetMessageW, MSG, PM_REMOVE, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SPI_SETCURSORS, TranslateMessage,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_COMMAND, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONUP, WM_NULL, WM_QUIT, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WNDCLASSW, WS_POPUP,
};
use windows_sys::w;

/// The window of the League client, outside the game itself.
const LEAGUE_CLIENT: &str = "LeagueClientUx.exe";

struct App {
    config: Config,
    overlay: Overlay,
    /// The last program in front that was not the taskbar or Pinkpoint.
    last_app: Option<String>,
    /// Whether that program is in front right now.
    in_front: bool,
    /// The window that `last_app` and `in_front` were worked out from.
    front_window: HWND,
    /// `None` until the main window exists.
    companion: Option<Arc<Companion>>,
    /// The same.
    updater: Option<Arc<Updater>>,
    /// What the panel shows, so that a click means what the user saw.
    view: View,
}

impl App {
    /// Whether a game from the list is in front. Outside those, Windows keeps its own cursors.
    fn game_active(&self) -> bool {
        self.config.enabled
            && self.in_front
            && self
                .last_app
                .as_ref()
                .is_some_and(|app| self.config.has_game(app))
    }

    /// The panels belong to League and are only there while League is in front.
    fn panels(&self) -> Vec<Content> {
        let in_front = |exe: &str| {
            self.in_front
                && self
                    .last_app
                    .as_ref()
                    .is_some_and(|app| app.eq_ignore_ascii_case(exe))
        };
        let rows = |panel: Panel| match (&self.view, panel) {
            (
                View::Draft {
                    champion,
                    pages,
                    note,
                    ..
                },
                Panel::Runes,
            ) if in_front(LEAGUE_CLIENT) => {
                if pages.is_empty() {
                    return vec![
                        Row::Title("Companion is on".into()),
                        Row::Text("Pick a champion to see runes".into()),
                    ];
                }
                let mut rows = vec![Row::Title(format!("Riot's runes for {champion}"))];
                rows.extend(
                    pages
                        .iter()
                        .map(|page| Row::Button(page.title.clone(), page.detail.clone())),
                );
                let hint = "Click a page to use it with its spells";
                rows.push(Row::Text(note.clone().unwrap_or_else(|| hint.into())));
                rows
            }
            (View::Waiting { text, .. }, Panel::Runes) if in_front(LEAGUE_CLIENT) => vec![
                Row::Title("Companion is on".into()),
                Row::Text((*text).into()),
            ],
            (View::Game(game), Panel::Numbers) if in_front(LEAGUE) => {
                lines(&[Icon::Minion, Icon::Fight, Icon::Gold], &game.lines)
            }
            (View::Game(game), Panel::Timers) if in_front(LEAGUE) => {
                lines(&[Icon::Dragon, Icon::Baron], &game.timers)
            }
            _ => Vec::new(),
        };
        self.contents(rows)
    }

    /// Examples, for while the user drags the panels to a new place.
    fn example_panels(&self) -> Vec<Content> {
        self.contents(|panel| match panel {
            Panel::Runes => vec![
                Row::Title("Runes".into()),
                Row::Text("Beside League in champion select".into()),
                Row::Text("Drag to move".into()),
            ],
            Panel::Numbers => {
                let example = ["CS 184  (7.2/min)", "KDA 3/1/5", "Gold 1250"].map(String::from);
                lines(&[Icon::Minion, Icon::Fight, Icon::Gold], &example)
            }
            Panel::Timers => {
                let example = ["Dragon 4:32", "Baron 12:05"].map(String::from);
                lines(&[Icon::Dragon, Icon::Baron], &example)
            }
        })
    }

    fn contents(&self, rows: impl Fn(Panel) -> Vec<Row>) -> Vec<Content> {
        Panel::ALL
            .into_iter()
            .map(|panel| {
                let choice = self.config.panel(panel);
                Content {
                    panel,
                    rows: if choice.shown {
                        rows(panel)
                    } else {
                        Vec::new()
                    },
                    place: choice.place,
                }
            })
            .collect()
    }
}

fn lines(icons: &[Icon], texts: &[String]) -> Vec<Row> {
    icons
        .iter()
        .zip(texts)
        .map(|(&icon, text)| Row::Line(icon, text.clone()))
        .collect()
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    /// A new version is in place and has to be started.
    static RESTART: Cell<bool> = const { Cell::new(false) };
    /// The last tray message was about a new version.
    static TOLD_UPDATE: Cell<bool> = const { Cell::new(false) };
}

/// Explorer sends this message to every window when the taskbar restarts.
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Runs `action` on the app. Keep calls that can send messages to our own windows out of it.
fn with_app<T>(action: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| app.borrow_mut().as_mut().map(action))
}

pub fn run() {
    let refused = env::args().any(|argument| argument == updater::REFUSED);
    let restarted = refused || env::args().any(|argument| argument == updater::UPDATED);
    if !only_copy(if restarted { 10 } else { 0 }) {
        return;
    }
    // Never leave the user with replaced cursors after a crash.
    std::panic::set_hook(Box::new(|_| system::restore()));

    let config = shell::load_config();
    let overlay = Overlay::new(config.shape, config.colour);
    APP.set(Some(App {
        config,
        overlay,
        last_app: None,
        in_front: false,
        front_window: null_mut(),
        companion: None,
        updater: None,
        view: View::Nothing,
    }));

    let window = create_window();
    panel::create(window);
    with_app(|app| {
        let companion = Arc::new(Companion::new(window, app.config.companion));
        app.updater = Some(Arc::new(Updater::new(window, companion.clone())));
        app.companion = Some(companion);
    });
    tray::add(window);
    shell::refresh_start_entry();
    apply_system_cursors();
    foreground_changed();
    // SAFETY: the callback is a plain function and runs on this thread's message loop.
    unsafe {
        RegisterHotKey(
            window,
            1,
            MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
            u32::from(b'P'),
        );
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(on_foreground),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
    }

    if refused {
        with_app(|app| app.updater.as_ref().map(|updater| updater.refused()));
    }
    if restarted {
        show_update(window);
    }

    message_loop();
    system::restore();
    if RESTART.get() {
        updater::restart();
    }
}

/// Whether no other copy is running. After an update, the old version gets a moment to close.
fn only_copy(seconds: u64) -> bool {
    let start = Instant::now();
    loop {
        // SAFETY: the mutex is meant to live until the process ends, unless there is another one.
        unsafe {
            let mutex = CreateMutexW(null(), 0, w!("Local\\Pinkpoint"));
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true;
            }
            if start.elapsed() >= Duration::from_secs(seconds) {
                return false;
            }
            CloseHandle(mutex);
            Sleep(50);
        }
    }
}

fn create_window() -> HWND {
    // A normal hidden window, because message-only windows miss broadcasts.
    // SAFETY: names are static and `window_proc` has the right signature.
    unsafe {
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Relaxed,
        );
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: w!("Pinkpoint"),
            ..Default::default()
        });
        CreateWindowExW(
            0,
            w!("Pinkpoint"),
            w!("Pinkpoint"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        )
    }
}

/// Sleeps until something happens. Only while a game overlay is active, it wakes once per frame.
fn message_loop() {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is valid for every call.
        unsafe {
            if with_app(|app| app.game_active()) == Some(true) {
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    if message.message == WM_QUIT {
                        return;
                    }
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
                // A closing game does not always cause a foreground event.
                if with_app(|app| app.front_window) != Some(GetForegroundWindow()) {
                    foreground_changed();
                }
                with_app(|app| {
                    if app.game_active() {
                        app.overlay.follow();
                    }
                });
                // Waits for the next screen refresh. Sleeps instead if there is nothing to wait
                // for, such as when the screen is off.
                let start = Instant::now();
                if DwmFlush() < 0 || start.elapsed() < Duration::from_millis(1) {
                    Sleep(8);
                }
            } else {
                with_app(|app| app.overlay.hide());
                if GetMessageW(&mut message, null_mut(), 0, 0) <= 0 {
                    return;
                }
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

fn apply_system_cursors() {
    match with_app(|app| (app.game_active(), app.config.colour)) {
        Some((true, colour)) => system::apply(colour),
        Some((false, _)) => {
            with_app(|app| app.overlay.hide());
            system::restore();
        }
        None => {}
    }
}

fn foreground_changed() {
    // SAFETY: takes no parameters.
    let front_window = unsafe { GetForegroundWindow() };
    let exe = shell::exe_of(front_window);
    let changed = with_app(|app| {
        let was_active = app.game_active();
        app.front_window = front_window;
        match exe {
            Some(exe) if !is_shell(&exe) => {
                app.last_app = Some(exe);
                app.in_front = true;
            }
            _ => app.in_front = false,
        }
        app.game_active() != was_active
    });
    if changed == Some(true) {
        apply_system_cursors();
    }
    update_panels();
}

fn update_panels() {
    if let Some((contents, front_window)) = with_app(|app| (app.panels(), app.front_window)) {
        panel::show(contents, front_window);
    }
}

fn move_panels() {
    // SAFETY: takes no parameters.
    let front_window = unsafe { GetForegroundWindow() };
    if let Some(contents) = with_app(|app| app.example_panels()) {
        panel::start_moving(contents, front_window);
    }
}

fn save_runes(button: usize) {
    with_app(|app| {
        if let (View::Draft { id, pages, .. }, Some(companion)) = (&app.view, &app.companion)
            && let Some(page) = pages.get(button)
        {
            companion.save_runes(*id, page.clone());
        }
    });
}

/// Parts of Windows that come to the front on the way to our menu are never "the last app".
fn is_shell(exe: &str) -> bool {
    [
        "explorer.exe",
        "pinkpoint.exe",
        "SearchApp.exe",
        "SearchHost.exe",
        "ShellExperienceHost.exe",
        "ShellHost.exe",
        "StartMenuExperienceHost.exe",
    ]
    .iter()
    .any(|name| name.eq_ignore_ascii_case(exe))
}

unsafe extern "system" fn on_foreground(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    foreground_changed();
    // This runs inside GetMessageW, which keeps waiting afterwards. An empty message makes the
    // loop check whether the overlay is needed.
    // SAFETY: without a window, the message goes to this thread.
    unsafe { PostMessageW(null_mut(), WM_NULL, 0, 0) };
}

fn change_config(change: impl FnOnce(&mut Config)) {
    let config = with_app(|app| {
        change(&mut app.config);
        app.overlay.set_style(app.config.shape, app.config.colour);
        app.config.clone()
    });
    if let Some(config) = config {
        shell::save_config(&config);
    }
    apply_system_cursors();
}

fn command(window: HWND, id: usize) {
    match id {
        tray::ID_ENABLED => change_config(|config| config.enabled = !config.enabled),
        tray::ID_GAME => {
            if let Some(app) = with_app(|app| app.last_app.clone()).flatten() {
                change_config(|config| config.toggle_game(&app));
            }
        }
        tray::ID_AUTOSTART => shell::set_starts_with_windows(!shell::starts_with_windows()),
        tray::ID_COMPANION => {
            change_config(|config| config.companion = !config.companion);
            with_app(|app| {
                if let Some(companion) = &app.companion {
                    companion.enable(app.config.companion);
                }
                app.view = View::Nothing;
            });
            update_panels();
            if with_app(|app| app.config.companion) == Some(true) {
                TOLD_UPDATE.set(false);
                tray::notify(
                    window,
                    "League companion is on",
                    "Runes appear beside the League client in champion select. \
                     Your numbers appear during a game.",
                );
            }
        }
        tray::ID_OPEN => open_window(window),
        tray::ID_UPDATE => show_update(window),
        tray::ID_UPDATES => {
            change_config(|config| config.updates = !config.updates);
            with_app(|app| app.updater.as_ref().map(|updater| updater.switched()));
        }
        tray::ID_LOLALYTICS => {
            if let Some(url) = with_app(|app| app.view.url().map(str::to_owned)).flatten() {
                shell::open_url(&url);
            }
        }
        tray::ID_MOVE_PANELS => move_panels(),
        tray::ID_PANELS_STAY => {
            if panel::stop_moving() {
                update_panels();
            }
        }
        tray::ID_PANELS_BACK => {
            change_config(|config| config.panels.iter_mut().for_each(|one| one.place = None));
            if panel::stop_moving() {
                move_panels();
            } else {
                update_panels();
            }
        }
        tray::ID_EXIT | tray::ID_RESTART => {
            RESTART.set(id == tray::ID_RESTART);
            // SAFETY: `window` is our own.
            unsafe { DestroyWindow(window) };
        }
        _ => {
            let colour = Colour::ALL.get(id.wrapping_sub(tray::ID_COLOUR));
            let shape = Shape::ALL.get(id.wrapping_sub(tray::ID_SHAPE));
            let panel = id.wrapping_sub(tray::ID_PANEL);
            if panel < Panel::ALL.len() {
                change_config(|config| {
                    let PanelChoice { shown, .. } = &mut config.panels[panel];
                    *shown = !*shown;
                });
                if panel::stop_moving() {
                    move_panels();
                } else {
                    update_panels();
                }
            } else if let Some(&colour) = colour {
                change_config(|config| config.colour = colour);
            } else if let Some(&shape) = shape {
                change_config(|config| config.shape = shape);
            }
        }
    }
}

fn open_window(window: HWND) {
    if let Some((Some(companion), Some(updater))) =
        with_app(|app| (app.companion.clone(), app.updater.clone()))
    {
        window::open(companion, updater, window);
    }
}

fn show_update(window: HWND) {
    with_app(|app| app.updater.as_ref().map(|updater| updater.show()));
    open_window(window);
}

fn newer_version() -> Option<String> {
    with_app(|app| app.updater.as_ref()?.found()).flatten()
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        tray::WM_TRAY if lparam as u32 == WM_LBUTTONUP => open_window(window),
        tray::WM_TRAY if lparam as u32 == WM_RBUTTONUP => {
            if let Some((config, last_app, matchup)) = with_app(|app| {
                let matchup = app.view.url().is_some();
                (app.config.clone(), app.last_app.clone(), matchup)
            }) {
                let newer = newer_version();
                tray::show_menu(
                    window,
                    &config,
                    last_app.as_deref(),
                    matchup,
                    newer.as_deref(),
                );
            }
        }
        // A click on the message about a new version.
        tray::WM_TRAY if lparam as u32 == NIN_BALLOONUSERCLICK && TOLD_UPDATE.get() => {
            show_update(window);
        }
        WM_UPDATE => {
            if let Some(version) = newer_version() {
                TOLD_UPDATE.set(true);
                let title = format!("Pinkpoint {version} is ready");
                tray::notify(
                    window,
                    &title,
                    "Click here to see what is new and to update.",
                );
            }
        }
        WM_COMPANION => {
            with_app(|app| {
                if let Some(companion) = &app.companion {
                    app.view = companion.view();
                }
            });
            update_panels();
        }
        WM_PANEL => save_runes(wparam),
        WM_PLACED => change_config(|config| {
            let place = ((lparam & 0xffff) as i32, (lparam >> 16 & 0xffff) as i32);
            config.panels[wparam].place = Some(place);
        }),
        // The hook skips our own windows, and the panel must not cover this one.
        window::WM_IN_FRONT => foreground_changed(),
        WM_COMMAND => command(window, wparam & 0xffff),
        WM_HOTKEY => command(window, tray::ID_ENABLED),
        // Windows reloads its own cursors after these, so put ours back.
        WM_DISPLAYCHANGE => apply_system_cursors(),
        WM_SETTINGCHANGE if wparam == SPI_SETCURSORS as usize => apply_system_cursors(),
        WM_ENDSESSION if wparam != 0 => system::restore(),
        WM_DESTROY => {
            tray::remove(window);
            // SAFETY: ends the message loop.
            unsafe { PostQuitMessage(0) };
        }
        _ if message == TASKBAR_CREATED.load(Ordering::Relaxed) => tray::add(window),
        // SAFETY: passes the parameters on unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}
