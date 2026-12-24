//! A small text panel beside the League client or on top of the game.

use crate::shell::wide;
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CreateFontW, CreateSolidBrush, DT_END_ELLIPSIS, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD, FillRect,
    GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWL_EXSTYLE, GetWindowRect, HWND_TOPMOST, IDC_HAND, IsIconic,
    IsWindowVisible, LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_APP, WM_ERASEBKGND, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::w;

/// Tells the main window which button was clicked, in `wparam`.
pub const WM_PANEL: u32 = WM_APP + 3;

const PADDING: i32 = 10;
const GAP: i32 = 12;
const STYLE: u32 = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;

// Colours are 0x00BBGGRR.
const BACKGROUND: u32 = 0x00_26_1e_1c;
const BUTTON: u32 = 0x00_40_32_2e;
const PINK: u32 = 0x00_be_64_ff;
const WHITE: u32 = 0x00_f5_f5_f5;
const GREY: u32 = 0x00_b8_b0_ac;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Title(String),
    Text(String),
    /// A title with a smaller line below it.
    Button(String, String),
}

impl Row {
    fn height(&self) -> i32 {
        match self {
            Self::Title(_) => 26,
            Self::Text(_) => 21,
            Self::Button(..) => 48,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Next to a window, or in its corner if there is no space.
    Beside,
    /// Inside a window, at the left edge.
    Inside,
}

struct Panel {
    window: HWND,
    owner: HWND,
    rows: Vec<Row>,
    /// Width and pixels per 96, as last laid out.
    dpi: i32,
}

thread_local! {
    static PANEL: RefCell<Option<Panel>> = const { RefCell::new(None) };
}

/// Creates the hidden panel. Clicks are posted to `owner`.
pub fn create(owner: HWND) {
    // SAFETY: names are static and `window_proc` has the right signature.
    let window = unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_HAND),
            lpszClassName: w!("PinkpointPanel"),
            ..Default::default()
        });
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
        SetLayeredWindowAttributes(window, 0, 235, LWA_ALPHA);
        window
    };
    PANEL.set(Some(Panel {
        window,
        owner,
        rows: Vec::new(),
        dpi: 96,
    }));
}

