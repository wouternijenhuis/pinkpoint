//! Drives the real app on a real Windows desktop. It takes over the mouse, so it only runs when
//! asked: `cargo test --release --test smoke -- --ignored --nocapture`
#![cfg(windows)]

use pinkpoint::art::{self, Colour, Image, SIZE};
use std::os::windows::io::AsRawHandle;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use std::{env, fs, mem};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetProcessTimes;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::PCWSTR;
use windows_sys::w;

const ID_ENABLED: usize = 1;
const ID_EXIT: usize = 4;
const ID_YELLOW: usize = 11;
const ID_TARGET: usize = 22;

static CLICKS: AtomicU32 = AtomicU32::new(0);

/// Ends the app even when an assertion fails.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

#[derive(Debug, PartialEq, Clone)]
struct Cursor {
    width: i32,
    height: i32,
    hotspot: (u32, u32),
    pixels: Vec<u32>,
}

fn system_cursor(id: PCWSTR) -> Cursor {
    unsafe {
        let mut info: ICONINFO = mem::zeroed();
        assert_ne!(GetIconInfo(LoadCursorW(null_mut(), id), &mut info), 0);
        let source = if info.hbmColor.is_null() {
            info.hbmMask
        } else {
            info.hbmColor
        };
        let mut bitmap: BITMAP = mem::zeroed();
        GetObjectW(source, size_of::<BITMAP>() as i32, (&raw mut bitmap).cast());
        let pixels = read_bitmap(source, bitmap.bmWidth, bitmap.bmHeight);
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        Cursor {
            width: bitmap.bmWidth,
            height: bitmap.bmHeight,
            hotspot: (info.xHotspot, info.yHotspot),
            pixels,
        }
    }
}

fn read_bitmap(bitmap: HBITMAP, width: i32, height: i32) -> Vec<u32> {
    let mut pixels = vec![0u32; (width * height) as usize];
    unsafe {
        let mut header: BITMAPINFO = mem::zeroed();
        header.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        header.bmiHeader.biWidth = width;
        header.bmiHeader.biHeight = -height;
        header.bmiHeader.biPlanes = 1;
        header.bmiHeader.biBitCount = 32;
        let dc = GetDC(null_mut());
        GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            pixels.as_mut_ptr().cast(),
            &mut header,
            DIB_RGB_COLORS,
        );
        ReleaseDC(null_mut(), dc);
    }
    pixels
}

fn is_ours(cursor: &Cursor, image: &Image, colour: Colour) -> bool {
    (cursor.width, cursor.height) == (64, 64)
        && cursor.hotspot == (image.hotspot.0 as u32, image.hotspot.1 as u32)
        && cursor.pixels == image.pixels(colour)
}

fn pump() {
    unsafe {
        let mut message: MSG = mem::zeroed();
        while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
            DispatchMessageW(&message);
        }
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "timed out: {what}"
        );
        pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("ok: {what} ({} ms)", start.elapsed().as_millis());
}

unsafe extern "system" fn game_proc(w: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if m == WM_LBUTTONDOWN {
        CLICKS.fetch_add(1, Ordering::Relaxed);
    }
    unsafe { DefWindowProcW(w, m, wp, lp) }
}

/// A black 32x32 cursor, which is not one of the standard ones.
fn game_cursor(hotspot: i32) -> HCURSOR {
    let (and, xor) = ([0xffu8; 128], [0u8; 128]);
    let cursor = unsafe {
        CreateCursor(
            GetModuleHandleW(null()),
            hotspot,
            hotspot,
            32,
            32,
            and.as_ptr().cast(),
            xor.as_ptr().cast(),
        )
    };
    assert!(!cursor.is_null());
    cursor
}

/// A borderless window with its own cursor, like a game.
fn fake_game() -> HWND {
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(game_proc),
            hInstance: instance,
            hCursor: game_cursor(0),
            hbrBackground: GetStockObject(GRAY_BRUSH),
            lpszClassName: w!("FakeGame"),
            ..mem::zeroed()
        });
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            w!("FakeGame"),
            w!("Fake game"),
            WS_POPUP | WS_VISIBLE,
            100,
            100,
            600,
            400,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        SetForegroundWindow(window);
        window
    }
}

