//! Temporary: how does Windows report a cursor hidden by the Magnification API?
#![cfg(windows)]
use std::{mem, ptr::{null, null_mut}, thread::sleep, time::Duration};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Magnification::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::w;

fn state(what: &str) {
    unsafe {
        for _ in 0..20 {
            let mut m: MSG = mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 { DispatchMessageW(&m); }
            sleep(Duration::from_millis(10));
        }
        let mut i: CURSORINFO = mem::zeroed();
        i.cbSize = size_of::<CURSORINFO>() as u32;
        let ok = GetCursorInfo(&mut i);
        println!("probe {what}: ok={ok} flags={} handle={:?} pos={},{}", i.flags, i.hCursor, i.ptScreenPos.x, i.ptScreenPos.y);
    }
}
fn nudge() {
    unsafe {
        let mut i: INPUT = mem::zeroed();
        i.r#type = INPUT_MOUSE;
        i.Anonymous.mi.dwFlags = MOUSEEVENTF_MOVE;
        i.Anonymous.mi.dx = 5;
        SendInput(1, &i, size_of::<INPUT>() as i32);
    }
}
#[test]
#[ignore = "temporary"]
fn probe() {
    unsafe {
        let inst = GetModuleHandleW(null());
        let (and, xor) = ([0xffu8; 128], [0u8; 128]);
        let cur = CreateCursor(inst, 0, 0, 32, 32, and.as_ptr().cast(), xor.as_ptr().cast());
        println!("probe own cursor {cur:?}");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(DefWindowProcW), hInstance: inst, hCursor: cur, lpszClassName: w!("Probe"), ..mem::zeroed() });
        let win = CreateWindowExW(WS_EX_TOPMOST, w!("Probe"), w!("Probe"), WS_POPUP | WS_VISIBLE, 100, 100, 600, 400, null_mut(), null_mut(), inst, null());
        SetForegroundWindow(win);
        SetCursorPos(300, 300);
        nudge();
        state("visible");
        println!("probe init={}", MagInitialize());
        println!("probe hide={}", MagShowSystemCursor(0));
        state("mag hidden");
        nudge();
        state("mag hidden, moved");
        ShowCursor(0);
        nudge();
        state("mag hidden + game hidden");
        ShowCursor(1);
        nudge();
        state("mag hidden, game visible again");
        println!("probe show={}", MagShowSystemCursor(1));
        nudge();
        state("mag shown");
        ShowCursor(0);
        nudge();
        state("game hidden only");
        ShowCursor(1);
        MagShowSystemCursor(0);
        println!("probe uninit={}", MagUninitialize());
        nudge();
        state("after uninit while hidden");
    }
}
