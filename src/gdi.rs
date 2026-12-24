//! Turns pixels into Windows bitmaps and cursors.

use pinkpoint::art::{Colour, Image, SIZE};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetIconInfo, HCURSOR, ICONINFO,
};

/// Creates a 64x64 bitmap from `0xAARRGGBB` pixels. Returns null on failure.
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

/// Hotspot, width and `0xAARRGGBB` pixels of any cursor on screen. A black and white cursor has no
/// pixels here. Returns `None` if the cursor is gone.
pub fn read_cursor(cursor: HCURSOR) -> Option<((u32, u32), u32, Vec<u32>)> {
    let mut info = ICONINFO::default();
    let mut size = BITMAP::default();
    let mut pixels = Vec::new();
    // SAFETY: GetIconInfo hands us copies of both bitmaps, which are deleted below. `pixels` has
    // room for every row that GetDIBits writes.
    unsafe {
        if GetIconInfo(cursor, &mut info) == 0 {
            return None;
        }
        let bytes = size_of::<BITMAP>() as i32;
        GetObjectW(info.hbmMask, bytes, (&raw mut size).cast());
        if !info.hbmColor.is_null() {
            pixels.resize((size.bmWidth * size.bmHeight) as usize, 0);
            let mut layout = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: size.bmWidth,
                    biHeight: -size.bmHeight,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let screen = GetDC(null_mut());
            GetDIBits(
                screen,
                info.hbmColor,
                0,
                size.bmHeight as u32,
                pixels.as_mut_ptr().cast(),
                &mut layout,
                DIB_RGB_COLORS,
            );
            ReleaseDC(null_mut(), screen);
        }
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
    }
    Some(((info.xHotspot, info.yHotspot), size.bmWidth as u32, pixels))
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