fn mouse_input(flags: MOUSE_EVENT_FLAGS, dx: i32) {
    unsafe {
        let mut input: INPUT = mem::zeroed();
        input.r#type = INPUT_MOUSE;
        input.Anonymous.mi.dwFlags = flags;
        input.Anonymous.mi.dx = dx;
        assert_eq!(SendInput(1, &input, size_of::<INPUT>() as i32), 1);
    }
}

/// Where the overlay is, relative to the mouse, or `None` while it is hidden.
fn overlay_offset(overlay: HWND) -> Option<(i32, i32)> {
    unsafe {
        let (mut rect, mut mouse): (RECT, POINT) = mem::zeroed();
        GetCursorPos(&mut mouse);
        GetWindowRect(overlay, &mut rect);
        assert_eq!(rect.right - rect.left, 64);
        assert_eq!(rect.bottom - rect.top, 64);
        (IsWindowVisible(overlay) != 0).then_some((mouse.x - rect.left, mouse.y - rect.top))
    }
}

fn screenshot(name: &str) -> Vec<u32> {
    let (width, height) = (800, 600);
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let old = SelectObject(dc, bitmap);
        BitBlt(dc, 0, 0, width, height, screen, 0, 0, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, old);
        let pixels = read_bitmap(bitmap, width, height);
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);

        let mut image = resvg::tiny_skia::Pixmap::new(width as u32, height as u32).unwrap();
        for (to, from) in image.pixels_mut().iter_mut().zip(&pixels) {
            let [_, r, g, b] = from.to_be_bytes();
            *to = resvg::tiny_skia::ColorU8::from_rgba(r, g, b, 255).premultiply();
        }
        fs::create_dir_all("target/smoke").unwrap();
        image.save_png(format!("target/smoke/{name}.png")).unwrap();
        pixels
    }
}

