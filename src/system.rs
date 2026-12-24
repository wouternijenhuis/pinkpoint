//! Replaces the standard Windows cursors, and puts them back.

use crate::{gdi, overlay};
use pinkpoint::art::{self, Colour, Image};
use std::ptr::null_mut;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HCURSOR, IDC_APPSTARTING, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_HELP, IDC_IBEAM, IDC_NO,
    IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IDC_UPARROW, IDC_WAIT,
    LoadCursorW, SPI_SETCURSORS, SetSystemCursor, SystemParametersInfoW,
};
use windows_sys::core::PCWSTR;

const CURSORS: [(PCWSTR, &Image); 14] = [
    (IDC_ARROW, &art::POINT),
    (IDC_UPARROW, &art::POINT),
    (IDC_HELP, &art::POINT),
    (IDC_APPSTARTING, &art::POINT),
    (IDC_HAND, &art::LINK),
    (IDC_CROSS, &art::TARGET),
    (IDC_IBEAM, &art::TEXT),
    (IDC_WAIT, &art::BUSY),
    (IDC_SIZEALL, &art::MOVE),
    (IDC_NO, &art::UNAVAILABLE),
    (IDC_SIZEWE, &art::RESIZE_WE),
    (IDC_SIZENWSE, &art::RESIZE_NWSE),
    (IDC_SIZENS, &art::RESIZE_NS),
    (IDC_SIZENESW, &art::RESIZE_NESW),
];

pub fn apply(colour: Colour) {
    for (id, image) in CURSORS {
        let cursor = gdi::cursor(image, colour);
        if !cursor.is_null() {
            // SAFETY: Windows takes ownership of `cursor`. The ids are small integers.
            unsafe { SetSystemCursor(cursor, id as usize as u32) };
        }
    }
}

/// Reloads the user's own cursors from their Windows settings and makes sure one is visible.
pub fn restore() {
    overlay::show_real_cursor(true);
    // SAFETY: this action takes no parameters.
    unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, null_mut(), 0) };
}

/// Handles of the standard cursors. They stay the same when the image is replaced.
pub fn handles() -> [HCURSOR; 14] {
    // SAFETY: loads shared system cursors, which are never freed.
    CURSORS.map(|(id, _)| unsafe { LoadCursorW(null_mut(), id) })
}
