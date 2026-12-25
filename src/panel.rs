//! Small text panels beside the League client and on top of the game.

use crate::picture::Picture;
use crate::shell::wide;
use pinkpoint::art::SIZE;
use pinkpoint::config::Panel as Kind;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE as SIZE_OF_TEXT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CLEARTYPE_QUALITY,
    CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC, GetMonitorInfoW,
    GetTextExtentPoint32W, HALFTONE, HDC, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromWindow, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode,
    SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetWindowRect, HTCAPTION, HWND_TOPMOST, IDC_HAND,
    IsIconic, IsWindowVisible, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW,
    SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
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
/// Where the content starts, after the pink edge.
const LEFT: i32 = PADDING + 6;
/// Width of one level in the skill order.
const CELL: i32 = 20;
/// Width of one item with the space around it.
const ITEM: i32 = 34;
pub const ITEMS_PER_ROW: i32 = 7;
/// The most lines of one note.
const LINES: usize = 8;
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
pub struct Item {
    /// `None` if League did not send it.
    pub picture: Option<Picture>,
    pub owned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Title(String),
    Text(String),
    /// The heading of a group.
    Label(String),
    /// Becomes as many lines of text as it needs.
    Note(String),
    /// A picture and a value, with more about it at the other side.
    Line(Icon, String, String),
    /// At most `ITEMS_PER_ROW`.
    Items(Vec<Item>),
    /// The skill of each level, and the level of the champion.
    Skills(String, i64),
    /// A title with a smaller line below it.
    Button(String, String),
}

impl Row {
    fn height(&self) -> i32 {
        match self {
            Self::Title(_) => 28,
            Self::Text(_) | Self::Note(_) => 24,
            Self::Label(_) => 22,
            Self::Items(_) => ITEM,
            Self::Skills(..) => 42,
            Self::Line(..) => 28,
            Self::Button(..) => 56,
        }
    }

    fn is_button(&self) -> bool {
        matches!(self, Self::Button(..))
    }
}

/// What one panel shows.
pub struct Content {
    pub panel: Kind,
    /// Empty to hide it.
    pub rows: Vec<Row>,
    /// Where the user put it, in thousandths of the free space.
    pub place: Option<(i32, i32)>,
    /// In percent.
    pub size: i32,
    /// In percent. At 100 nothing shines through.
    pub solid: i32,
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
    all: [Panel; Kind::ALL.len()],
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

/// The screen of `anchor`: all of it, the part without the taskbar, and its scale in pixels per 96.
fn screen(anchor: HWND) -> (RECT, RECT, i32) {
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let (mut dpi, mut same) = (96, 96);
    // SAFETY: every structure and number is valid.
    unsafe {
        let screen = MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(screen, &mut monitor);
        GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
    }
    (monitor.rcMonitor, monitor.rcWork, dpi as i32)
}

/// Where a window is. `None` if it is minimised or gone.
fn area_of(window: HWND) -> Option<RECT> {
    let mut area = RECT::default();
    // SAFETY: `area` is valid, and a window that is gone gives an error.
    let there = unsafe { IsIconic(window) == 0 && GetWindowRect(window, &mut area) != 0 };
    there.then_some(area)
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
        show_all(contents, anchor);
    }
}

/// Lets the user drag the panels. Every panel in `contents` is shown with an example.
pub fn start_moving(contents: Vec<Content>, anchor: HWND) {
    PANELS.with_borrow_mut(|panels| {
        if let Some(panels) = panels {
            panels.moving = true;
        }
    });
    show_all(contents, anchor);
}

/// Returns whether the panels were being moved.
pub fn stop_moving() -> bool {
    PANELS.with_borrow_mut(|panels| {
        panels
            .as_mut()
            .is_some_and(|panels| std::mem::take(&mut panels.moving))
    })
}

/// A panel that is about to be placed. Its measures are for a scale of 96.
struct Block {
    kind: Kind,
    width: i32,
    height: i32,
    /// In percent.
    size: i32,
    place: Option<(i32, i32)>,
}