fn cpu_time(child: &Child) -> Duration {
    unsafe {
        let [mut created, mut exited, mut kernel, mut user]: [FILETIME; 4] = mem::zeroed();
        let ok = GetProcessTimes(
            child.as_raw_handle(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        );
        assert_ne!(ok, 0);
        let ticks = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Duration::from_nanos((ticks(kernel) + ticks(user)) * 100)
    }
}

#[test]
#[ignore = "takes over the mouse"]
fn the_app_works_on_a_real_desktop() {
    let appdata = env::temp_dir().join(format!("pinkpoint-smoke-{}", std::process::id()));
    fs::create_dir_all(appdata.join("Pinkpoint")).unwrap();
    let me = env::current_exe().unwrap();
    let me = me.file_name().unwrap().to_str().unwrap();
    fs::write(appdata.join("Pinkpoint/config.txt"), format!("game={me}\n")).unwrap();

    let ids = [IDC_ARROW, IDC_HAND, IDC_IBEAM, IDC_SIZENS];
    let before = ids.map(system_cursor);

    let mut app = Running(
        Command::new(env!("CARGO_BIN_EXE_pinkpoint"))
            .env("APPDATA", &appdata)
            .spawn()
            .unwrap(),
    );
    let find = |class: PCWSTR| unsafe { FindWindowW(class, null()) };
    wait_for("app starts", || !find(w!("Pinkpoint")).is_null());
    let window = find(w!("Pinkpoint"));
    let overlay = find(w!("PinkpointOverlay"));
    assert!(!overlay.is_null());
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        ids.map(system_cursor) == before,
        "cursors changed outside a game"
    );
    let choose = |id: usize| unsafe {
        assert_ne!(PostMessageW(window, WM_COMMAND, id, 0), 0);
    };

    // Overlay.
    assert_eq!(overlay_offset(overlay), None);
    let game = fake_game();
    unsafe { SetCursorPos(400, 300) };
    mouse_input(MOUSEEVENTF_MOVE, 1);
    wait_for("test window is in front", || unsafe {
        GetForegroundWindow() == game
    });
    wait_for("standard cursors become pink and 64x64", || {
        is_ours(&system_cursor(IDC_ARROW), &art::POINT, Colour::Pink)
            && is_ours(&system_cursor(IDC_HAND), &art::LINK, Colour::Pink)
            && is_ours(&system_cursor(IDC_IBEAM), &art::TEXT, Colour::Pink)
    });
    wait_for("overlay sits on the mouse", || {
        overlay_offset(overlay) == Some(art::POINT.hotspot)
    });
    unsafe { SetCursorPos(250, 220) };
    wait_for("overlay follows the mouse", || {
        overlay_offset(overlay) == Some(art::POINT.hotspot)
    });
    std::thread::sleep(Duration::from_millis(200));
    let pixels = screenshot("overlay");
    let expected = art::POINT.pixels(Colour::Pink);
    let (left, top) = (250 - art::POINT.hotspot.0, 220 - art::POINT.hotspot.1);
    let opaque: Vec<usize> = (0..SIZE * SIZE)
        .filter(|&i| expected[i] >> 24 == 255)
        .collect();
    let drawn = opaque
        .iter()
        .filter(|&&i| {
            let (x, y) = (left as usize + i % SIZE, top as usize + i / SIZE);
            pixels[y * 800 + x] & 0xff_ffff == expected[i] & 0xff_ffff
        })
        .count();
    println!("overlay pixels on screen: {drawn} of {}", opaque.len());
    assert!(drawn * 100 >= opaque.len() * 95);

    mouse_input(MOUSEEVENTF_LEFTDOWN, 0);
    mouse_input(MOUSEEVENTF_LEFTUP, 0);
    wait_for("click passes through the overlay", || {
        CLICKS.load(Ordering::Relaxed) == 1
    });
    assert_eq!(unsafe { GetForegroundWindow() }, game);

    let start = cpu_time(&app.0);
    std::thread::sleep(Duration::from_secs(5));
    println!("overlay CPU over 5 s: {:?}", cpu_time(&app.0) - start);

    // The game changes its own cursor.
    for (what, hotspot, image) in [
        ("overlay becomes a target", 16, &art::TARGET),
        ("overlay becomes a pointer again", 0, &art::POINT),
    ] {
        unsafe { SetClassLongPtrW(game, GCLP_HCURSOR, game_cursor(hotspot) as isize) };
        mouse_input(MOUSEEVENTF_MOVE, 1);
        wait_for(what, || overlay_offset(overlay) == Some(image.hotspot));
    }

    // Menu choices.
    choose(ID_YELLOW);
    choose(ID_TARGET);
    wait_for("cursors become yellow", || {
        is_ours(&system_cursor(IDC_ARROW), &art::POINT, Colour::Yellow)
    });
    wait_for("overlay changes shape", || {
        overlay_offset(overlay) == Some(art::TARGET.hotspot)
    });
    let saved = fs::read_to_string(appdata.join("Pinkpoint/config.txt")).unwrap();
    assert!(saved.contains("colour=Yellow") && saved.contains("shape=Target"));

    choose(ID_ENABLED);
    wait_for("switching off restores the cursors", || {
        ids.map(system_cursor) == before && overlay_offset(overlay).is_none()
    });
    choose(ID_ENABLED);
    wait_for("switching on brings both back", || {
        is_ours(&system_cursor(IDC_ARROW), &art::POINT, Colour::Yellow)
            && overlay_offset(overlay).is_some()
    });

    // Leaving the game.
    unsafe { DestroyWindow(game) };
    wait_for("closing the game restores the cursors", || {
        overlay_offset(overlay).is_none() && ids.map(system_cursor) == before
    });
    std::thread::sleep(Duration::from_millis(500));
    let start = cpu_time(&app.0);
    std::thread::sleep(Duration::from_secs(5));
    let idle = cpu_time(&app.0) - start;
    println!("idle CPU over 5 s: {idle:?}");
    assert!(idle < Duration::from_millis(50));

    choose(ID_EXIT);
    let mut status = None;
    wait_for("app exits", || {
        status = app.0.try_wait().unwrap();
        status.is_some()
    });
    assert!(status.unwrap().success());
    assert!(
        ids.map(system_cursor) == before,
        "cursors were not restored"
    );
    let _ = fs::remove_dir_all(appdata);
}
