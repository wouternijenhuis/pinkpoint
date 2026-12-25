//! Small text panels beside the League client and on top of the game.

use crate::shell::wide;
use pinkpoint::art::SIZE;
use pinkpoint::config::Panel as Kind;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CLEARTYPE_QUALITY, CreateFontW,
    CreateSolidBrush, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetMonitorInfoW, HALFTONE,
    InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT, SRCCOPY,
    SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetWindowRect, HTCAPTION, HWND_TOPMOST, IDC_HAND,
    IsIconic, IsWindowVisible, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW,
    SW_HIDE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP, WM_ERASEBKGND, WM_EXITSIZEMOVE,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::w;

/// Tells the main window which button was clicked, in `wparam`.
pub const WM_PANEL: u32 = WM_APP + 3;
/// Tells the main window where a panel was dropped: its number in `wparam`, and both parts of its
/// place in `lparam`.
pub const WM_PLACED: u32 = WM_APP + 5;

const PADDING: i32 = 10;
const GAP: i32 = 12;
const STYLE: u32 = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;

// Colours are 0x00BBGGRR.
const BACKGROUND: u32 = 0x00_1c_11_15;
const BUTTON: u32 = 0x00_3a_28_30;
const PINK: u32 = 0x00_ae_5f_ff;
const WHITE: u32 = 0x00_f8_f1_f6;
const GREY: u32 = 0x00_c0_ab_b6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Minion,
    Fight,
    Gold,
    Dragon,
    Baron,
}

/// How much of each pixel the picture covers.
type Mask = [u8; SIZE * SIZE];