/// Left, top and scale of the panels in the game. Without a place of their own they stand below each
/// other: at the left side above the chat, or at the right side between the score and the map. There
/// they become smaller if they do not fit.
fn arrange(room: &RECT, dpi: i32, blocks: &[Block]) -> Vec<(i32, i32, i32)> {
    let gap = GAP * dpi / 96;
    let height = room.bottom - room.top;
    let from_top = |part: i32| room.top + height * part / 100;
    let is_right = |kind: Kind| matches!(kind, Kind::Build | Kind::Notes);
    let scale_of = |block: &Block| dpi * block.size / 100;
    // Panels with a place of their own leave their gap open, so the others do not jump.
    let fit = |right: bool, space: i32| {
        let stack = blocks.iter().filter(|block| is_right(block.kind) == right);
        let (count, needed) = stack.fold((0, 0), |(count, needed), block| {
            (count + 1, needed + block.height * scale_of(block) / 96)
        });
        let space = space - count * gap;
        move |scale: i32| scale * space.min(needed) / needed.max(1)
    };
    let (right_top, right_end) = (from_top(12), from_top(72));
    let (fit_left, fit_right) = (
        fit(false, from_top(68) - room.top - gap),
        fit(true, right_end - right_top),
    );
    let (mut left, mut right) = (room.top + gap, right_top);
    blocks
        .iter()
        .map(|block| {
            let scale = scale_of(block);
            let at_right = is_right(block.kind);
            let fitted = if at_right {
                fit_right(scale)
            } else {
                fit_left(scale)
            };
            let size = |scale: i32| (block.width * scale / 96, block.height * scale / 96);
            let (width, height) = size(fitted);
            let top = if at_right { &mut right } else { &mut left };
            let y = *top;
            *top += height + gap;
            if let Some(place) = block.place {
                let (x, y) = placed(room, size(scale), place);
                return (x, y, scale);
            }
            let x = if at_right {
                room.right - gap - width
            } else {
                room.left + gap
            };
            (x, y, fitted)
        })
        .collect()
}

/// Left, top and scale of the runes, which stand beside the League client.
fn beside_client(room: &RECT, client: &RECT, dpi: i32, block: &Block) -> (i32, i32, i32) {
    let scale = dpi * block.size / 100;
    let gap = GAP * dpi / 96;
    let (width, height) = (block.width * scale / 96, block.height * scale / 96);
    let (x, y) = if let Some(place) = block.place {
        placed(room, (width, height), place)
    } else if moving() {
        (room.right - gap - width, room.top + 80 * dpi / 96)
    } else if client.right + gap + width <= room.right {
        (client.right + gap, client.top.max(room.top))
    } else if client.left - gap - width >= room.left {
        (client.left - gap - width, client.top.max(room.top))
    } else {
        (client.right - gap - width, client.top + 80 * dpi / 96)
    };
    (x, y, scale)
}

fn show_all(contents: Vec<Content>, anchor: HWND) {
    let (screen, desk, dpi) = screen(anchor);
    // Examples can use the whole screen, because the game may not be there.
    let area = if moving() {
        Some(screen)
    } else {
        area_of(anchor)
    };
    let mut shown = Vec::new();
    for mut content in contents {
        let width = width_of(&content) - LEFT - PADDING - 4;
        content.rows = wrapped(content.rows, width);
        if content.rows.is_empty() || area.is_none() {
            hide(content.panel);
        } else {
            shown.push(content);
        }
    }
    let Some(area) = area else {
        return;
    };
    let block = |content: &Content| Block {
        kind: content.panel,
        width: width_of(content),
        height: 2 * PADDING + content.rows.iter().map(Row::height).sum::<i32>(),
        size: content.size,
        place: content.place,
    };
    let (runes, mut game): (Vec<_>, Vec<_>) = shown
        .into_iter()
        .partition(|content| content.panel == Kind::Runes);
    for content in runes {
        let room = if moving() { &screen } else { &desk };
        let spot = beside_client(room, &area, dpi, &block(&content));
        show_one(content, spot);
    }
    // The skills stand in the top left corner.
    game.sort_by_key(|content| content.panel != Kind::Skills);
    let blocks: Vec<Block> = game.iter().map(block).collect();
    for (content, spot) in game.into_iter().zip(arrange(&area, dpi, &blocks)) {
        show_one(content, spot);
    }
}

