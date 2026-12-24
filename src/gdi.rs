//! Turns pixels into Windows bitmaps and cursors.

use pinkpoint::art::{Colour, Image, SIZE};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, HBITMAP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HCURSOR, ICONINFO};

/// Creates a 48x48 bitmap from `0xAARRGGBB` pixels. Returns null on failure.
pub fn bitmap(pixels: &[u32]) -> HBITMAP {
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
    let mut bits = null_mut();
    // SAFETY: on success `bits` points at SIZE * SIZE writable 32-bit pixels.
    unsafe {
        let bitmap = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if !bitmap.is_null() {
            bits.cast::<u32>()
                .copy_from_nonoverlapping(pixels.as_ptr(), pixels.len());
        }
        bitmap
    }
}

/// Creates a cursor that the caller owns. Returns null on failure.
pub fn cursor(image: &Image, colour: Colour) -> HCURSOR {
    let colour_bitmap = bitmap(&image.pixels(colour));
    let empty_mask = [0u8; SIZE * SIZE / 8];
    // SAFETY: plain GDI calls. CreateIconIndirect copies both bitmaps.
    unsafe {
        let mask = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, empty_mask.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 0,
            xHotspot: image.hotspot.0 as u32,
            yHotspot: image.hotspot.1 as u32,
            hbmMask: mask,
            hbmColor: colour_bitmap,
        };
        let cursor = CreateIconIndirect(&info);
        DeleteObject(mask);
        DeleteObject(colour_bitmap);
        cursor
    }
}