/// Shows `rows` at `anchor`, or hides the panel if there are none.
pub fn show(rows: Vec<Row>, anchor: HWND, place: Place) {
    // The window calls below can call `window_proc`, so the panel must not stay borrowed.
    let Some(window) = PANEL.with_borrow(|panel| panel.as_ref().map(|panel| panel.window)) else {
        return;
    };
    let mut area = RECT::default();
    // SAFETY: the structures are valid and `window` is our own.
    unsafe {
        if rows.is_empty() || IsIconic(anchor) != 0 || GetWindowRect(anchor, &mut area) == 0 {
            ShowWindow(window, SW_HIDE);
            return;
        }
        // Once visible it keeps its place in the stack, so it never covers the pink cursor.
        let order = if IsWindowVisible(window) != 0 {
            SWP_NOZORDER
        } else {
            0
        };
        // Without buttons, the mouse goes straight through to the game.
        let clickable = rows.iter().any(|row| matches!(row, Row::Button(..)));
        let through = if clickable { 0 } else { WS_EX_TRANSPARENT };
        SetWindowLongPtrW(window, GWL_EXSTYLE, (STYLE | through) as isize);

        let mut monitor = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let screen = monitor.rcWork;
        // The scale is only known once the window is on the right screen.
        SetWindowPos(
            window,
            HWND_TOPMOST,
            area.left.max(screen.left),
            area.top.max(screen.top),
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE | order,
        );
        let dpi = GetDpiForWindow(window) as i32;
        let scaled = |value: i32| value * dpi / 96;
        let width = scaled(match place {
            Place::Inside => 160,
            Place::Beside if clickable => 430,
            Place::Beside => 260,
        });
        let height = scaled(2 * PADDING + rows.iter().map(Row::height).sum::<i32>());
        let gap = scaled(GAP);
        let (x, y) = match place {
            Place::Inside => (area.left + gap, area.top + (area.bottom - area.top) / 4),
            Place::Beside if area.right + gap + width <= screen.right => {
                (area.right + gap, area.top)
            }
            Place::Beside if area.left - gap - width >= screen.left => {
                (area.left - gap - width, area.top)
            }
            Place::Beside => (area.right - gap - width, area.top + scaled(80)),
        };
        PANEL.with_borrow_mut(|panel| {
            if let Some(panel) = panel {
                panel.rows = rows;
                panel.dpi = dpi;
            }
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

fn paint(window: HWND) {
    let content =
        PANEL.with_borrow(|panel| panel.as_ref().map(|panel| (panel.rows.clone(), panel.dpi)));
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
        let (bold, normal, small) = (
            font(15, FW_SEMIBOLD),
            font(14, FW_NORMAL),
            font(11, FW_NORMAL),
        );
        let original = SelectObject(dc, normal);
        let text = |text: &str, font, colour, top: i32, bottom: i32| {
            SelectObject(dc, font);
            SetTextColor(dc, colour);
            let mut area = RECT {
                left: scaled(PADDING + 6),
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
        let mut row_top = PADDING;
        for row in &rows {
            let (top, bottom) = (scaled(row_top), scaled(row_top + row.height()));
            match row {
                Row::Title(title) => text(title, bold, PINK, top, bottom),
                Row::Text(line) => text(line, normal, WHITE, top, bottom),
                Row::Button(title, detail) => {
                    let edge = scaled(2);
                    fill(
                        scaled(PADDING),
                        top + edge,
                        width - scaled(PADDING),
                        bottom - edge,
                        BUTTON,
                    );
                    let middle = top + (bottom - top) * 11 / 20;
                    text(title, normal, WHITE, top + edge, middle);
                    text(detail, small, GREY, middle, bottom - edge);
                }
            }
            row_top += row.height();
        }
        SelectObject(dc, original);
        for font in [bold, normal, small] {
            DeleteObject(font);
        }
        EndPaint(window, &paint);
    }
}

/// Posts the number of the button at `y`, counted from the first button.
fn click(y: i32) {
    let hit = PANEL.with_borrow(|panel| {
        let panel = panel.as_ref()?;
        let y = y * 96 / panel.dpi;
        let (mut top, mut button) = (PADDING, 0);
        for row in &panel.rows {
            let bottom = top + row.height();
            if let Row::Button(..) = row {
                if (top..bottom).contains(&y) {
                    return Some((panel.owner, button));
                }
                button += 1;
            }
            top = bottom;
        }
        None
    });
    if let Some((owner, button)) = hit {
        // SAFETY: posts a plain number to our own window.
        unsafe { PostMessageW(owner, WM_PANEL, button, 0) };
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
        WM_LBUTTONUP => click(i32::from((lparam >> 16) as i16)),
        // SAFETY: passes the parameters on unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, GetDC, GetPixel, ReleaseDC,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

    /// Draws the panel into `target/panel` as a `.ppm` picture and returns its size.
    fn picture(name: &str, place: Place, rows: Vec<Row>) -> (i32, i32) {
        show(rows, unsafe { GetDesktopWindow() }, place);
        let window = PANEL.with_borrow(|panel| panel.as_ref().unwrap().window);
        unsafe {
            let mut area = RECT::default();
            GetWindowRect(window, &mut area);
            let (width, height) = (area.right - area.left, area.bottom - area.top);
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let original = SelectObject(dc, bitmap);
            PrintWindow(window, dc, 0);
            let mut file = format!("P6 {width} {height} 255\n").into_bytes();
            for y in 0..height {
                for x in 0..width {
                    file.extend(&GetPixel(dc, x, y).to_le_bytes()[..3]);
                }
            }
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
            Place::Beside,
            vec![
                Row::Title("Riot's runes for Malphite".into()),
                button("Grasp of the Undying + Sorcery"),
                button("Arcane Comet + Inspiration"),
                Row::Text("Click a page to use it".into()),
            ],
        );
        let lines = [
            "CS 184  (7.2/min)",
            "KDA 13/11/15",
            "Gold 1250",
            "Dragon 4:32",
            "Baron is up",
        ];
        let status = picture(
            "status",
            Place::Beside,
            vec![
                Row::Title("Companion is on".into()),
                Row::Text("Runes appear in champion select".into()),
            ],
        );
        let game = picture(
            "game",
            Place::Inside,
            lines.map(|line| Row::Text(line.into())).to_vec(),
        );
        assert!(runes.0 > status.0 && status.0 > game.0 && game.1 > 0);
        show(Vec::new(), null_mut(), Place::Inside);
    }
}