fn width_of(content: &Content) -> i32 {
    match content.panel {
        Kind::Runes if content.rows.iter().any(Row::is_button) => 440,
        Kind::Runes => 280,
        Kind::Numbers => 270,
        Kind::Timers => 175,
        Kind::Skills => 18 * CELL + LEFT + PADDING + 4,
        Kind::Build | Kind::Notes => ITEMS_PER_ROW * ITEM + LEFT + PADDING,
    }
}

/// Breaks notes into lines that fit in `width`.
fn wrapped(rows: Vec<Row>, width: i32) -> Vec<Row> {
    if !rows.iter().any(|row| matches!(row, Row::Note(_))) {
        return rows;
    }
    // Larger than on screen, so that rounding hardly matters.
    const FINER: i32 = 8;
    // SAFETY: plain GDI calls. The original font is selected again before ours is deleted.
    unsafe {
        let dc = GetDC(null_mut());
        let font = font(14 * FINER, FW_NORMAL);
        let original = SelectObject(dc, font);
        let fits = |text: &str| {
            let text: Vec<u16> = text.encode_utf16().collect();
            let mut size = SIZE_OF_TEXT::default();
            GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
            size.cx <= width * FINER
        };
        let rows = rows
            .into_iter()
            .flat_map(|row| match row {
                Row::Note(text) => break_lines(&text, fits)
                    .into_iter()
                    .map(Row::Text)
                    .collect(),
                row => vec![row],
            })
            .collect();
        SelectObject(dc, original);
        DeleteObject(font);
        ReleaseDC(null_mut(), dc);
        rows
    }
}

/// Breaks at spaces, and inside a word only if it is longer than a line. The last line that fits in
/// the panel tells if there is more.
fn break_lines(text: &str, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines().map(str::trim).filter(|one| !one.is_empty()) {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let longer = if line.is_empty() {
                word.to_owned()
            } else {
                format!("{line} {word}")
            };
            if fits(&longer) {
                line = longer;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            for letter in word.chars() {
                line.push(letter);
                if !fits(&line) && line.chars().count() > 1 {
                    line.pop();
                    lines.push(std::mem::replace(&mut line, letter.to_string()));
                }
            }
        }
        lines.push(line);
    }
    if lines.len() > LINES {
        lines.truncate(LINES);
        lines[LINES - 1].push('…');
    }
    lines
}

fn window_of(kind: Kind) -> Option<HWND> {
    PANELS.with_borrow(|panels| Some(panels.as_ref()?.all[kind as usize].window))
}

fn hide(kind: Kind) {
    if let Some(window) = window_of(kind) {
        // SAFETY: `window` is our own.
        unsafe { ShowWindow(window, SW_HIDE) };
    }
}

fn show_one(content: Content, (x, y, dpi): (i32, i32, i32)) {
    // The window calls below can call `window_proc`, so the panels must not stay borrowed.
    let Some(window) = window_of(content.panel) else {
        return;
    };
    let width = width_of(&content) * dpi / 96;
    let height = 2 * PADDING + content.rows.iter().map(Row::height).sum::<i32>();
    let height = height * dpi / 96;
    let Content { rows, solid, .. } = content;
    // Without buttons, the mouse goes straight through to the game.
    let through = if rows.iter().any(Row::is_button) || moving() {
        0
    } else {
        WS_EX_TRANSPARENT
    };
    let changed = with_panel(window, |panel| {
        let changed = panel.dpi != dpi || panel.rows != rows;
        panel.rows = rows;
        panel.dpi = dpi;
        changed
    });
    // SAFETY: `window` is our own.
    unsafe {
        SetWindowLongPtrW(window, GWL_EXSTYLE, (STYLE | through) as isize);
        SetLayeredWindowAttributes(window, 0, (solid * 255 / 100) as u8, LWA_ALPHA);
        // Once visible it keeps its place in the stack, so it never covers the pink cursor.
        let order = if IsWindowVisible(window) != 0 {
            SWP_NOZORDER
        } else {
            0
        };
        SetWindowPos(
            window,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | order,
        );
        if changed == Some(true) {
            InvalidateRect(window, null(), 0);
        }
    }
}