impl Icon {
    fn mask(self) -> &'static Mask {
        macro_rules! mask {
            ($name:literal) => {
                include_bytes!(concat!(env!("OUT_DIR"), "/icon_", $name, ".bin"))
            };
        }
        match self {
            Self::Minion => mask!("minion"),
            Self::Fight => mask!("fight"),
            Self::Gold => mask!("gold"),
            Self::Dragon => mask!("dragon"),
            Self::Baron => mask!("baron"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Title(String),
    Text(String),
    Line(Icon, String),
    /// A title with a smaller line below it.
    Button(String, String),
}

impl Row {
    fn height(&self) -> i32 {
        match self {
            Self::Title(_) => 28,
            Self::Text(_) => 24,
            Self::Line(..) => 28,
            Self::Button(..) => 56,
        }
    }
}

/// What one panel shows.
pub struct Content {
    pub panel: Kind,
    /// Empty to hide it.
    pub rows: Vec<Row>,
    /// Where the user put it, in thousandths of the free space.
    pub place: Option<(i32, i32)>,
}

struct Panel {
    window: HWND,
    rows: Vec<Row>,
    /// Pixels per 96, as last laid out.
    dpi: i32,
}

struct Panels {
    owner: HWND,
    /// In the order of `Kind::ALL`.
    all: [Panel; 3],
    /// The user is dragging the panels to a new place.
    moving: bool,
}

thread_local! {
    static PANELS: RefCell<Option<Panels>> = const { RefCell::new(None) };
}

/// Runs `action` on the panel that belongs to a window.
fn with_panel<T>(window: HWND, action: impl FnOnce(&mut Panel) -> T) -> Option<T> {
    PANELS.with_borrow_mut(|panels| {
        let panels = panels.as_mut()?;
        let panel = panels.all.iter_mut().find(|one| one.window == window)?;
        Some(action(panel))
    })
}

fn moving() -> bool {
    PANELS.with_borrow(|panels| panels.as_ref().is_some_and(|panels| panels.moving))
}

/// Creates the hidden panels. Clicks are posted to `owner`.
pub fn create(owner: HWND) {
    // SAFETY: names are static and `window_proc` has the right signature.
    let all = unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: w!("PinkpointPanel"),
            ..Default::default()
        });
        Kind::ALL.map(|_| {
            let window = CreateWindowExW(
                STYLE,
                w!("PinkpointPanel"),
                w!("Pinkpoint panel"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            SetLayeredWindowAttributes(window, 0, 240, LWA_ALPHA);
            Panel {
                window,
                rows: Vec::new(),
                dpi: 96,
            }
        })
    };
    PANELS.set(Some(Panels {
        owner,
        all,
        moving: false,
    }));
}

/// Where a panel may go: the screen for the runes, the game's own window for the others.
fn room(kind: Kind, anchor: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: both structures are valid.
    unsafe {
        GetMonitorInfoW(
            MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        if moving() {
            return Some(monitor.rcMonitor);
        }
        if IsIconic(anchor) != 0 || GetWindowRect(anchor, &mut area) == 0 {
            return None;
        }
    }
    Some(if kind == Kind::Runes {
        monitor.rcWork
    } else {
        area
    })
}

/// Left and top of a panel that the user has put somewhere.
fn placed(room: &RECT, size: (i32, i32), place: (i32, i32)) -> (i32, i32) {
    let free = |from: i32, to: i32, size: i32| (to - from - size).max(0);
    (
        room.left + free(room.left, room.right, size.0) * place.0 / 1000,
        room.top + free(room.top, room.bottom, size.1) * place.1 / 1000,
    )
}

/// The opposite of `placed`.
fn place_of(room: &RECT, area: &RECT) -> (i32, i32) {
    let part = |from: i32, to: i32, start: i32, end: i32| {
        let free = (to - from - (end - start)).max(1);
        ((start - from) * 1000 / free).clamp(0, 1000)
    };
    (
        part(room.left, room.right, area.left, area.right),
        part(room.top, room.bottom, area.top, area.bottom),
    )
}

/// Shows or hides every panel. `anchor` is the window of League or the game.
pub fn show(contents: Vec<Content>, anchor: HWND) {
    if !moving() {
        for content in contents {
            show_one(content, anchor);
        }
    }
}

/// Lets the user drag the panels. Every panel in `contents` is shown with an example.
pub fn start_moving(contents: Vec<Content>, anchor: HWND) {
    PANELS.with_borrow_mut(|panels| {
        if let Some(panels) = panels {
            panels.moving = true;
        }
    });
    for content in contents {
        show_one(content, anchor);
    }
}

/// Returns whether the panels were being moved.
pub fn stop_moving() -> bool {
    PANELS.with_borrow_mut(|panels| {
        panels
            .as_mut()
            .is_some_and(|panels| std::mem::take(&mut panels.moving))
    })
}

fn show_one(content: Content, anchor: HWND) {
    let Content { panel, rows, place } = content;
    // The window calls below can call `window_proc`, so the panels must not stay borrowed.
    let Some(window) = PANELS.with_borrow(|panels| {
        let panels = panels.as_ref()?;
        Some(panels.all[panel as usize].window)
    }) else {
        return;
    };
    let Some(room) = room(panel, anchor).filter(|_| !rows.is_empty()) else {
        // SAFETY: `window` is our own.
        unsafe { ShowWindow(window, SW_HIDE) };
        return;
    };
    // SAFETY: the structures are valid and `window` is our own.
    unsafe {
        // Once visible it keeps its place in the stack, so it never covers the pink cursor.
        let order = if IsWindowVisible(window) != 0 {
            SWP_NOZORDER
        } else {
            0
        };
        // Without buttons, the mouse goes straight through to the game.
        let buttons = rows.iter().any(|row| matches!(row, Row::Button(..)));
        let through = if buttons || moving() {
            0
        } else {
            WS_EX_TRANSPARENT
        };
        SetWindowLongPtrW(window, GWL_EXSTYLE, (STYLE | through) as isize);

        // The scale is only known once the window is on the right screen.
        SetWindowPos(
            window,
            HWND_TOPMOST,
            room.left,
            room.top,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | order,
        );
        let dpi = GetDpiForWindow(window) as i32;
        let scaled = |value: i32| value * dpi / 96;
        let width = scaled(match panel {
            Kind::Runes if buttons => 440,
            Kind::Runes => 280,
            Kind::Numbers => 190,
            Kind::Timers => 150,
        });
        let height = scaled(2 * PADDING + rows.iter().map(Row::height).sum::<i32>());
        let gap = scaled(GAP);
        let (x, y) = match (panel, place) {
            (_, Some(place)) => placed(&room, (width, height), place),
            (Kind::Runes, None) if !moving() => {
                let mut area = RECT::default();
                GetWindowRect(anchor, &mut area);
                if area.right + gap + width <= room.right {
                    (area.right + gap, area.top.max(room.top))
                } else if area.left - gap - width >= room.left {
                    (area.left - gap - width, area.top.max(room.top))
                } else {
                    (area.right - gap - width, area.top + scaled(80))
                }
            }
            (Kind::Runes, None) => (room.right - gap - width, room.top + scaled(80)),
            (Kind::Numbers, None) => (room.left + gap, room.top + (room.bottom - room.top) / 4),
            // Below the numbers, which have three lines.
            (Kind::Timers, None) => (
                room.left + gap,
                room.top + (room.bottom - room.top) / 4 + scaled(2 * PADDING + 3 * 28 + 8),
            ),
        };
        with_panel(window, |panel| {
            panel.rows = rows;
            panel.dpi = dpi;
        });
        SetWindowPos(
            window,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | order,
        );
        InvalidateRect(window, null(), 0);
    }
}

/// Mixes the panel's background with `colour` where the picture is.
fn icon_pixels(icon: Icon, colour: u32) -> Vec<u32> {
    let [r, g, b, _] = colour.to_le_bytes().map(u32::from);
    let [back_r, back_g, back_b, _] = BACKGROUND.to_le_bytes().map(u32::from);
    icon.mask()
        .iter()
        .map(|&part| {
            let part = u32::from(part);
            let mix = |over: u32, under: u32| (over * part + under * (255 - part)) / 255;
            mix(r, back_r) << 16 | mix(g, back_g) << 8 | mix(b, back_b)
        })
        .collect()
}

fn paint(window: HWND) {
    let content = with_panel(window, |panel| (panel.rows.clone(), panel.dpi));
    let (rows, dpi) = content.unwrap_or((Vec::new(), 96));
    let scaled = |value: i32| value * dpi / 96;
    // SAFETY: every object is released here, after the original ones are selected again.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let dc = BeginPaint(window, &mut paint);
        let mut client = RECT::default();
        GetWindowRect(window, &mut client);
        let (width, height) = (client.right - client.left, client.bottom - client.top);
        let fill = |left, top, right, bottom, colour| {
            let brush = CreateSolidBrush(colour);
            let area = RECT {
                left,
                top,
                right,
                bottom,
            };
            FillRect(dc, &area, brush);
            DeleteObject(brush);
        };
        fill(0, 0, width, height, BACKGROUND);
        fill(0, 0, scaled(3), height, PINK);
        SetBkMode(dc, TRANSPARENT as i32);
        let font = |size: i32, weight: u32| {
            CreateFontW(
                -scaled(size),
                0,
                0,
                0,
                weight as i32,
                0,
                0,
                0,
                0,
                0,
                0,
                CLEARTYPE_QUALITY as u32,
                0,
                w!("Segoe UI"),
            )
        };
        let (bold, normal) = (font(15, FW_SEMIBOLD), font(14, FW_NORMAL));
        let original = SelectObject(dc, normal);
        let text = |text: &str, font, colour, left: i32, top: i32, bottom: i32| {
            SelectObject(dc, font);
            SetTextColor(dc, colour);
            let mut area = RECT {
                left: scaled(left),
                top,
                right: width - scaled(PADDING + 4),
                bottom,
            };
            DrawTextW(
                dc,
                wide(text).as_ptr(),
                -1,
                &mut area,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );
        };
        let left = PADDING + 6;
        let mut row_top = PADDING;
        for row in &rows {
            let (top, bottom) = (scaled(row_top), scaled(row_top + row.height()));
            match row {
                Row::Title(title) => text(title, bold, PINK, left, top, bottom),
                Row::Text(line) => text(line, normal, WHITE, left, top, bottom),
                Row::Line(icon, line) => {
                    let size = scaled(18);
                    let info = BITMAPINFO {
                        bmiHeader: BITMAPINFOHEADER {
                            biSize: size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: SIZE as i32,
                            // Negative means that rows run from top to bottom.
                            biHeight: -(SIZE as i32),
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: BI_RGB,
                            ..Default::default()
                        },
                        ..Default::default()
                    };
                    SetStretchBltMode(dc, HALFTONE);
                    StretchDIBits(
                        dc,
                        scaled(left),
                        top + (bottom - top - size) / 2,
                        size,
                        size,
                        0,
                        0,
                        SIZE as i32,
                        SIZE as i32,
                        icon_pixels(*icon, GREY).as_ptr().cast(),
                        &info,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                    text(line, bold, WHITE, left + 28, top, bottom);
                }
                Row::Button(title, detail) => {
                    let edge = scaled(2);
                    fill(
                        scaled(PADDING),
                        top + edge,
                        width - scaled(PADDING),
                        bottom - edge,
                        BUTTON,
                    );
                    let middle = top + (bottom - top) / 2;
                    text(title, bold, WHITE, left, top + edge, middle);
                    text(detail, normal, GREY, left, middle, bottom - edge);
                }
            }
            row_top += row.height();
        }
        SelectObject(dc, original);
        for font in [bold, normal] {
            DeleteObject(font);
        }
        EndPaint(window, &paint);
    }
}

/// Posts the number of the button at `y`, counted from the first button.
fn click(window: HWND, y: i32) {
    let hit = with_panel(window, |panel| {
        let y = y * 96 / panel.dpi;
        let (mut top, mut button) = (PADDING, 0);
        for row in &panel.rows {
            let bottom = top + row.height();
            if let Row::Button(..) = row {
                if (top..bottom).contains(&y) {
                    return Some(button);
                }
                button += 1;
            }
            top = bottom;
        }
        None
    });
    if let Some(button) = hit.flatten() {
        post(WM_PANEL, button, 0);
    }
}

fn post(message: u32, wparam: WPARAM, lparam: LPARAM) {
    let owner = PANELS.with_borrow(|panels| panels.as_ref().map(|panels| panels.owner));
    if let Some(owner) = owner {
        // SAFETY: posts plain numbers to our own window.
        unsafe { PostMessageW(owner, message, wparam, lparam) };
    }
}

/// Tells the main window where the user has dropped a panel.
fn dropped(window: HWND) {
    let index = PANELS.with_borrow(|panels| {
        let panels = panels.as_ref()?;
        panels.all.iter().position(|panel| panel.window == window)
    });
    let mut area = RECT::default();
    // SAFETY: `area` is valid and `window` is our own.
    unsafe { GetWindowRect(window, &mut area) };
    if let (Some(index), Some(room)) = (index, room(Kind::Runes, window)) {
        let (x, y) = place_of(&room, &area);
        post(WM_PLACED, index, (y << 16 | x) as LPARAM);
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        // The League client keeps the keyboard.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_NCHITTEST if moving() => return HTCAPTION as LRESULT,
        WM_EXITSIZEMOVE => dropped(window),
        WM_LBUTTONUP => click(window, i32::from((lparam >> 16) as i16)),
        // SAFETY: passes the parameters on unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, GetDC, GetPixel, ReleaseDC,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetDesktopWindow, MSG, PM_REMOVE, PeekMessageW,
    };

    #[test]
    fn places_survive_another_resolution() {
        let screen = |width: i32, height: i32| RECT {
            left: 100,
            top: 50,
            right: 100 + width,
            bottom: 50 + height,
        };
        for place in [(0, 0), (1000, 1000), (250, 730)] {
            for room in [screen(1920, 1080), screen(3440, 1440), screen(1280, 720)] {
                let (left, top) = placed(&room, (200, 90), place);
                let area = RECT {
                    left,
                    top,
                    right: left + 200,
                    bottom: top + 90,
                };
                assert!(area.right <= room.right && area.bottom <= room.bottom);
                let back = place_of(&room, &area);
                assert!((back.0 - place.0).abs() <= 2 && (back.1 - place.1).abs() <= 2);
            }
        }
        // Larger than the screen.
        assert_eq!(placed(&screen(100, 50), (200, 90), (500, 500)), (100, 50));
    }

    /// Draws the panel into `target/panel` as a `.ppm` picture and returns its size.
    fn picture(name: &str, panel: Kind, rows: Vec<Row>) -> (i32, i32) {
        let content = Content {
            panel,
            rows,
            place: None,
        };
        show(vec![content], unsafe { GetDesktopWindow() });
        let window =
            PANELS.with_borrow(|panels| panels.as_ref().unwrap().all[panel as usize].window);
        unsafe {
            let mut area = RECT::default();
            GetWindowRect(window, &mut area);
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let original = SelectObject(dc, bitmap);
            // The app always handles messages, and a new window only shows its content then.
            let mut message = MSG::default();
            for _ in 0..10 {
                while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            BitBlt(
                dc, 0, 0, width, height, screen, area.left, area.top, SRCCOPY,
            );
            let mut file = format!("P6 {width} {height} 255\n").into_bytes();
            for y in 0..height {
                for x in 0..width {
                    file.extend(&GetPixel(dc, x, y).to_le_bytes()[..3]);
                }
            }
            let edge = GetPixel(dc, 1, height / 2);
            assert!(edge & 0xff > 200, "{name} has no pink edge: {edge:06x}");
            SelectObject(dc, original);
            DeleteObject(bitmap);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            std::fs::create_dir_all("target/panel").unwrap();
            std::fs::write(format!("target/panel/{name}.ppm"), file).unwrap();
            (width, height)
        }
    }

    #[test]
    #[ignore = "briefly shows three panels on the desktop"]
    fn draws_every_panel() {
        create(null_mut());
        let button = |title: &str| {
            Row::Button(
                title.into(),
                "Manaflow Band, Transcendence, Scorch, Biscuit Delivery, Cosmic Insight".into(),
            )
        };
        let runes = picture(
            "runes",
            Kind::Runes,
            vec![
                Row::Title("Riot's runes for Malphite".into()),
                button("Grasp of the Undying + Sorcery"),
                button("Arcane Comet + Inspiration"),
                Row::Text("Click a page to use it".into()),
            ],
        );
        let numbers = picture(
            "numbers",
            Kind::Numbers,
            vec![
                Row::Line(Icon::Minion, "CS 184  (7.2/min)".into()),
                Row::Line(Icon::Fight, "KDA 13/11/15".into()),
                Row::Line(Icon::Gold, "Gold 1250".into()),
            ],
        );
        let timers = picture(
            "timers",
            Kind::Timers,
            vec![
                Row::Line(Icon::Dragon, "Dragon 4:32".into()),
                Row::Line(Icon::Baron, "Baron is up".into()),
            ],
        );
        assert!(runes.0 > numbers.0 && numbers.0 > timers.0 && timers.1 > 0);
        for panel in Kind::ALL {
            let content = Content {
                panel,
                rows: Vec::new(),
                place: None,
            };
            show(vec![content], null_mut());
        }
    }
}
