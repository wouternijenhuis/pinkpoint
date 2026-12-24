//! Draws the cursor on top of games that set their own.
//!
//! This is an ordinary window that ignores the mouse. It never opens, reads or changes the game.

use crate::{gdi, system};
use pinkpoint::art::{Colour, Image, SIZE};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE as WinSize};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CreateCompatibleDC, DeleteDC, DeleteObject,
    SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Magnification::{MagInitialize, MagShowSystemCursor};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, CreateWindowExW, DefWindowProcW, GetCursorInfo, HCURSOR,
    HWND_TOPMOST, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_sys::w;

pub struct Overlay {
    window: HWND,
    hotspot: (i32, i32),
    /// Where the window is, or `None` while it is hidden.
    shown_at: Option<(i32, i32)>,
    system_cursors: [HCURSOR; 14],
}

/// Shows or hides the real cursor on screen. The game still controls it as usual, and
/// `GetCursorInfo` keeps reporting what the game wants.
pub fn show_real_cursor(show: bool) {
    // SAFETY: takes a plain flag.
    unsafe { MagShowSystemCursor(show.into()) };
}

impl Overlay {
    pub fn new() -> Self {
        // SAFETY: needed once before `show_real_cursor`. Lasts until the process ends.
        unsafe { MagInitialize() };
        let class = w!("PinkpointOverlay");
        // SAFETY: the class name is static and the window procedure is the default one.
        let window = unsafe {
            let instance = GetModuleHandleW(null());
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                class,
                w!("Pinkpoint overlay"),
                WS_POPUP,
                0,
                0,
                SIZE as i32,
                SIZE as i32,
                null_mut(),
                null_mut(),
                instance,
                null(),
            )
        };
        Self {
            window,
            hotspot: (0, 0),
            shown_at: None,
            system_cursors: system::handles(),
        }
    }

    pub fn set_image(&mut self, image: &Image, colour: Colour) {
        self.hotspot = image.hotspot;
        let bitmap = gdi::bitmap(&image.premultiplied_pixels(colour));
        let size = WinSize {
            cx: SIZE as i32,
            cy: SIZE as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: all handles are created and released here. The window copies the bitmap.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let previous = SelectObject(dc, bitmap);
            UpdateLayeredWindow(
                self.window,
                null_mut(),
                null(),
                &size,
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            SelectObject(dc, previous);
            DeleteDC(dc);
            DeleteObject(bitmap);
        }
    }

    /// Moves the overlay to the mouse. Hides it when the game hides its cursor, or when the game
    /// uses a standard cursor, because that one is already replaced.
    pub fn follow(&mut self) {
        let mut info = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is valid and has its size set.
        let known = unsafe { GetCursorInfo(&mut info) } != 0;
        if !known || info.flags != CURSOR_SHOWING || self.system_cursors.contains(&info.hCursor) {
            self.hide();
            return;
        }
        let position = (
            info.ptScreenPos.x - self.hotspot.0,
            info.ptScreenPos.y - self.hotspot.1,
        );
        if self.shown_at != Some(position) {
            // SAFETY: moves our own window.
            let moved = unsafe {
                SetWindowPos(
                    self.window,
                    HWND_TOPMOST,
                    position.0,
                    position.1,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                )
            };
            if moved == 0 {
                self.hide();
                return;
            }
            // Only once ours is on screen, so there is always a cursor to see.
            if self.shown_at.replace(position).is_none() {
                show_real_cursor(false);
            }
        }
    }

    pub fn hide(&mut self) {
        if self.shown_at.take().is_some() {
            show_real_cursor(true);
            // SAFETY: hides our own window.
            unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }
}