/// `size` is in pixels.
fn font(size: i32, weight: u32) -> HGDIOBJ {
    // SAFETY: the name is static.
    unsafe {
        CreateFontW(
            -size,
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
    }
}

/// Lays `part` of 255 of one colour over another. Works for either order of red and blue.
fn mix(over: u32, under: u32, part: u32) -> u32 {
    let one = |shift: u32| {
        let (over, under) = (over >> shift & 0xff, under >> shift & 0xff);
        ((over * part + under * (255 - part)) / 255) << shift
    };
    one(0) | one(8) | one(16)
}

/// A colour as GDI writes it, with the bytes in the order of a picture.
fn swapped(colour: u32) -> u32 {
    colour.swap_bytes() >> 8
}

/// Mixes the panel's background with `colour` where the picture is.
fn icon_pixels(icon: Icon, colour: u32) -> Vec<u32> {
    icon.mask()
        .iter()
        .map(|&part| mix(swapped(colour), swapped(BACKGROUND), u32::from(part)))
        .collect()
}

/// Draws straight into `dc`, which is as large as the panel.
struct Brush {
    dc: HDC,
    dpi: i32,
    width: i32,
}

/// Where text stands in its area.
#[derive(Clone, Copy)]
enum Side {
    Left,
    Middle,
    Right,
}

impl Brush {
    fn scaled(&self, value: i32) -> i32 {
        value * self.dpi / 96
    }

    fn fill(&self, area: [i32; 4], colour: u32) {
        let [left, top, right, bottom] = area;
        let area = RECT {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: the brush is ours, and is deleted after its only use.
        unsafe {
            let brush = CreateSolidBrush(colour);
            FillRect(self.dc, &area, brush);
            DeleteObject(brush);
        }
    }

    fn text(&self, text: &str, font: HGDIOBJ, colour: u32, area: [i32; 4], side: Side) {
        let [left, top, right, bottom] = area;
        let mut area = RECT {
            left,
            top,
            right,
            bottom,
        };
        let side = match side {
            Side::Left => 0,
            Side::Middle => DT_CENTER,
            Side::Right => DT_RIGHT,
        };
        // SAFETY: the text ends with a zero, and `area` is valid.
        unsafe {
            SelectObject(self.dc, font);
            SetTextColor(self.dc, colour);
            DrawTextW(
                self.dc,
                wide(text).as_ptr(),
                -1,
                &mut area,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX | side,
            );
        }
    }

    /// `pixels` has `SIZE` by `SIZE` of them.
    fn picture(&self, pixels: &[u32], left: i32, top: i32, size: i32) {
        assert_eq!(pixels.len(), SIZE * SIZE);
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
        // SAFETY: `info` describes exactly the pixels that are there.
        unsafe {
            SetStretchBltMode(self.dc, HALFTONE);
            StretchDIBits(
                self.dc,
                left,
                top,
                size,
                size,
                0,
                0,
                SIZE as i32,
                SIZE as i32,
                pixels.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}

struct Fonts {
    bold: HGDIOBJ,
    normal: HGDIOBJ,
    small: HGDIOBJ,
}

fn paint(window: HWND) {
    let content = with_panel(window, |panel| (panel.rows.clone(), panel.dpi));
    let (rows, dpi) = content.unwrap_or((Vec::new(), 96));
    // SAFETY: every object is released here, after the original ones are selected again.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let screen = BeginPaint(window, &mut paint);
        let mut client = RECT::default();
        GetWindowRect(window, &mut client);
        let (width, height) = (client.right - client.left, client.bottom - client.top);
        // Drawn out of sight first, so nothing flickers.
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let before = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        let brush = Brush { dc, dpi, width };
        let fonts = Fonts {
            bold: font(brush.scaled(15), FW_SEMIBOLD),
            normal: font(brush.scaled(14), FW_NORMAL),
            small: font(brush.scaled(11), FW_NORMAL),
        };
        let original = SelectObject(dc, fonts.normal);
        brush.fill([0, 0, width, height], BACKGROUND);
        brush.fill([0, 0, brush.scaled(3), height], PINK);
        let mut top = PADDING;
        for row in &rows {
            let bottom = top + row.height();
            draw_row(row, &brush, &fonts, brush.scaled(top), brush.scaled(bottom));
            top = bottom;
        }
        BitBlt(screen, 0, 0, width, height, dc, 0, 0, SRCCOPY);
        SelectObject(dc, original);
        for font in [fonts.bold, fonts.normal, fonts.small] {
            DeleteObject(font);
        }
        SelectObject(dc, before);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(window, &paint);
    }
}

fn draw_row(row: &Row, brush: &Brush, fonts: &Fonts, top: i32, bottom: i32) {
    let scaled = |value: i32| brush.scaled(value);
    let left = scaled(LEFT);
    let right = brush.width - scaled(PADDING + 4);
    let line = [left, top, right, bottom];
    match row {
        Row::Title(title) => brush.text(title, fonts.bold, PINK, line, Side::Left),
        Row::Text(text) | Row::Note(text) => {
            brush.text(text, fonts.normal, WHITE, line, Side::Left);
        }
        Row::Label(text) => brush.text(text, fonts.normal, GREY, line, Side::Left),
        Row::Line(icon, text, more) => {
            let size = scaled(18);
            let middle = top + (bottom - top - size) / 2;
            brush.picture(&icon_pixels(*icon, GREY), left, middle, size);
            let line = [left + scaled(28), top, right, bottom];
            brush.text(text, fonts.bold, WHITE, line, Side::Left);
            brush.text(more, fonts.normal, GREY, line, Side::Right);
        }
        Row::Button(title, detail) => {
            let edge = scaled(2);
            let area = [
                scaled(PADDING),
                top + edge,
                brush.width - scaled(PADDING),
                bottom - edge,
            ];
            brush.fill(area, BUTTON);
            let middle = top + (bottom - top) / 2;
            let upper = [left, top + edge, right, middle];
            brush.text(title, fonts.bold, WHITE, upper, Side::Left);
            let lower = [left, middle, right, bottom - edge];
            brush.text(detail, fonts.normal, GREY, lower, Side::Left);
        }
        Row::Items(items) => {
            for (index, item) in items.iter().enumerate() {
                let x = left + scaled(index as i32 * ITEM);
                let (y, size) = (top + scaled(2), scaled(ITEM - 4));
                match &item.picture {
                    Some(picture) if item.owned => {
                        let faded: Vec<u32> = picture
                            .iter()
                            .map(|&pixel| mix(pixel, swapped(BACKGROUND), 130))
                            .collect();
                        brush.picture(&faded, x, y, size);
                    }
                    Some(picture) => brush.picture(picture, x, y, size),
                    None => brush.fill([x, y, x + size, y + size], BUTTON),
                }
                if item.owned {
                    let corner = scaled(15);
                    let area = [x + size - corner, y + size - corner, x + size, y + size];
                    brush.fill(area, PINK);
                    brush.text("✓", fonts.small, BACKGROUND, area, Side::Middle);
                }
            }
        }
        Row::Skills(order, level) => {
            let middle = top + scaled(24);
            for (index, skill) in (1..).zip(order.chars()) {
                let x = left + scaled((index - 1) as i32 * CELL);
                let cell = [x, top, x + scaled(CELL - 1), middle];
                let now = index == *level;
                let (back, text) = if now {
                    (PINK, BACKGROUND)
                } else if index < *level {
                    (BACKGROUND, GREY)
                } else {
                    (BUTTON, WHITE)
                };
                brush.fill(cell, back);
                brush.text(&skill.to_string(), fonts.bold, text, cell, Side::Middle);
                let below = [x, middle, x + scaled(CELL - 1), bottom];
                let colour = if now { PINK } else { GREY };
                brush.text(&index.to_string(), fonts.small, colour, below, Side::Middle);
            }
        }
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
    if let Some(index) = index {
        let (x, y) = place_of(&screen(window).0, &area);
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
    use std::sync::Arc;
    use windows_sys::Win32::Graphics::Gdi::GetPixel;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetDesktopWindow, MSG, PM_REMOVE, PeekMessageW,
    };

    #[test]
    fn panels_never_cover_each_other() {
        let screens = [
            (1280, 720),
            (1920, 1080),
            (2560, 1440),
            (3440, 1440),
            (3840, 2160),
        ];
        // The most that each panel can hold.
        let all = [
            (Kind::Skills, 390, 90),
            (Kind::Numbers, 270, 104),
            (Kind::Timers, 175, 76),
            (Kind::Build, 264, 362),
            (Kind::Notes, 264, 460),
        ];
        for (width, height) in screens {
            for dpi in [96, 120, 144, 192] {
                for size in [80, 100, 125, 150] {
                    let room = RECT {
                        left: -width,
                        top: 30,
                        right: 0,
                        bottom: 30 + height,
                    };
                    let blocks = all.map(|(kind, width, height)| Block {
                        kind,
                        width,
                        height,
                        size,
                        place: None,
                    });
                    let areas: Vec<[i32; 4]> = arrange(&room, dpi, &blocks)
                        .iter()
                        .zip(&blocks)
                        .map(|(&(x, y, scale), block)| {
                            let right = x + block.width * scale / 96;
                            [x, y, right, y + block.height * scale / 96]
                        })
                        .collect();
                    for (index, [left, top, right, bottom]) in areas.iter().enumerate() {
                        let case = format!("{width}x{height} at {dpi}, {size}%, panel {index}");
                        assert!(*left >= room.left && *right <= room.right, "{case}");
                        assert!(*top >= room.top, "{case}");
                        // Above the map and the chat.
                        assert!(*bottom <= room.top + height * 72 / 100, "{case}");
                        for other in &areas[index + 1..] {
                            let apart = *right <= other[0]
                                || other[2] <= *left
                                || *bottom <= other[1]
                                || other[3] <= *top;
                            assert!(apart, "{case} covers another");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn notes_are_broken_into_lines() {
        let fits = |text: &str| text.chars().count() <= 10;
        assert_eq!(
            break_lines("Buy boots now\n\n  ok ", fits),
            ["Buy boots", "now", "ok"]
        );
        assert_eq!(
            break_lines("ééééééééééxyz a", fits),
            ["éééééééééé", "xyz a"]
        );
        let long = break_lines(&"word ".repeat(100), fits);
        assert_eq!(long.len(), LINES);
        assert!(long[LINES - 1].ends_with('…'));
        assert!(break_lines(" \n", fits).is_empty());
    }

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
            size: 100,
            solid: 95,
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
    #[ignore = "briefly shows every panel on the desktop"]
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
                Row::Line(Icon::Minion, "CS 184".into(), "7.2/min · avg 6.8".into()),
                Row::Line(Icon::Fight, "KDA 13/11/15".into(), "2.5 · avg 3.1".into()),
                Row::Line(Icon::Gold, "Gold 1250".into(), String::new()),
            ],
        );
        let timers = picture(
            "timers",
            Kind::Timers,
            vec![
                Row::Line(Icon::Dragon, "Dragon 4:32".into(), String::new()),
                Row::Line(Icon::Baron, "Baron is up".into(), String::new()),
            ],
        );
        let item = |owned: bool| Item {
            picture: Some(Arc::new(vec![0x0030_80d0; SIZE * SIZE])),
            owned,
        };
        let build = picture(
            "build",
            Kind::Build,
            vec![
                Row::Title("Malphite tank".into()),
                Row::Label("Start".into()),
                Row::Items(vec![item(true), item(false)]),
                Row::Label("Core".into()),
                Row::Items((0..ITEMS_PER_ROW).map(|at| item(at == 0)).collect()),
            ],
        );
        let skills = picture(
            "skills",
            Kind::Skills,
            vec![
                Row::Title("Skills: Q, then E, then W".into()),
                Row::Skills("QEWQQRQEQEREEWWRWW".into(), 7),
            ],
        );
        let notes = picture(
            "notes",
            Kind::Notes,
            vec![
                Row::Title("Malphite against Teemo".into()),
                Row::Note("Buy boots early. His blind stops your attacks, not your skills.\nWait for level 6.".into()),
            ],
        );
        assert!(skills.0 > build.0 && build.1 > notes.1 && notes.1 > 80);
        assert!(runes.0 > numbers.0 && numbers.0 > timers.0 && timers.1 > 0);
        for panel in Kind::ALL {
            let content = Content {
                panel,
                rows: Vec::new(),
                place: None,
                size: 100,
                solid: 95,
            };
            show(vec![content], null_mut());
        }
    }
}
