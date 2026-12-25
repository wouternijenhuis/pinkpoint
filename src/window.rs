//! The main window. Shows the page from `ui` in WebView2, on a thread of its own.

use crate::api::{Api, Reply};
use crate::companion::Companion;
use crate::updater::Updater;
use crate::{shell, tray};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::{
    CoTaskMemPWSTR, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, WebResourceRequestedEventHandler, take_pwstr,
};
use windows::Win32::Foundation as com;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, IStream};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{Interface, PWSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::CreateSolidBrush;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, IDC_ARROW, IsIconic, LoadCursorW,
    LoadIconW, MB_ICONERROR, MB_OK, MINMAXINFO, MSG, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, WM_ACTIVATE,
    WM_APP, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_DPICHANGED, WM_GETMINMAXINFO, WM_SETFOCUS,
    WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows_sys::w;

/// Not a real address, and `.invalid` can never become one.
const HOME: &str = "https://pinkpoint.invalid/";
/// The page may only load what this app gives it.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
                      connect-src 'self'; base-uri 'none'; form-action 'none'";
const WM_REPLY: u32 = WM_APP + 1;
/// Tells the main window that this window came to the front.
pub const WM_IN_FRONT: u32 = WM_APP + 4;
const MIN_WIDTH: i32 = 900;
const MIN_HEIGHT: i32 = 600;

/// The open window, or 0.
static OPEN: AtomicIsize = AtomicIsize::new(0);
/// Prevents two windows while the first is still starting.
static STARTING: Mutex<()> = Mutex::new(());

struct Question {
    number: u64,
    method: String,
    path: String,
    body: Vec<u8>,
}

type Pending = (
    ICoreWebView2WebResourceRequestedEventArgs,
    ICoreWebView2Deferral,
);

struct Host {
    controller: ICoreWebView2Controller,
    environment: ICoreWebView2Environment,
    questions: Sender<Question>,
    replies: Receiver<(u64, Reply)>,
    pending: HashMap<u64, Pending>,
    count: u64,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
    static OWNER: Cell<HWND> = const { Cell::new(null_mut()) };
    static STARTED: Cell<bool> = const { Cell::new(false) };
    /// The user closed the window before the page was there.
    static CLOSING: Cell<bool> = const { Cell::new(false) };
}

/// Opens the window, or brings it to the front.
pub fn open(companion: Arc<Companion>, updater: Arc<Updater>, owner: HWND) {
    let window = OPEN.load(Ordering::SeqCst) as HWND;
    if !window.is_null() {
        // SAFETY: at worst the window has just closed, and then these calls do nothing.
        unsafe {
            if IsIconic(window) != 0 {
                ShowWindow(window, SW_RESTORE);
            }
            SetForegroundWindow(window);
        }
        return;
    }
    let api = Arc::new(Api::new(companion, updater, owner));
    let owner = owner as isize;
    thread::spawn(move || {
        let Ok(_alone) = STARTING.try_lock() else {
            return;
        };
        OWNER.set(owner as HWND);
        if run(api).is_err() {
            // SAFETY: both texts are static.
            unsafe {
                MessageBoxW(
                    null_mut(),
                    w!(
                        "The window needs Microsoft Edge WebView2, which did not start. \
                         The cursor and the panels keep working."
                    ),
                    w!("Pinkpoint"),
                    MB_OK | MB_ICONERROR,
                )
            };
        }
    });
}

fn run(api: Arc<Api>) -> webview2_com::Result<()> {
    // SAFETY: this thread is new, and pumps messages until the window closes.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
    let window = create_window();
    OPEN.store(window as isize, Ordering::SeqCst);
    let started = start(window, api);
    STARTED.set(true);
    if started.is_err() || CLOSING.get() {
        // SAFETY: our own window.
        unsafe { DestroyWindow(window) };
    }
    let mut message = MSG::default();
    // SAFETY: `message` is valid for every call.
    unsafe {
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    started
}

fn create_window() -> HWND {
    // SAFETY: names are static and `window_proc` has the right signature.
    unsafe {
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            // The page's own background, so nothing flashes white.
            hbrBackground: CreateSolidBrush(0x00_10_08_0b),
            lpszClassName: w!("PinkpointWindow"),
            ..Default::default()
        });
        let scaled = |value: i32| value * GetDpiForSystem() as i32 / 96;
        let width = scaled(1360).min(GetSystemMetrics(SM_CXSCREEN) * 9 / 10);
        let height = scaled(860).min(GetSystemMetrics(SM_CYSCREEN) * 9 / 10);
        let window = CreateWindowExW(
            0,
            w!("PinkpointWindow"),
            w!("Pinkpoint"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        let dark = 1i32;
        DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&raw const dark).cast(),
            4,
        );
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        window
    }
}

fn start(window: HWND, api: Arc<Api>) -> webview2_com::Result<()> {
    let handle = com::HWND(window);
    let folder = shell::data_folder().unwrap_or_default().join("WebView");
    let environment = {
        let (sender, receiver) = mpsc::channel();
        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                let folder = CoTaskMemPWSTR::from(folder.to_string_lossy().as_ref());
                // SAFETY: `folder` outlives the call.
                unsafe {
                    CreateCoreWebView2EnvironmentWithOptions(
                        None,
                        *folder.as_ref().as_pcwstr(),
                        None,
                        &handler,
                    )
                }
                .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |result, environment| {
                result?;
                let _ = sender.send(environment);
                Ok(())
            }),
        )?;
        received(&receiver)?
    };
    let controller = {
        let (sender, receiver) = mpsc::channel();
        let environment = environment.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| {
                // SAFETY: `handle` is our own window.
                unsafe { environment.CreateCoreWebView2Controller(handle, &handler) }
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |result, controller| {
                result?;
                let _ = sender.send(controller);
                Ok(())
            }),
        )?;
        received(&receiver)?
    };

    // SAFETY: plain calls on objects that live as long as the window.
    unsafe {
        let view = controller.CoreWebView2()?;
        let settings = view.Settings()?;
        settings.SetAreDevToolsEnabled(false)?;
        settings.SetAreDefaultContextMenusEnabled(false)?;
        settings.SetIsStatusBarEnabled(false)?;
        if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() {
            controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 0x0b,
                G: 0x08,
                B: 0x10,
            })?;
        }

        let mut token = 0;
        view.add_NavigationStarting(
            &NavigationStartingEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    let mut address = PWSTR::null();
                    args.Uri(&mut address)?;
                    if take_pwstr(address) != HOME {
                        args.SetCancel(true)?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        view.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|_, args| {
                args.map_or(Ok(()), |args| args.SetHandled(true))
            })),
            &mut token,
        )?;
        let everything = CoTaskMemPWSTR::from("*");
        view.AddWebResourceRequestedFilter(
            *everything.as_ref().as_pcwstr(),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )?;
        view.add_WebResourceRequested(
            &WebResourceRequestedEventHandler::create(Box::new(|_, args| {
                args.map_or(Ok(()), |args| ask(&args))
            })),
            &mut token,
        )?;

        let (questions, inbox) = channel();
        let (outbox, replies) = channel();
        start_workers(window, api, inbox, outbox);
        HOST.set(Some(Host {
            controller,
            environment,
            questions,
            replies,
            pending: HashMap::new(),
            count: 0,
        }));
        fit(window);
        let home = CoTaskMemPWSTR::from(HOME);
        view.Navigate(*home.as_ref().as_pcwstr())?;
        if GetForegroundWindow() == window {
            focus_page();
        }
    }
    Ok(())
}

fn received<T>(receiver: &Receiver<Option<T>>) -> webview2_com::Result<T> {
    receiver
        .recv()
        .ok()
        .flatten()
        .ok_or(webview2_com::Error::SendError)
}

/// A few threads, because the page asks for many pictures at once. They end with the window.
fn start_workers(
    window: HWND,
    api: Arc<Api>,
    inbox: Receiver<Question>,
    outbox: Sender<(u64, Reply)>,
) {
    let window = window as isize;
    let inbox = Arc::new(Mutex::new(inbox));
    for _ in 0..4 {
        let (api, inbox, outbox) = (api.clone(), inbox.clone(), outbox.clone());
        thread::spawn(move || {
            loop {
                let next = inbox.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok(question) = next else { return };
                let reply = api.answer(&question.method, &question.path, &question.body);
                if outbox.send((question.number, reply)).is_err() {
                    return;
                }
                // SAFETY: posts a plain message to our own window.
                unsafe { PostMessageW(window as HWND, WM_REPLY, 0, 0) };
            }
        });
    }
}

/// Hands a request of the page to the workers.
fn ask(args: &ICoreWebView2WebResourceRequestedEventArgs) -> windows::core::Result<()> {
    // SAFETY: the texts are freed by `take_pwstr`.
    let (method, address, body, deferral) = unsafe {
        let request = args.Request()?;
        let (mut method, mut address) = (PWSTR::null(), PWSTR::null());
        request.Method(&mut method)?;
        request.Uri(&mut address)?;
        let body = request
            .Content()
            .map(|body| read(&body))
            .unwrap_or_default();
        (
            take_pwstr(method),
            take_pwstr(address),
            body,
            args.GetDeferral()?,
        )
    };
    HOST.with_borrow_mut(|host| {
        let Some(host) = host else { return };
        host.count += 1;
        host.pending.insert(host.count, (args.clone(), deferral));
        // Any other address gets an empty path, which has no answer.
        let path = address
            .strip_prefix(HOME)
            .map_or(String::new(), |path| format!("/{path}"));
        let method = if path.is_empty() {
            "NONE".into()
        } else {
            method
        };
        let _ = host.questions.send(Question {
            number: host.count,
            method,
            path,
            body,
        });
    });
    Ok(())
}

fn read(stream: &IStream) -> Vec<u8> {
    let mut all = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let mut count = 0;
        // SAFETY: `buffer` has the size that is passed along.
        let result = unsafe {
            stream.Read(
                buffer.as_mut_ptr().cast::<c_void>(),
                buffer.len() as u32,
                Some(&mut count),
            )
        };
        if result.is_err() || count == 0 {
            return all;
        }
        all.extend_from_slice(&buffer[..count as usize]);
    }
}

/// Gives finished answers back to the page.
fn deliver() {
    loop {
        let next = HOST.with_borrow_mut(|host| {
            let host = host.as_mut()?;
            let (number, reply) = host.replies.try_recv().ok()?;
            let pending = host.pending.remove(&number)?;
            Some((host.environment.clone(), pending, reply))
        });
        // The calls below may bring in new requests, so nothing stays borrowed.
        let Some((environment, (args, deferral), reply)) = next else {
            return;
        };
        let (status, reason) = if reply.found {
            (200, "OK")
        } else {
            (404, "Not Found")
        };
        let kept = if reply.keep {
            "private, max-age=86400"
        } else {
            "no-store"
        };
        let headers = format!(
            "Content-Type: {}\r\nContent-Security-Policy: {POLICY}\r\n\
             X-Content-Type-Options: nosniff\r\nCache-Control: {kept}",
            reply.kind
        );
        let (reason, headers) = (
            CoTaskMemPWSTR::from(reason),
            CoTaskMemPWSTR::from(headers.as_str()),
        );
        // SAFETY: the stream copies the body, and the texts outlive the call.
        unsafe {
            let body = SHCreateMemStream(Some(&reply.body));
            if let Ok(response) = environment.CreateWebResourceResponse(
                body.as_ref(),
                status,
                *reason.as_ref().as_pcwstr(),
                *headers.as_ref().as_pcwstr(),
            ) {
                let _ = args.SetResponse(&response);
            }
            let _ = deferral.Complete();
        }
    }
}

/// Without this, the keyboard does nothing until the user clicks in the page.
fn focus_page() {
    let controller = HOST.with_borrow(|host| host.as_ref().map(|host| host.controller.clone()));
    if let Some(controller) = controller {
        // SAFETY: a plain call on a live object.
        let _ = unsafe { controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
    }
}

/// Makes the page as large as the window.
fn fit(window: HWND) {
    let controller = HOST.with_borrow(|host| host.as_ref().map(|host| host.controller.clone()));
    if let Some(controller) = controller {
        let mut area = RECT::default();
        // SAFETY: `area` is valid and `window` is our own.
        unsafe {
            GetClientRect(window, &mut area);
            let _ = controller.SetBounds(com::RECT {
                left: 0,
                top: 0,
                right: area.right,
                bottom: area.bottom,
            });
        }
    }
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_REPLY => deliver(),
        WM_SIZE => fit(window),
        WM_SETFOCUS => focus_page(),
        WM_ACTIVATE if wparam & 0xffff != 0 => {
            // SAFETY: posts a plain message to our own main window.
            unsafe { PostMessageW(OWNER.get(), WM_IN_FRONT, 0, 0) };
        }
        // WebView2 cannot be interrupted while it starts, so the window goes away after that.
        WM_CLOSE if !STARTED.get() => {
            CLOSING.set(true);
            // SAFETY: our own window.
            unsafe { ShowWindow(window, SW_HIDE) };
        }
        // SAFETY: for this message `lparam` points at a structure that we may change.
        WM_GETMINMAXINFO => unsafe {
            let dpi = windows_sys::Win32::UI::HiDpi::GetDpiForWindow(window).max(96) as i32;
            let info = &mut *(lparam as *mut MINMAXINFO);
            info.ptMinTrackSize.x = MIN_WIDTH * dpi / 96;
            info.ptMinTrackSize.y = MIN_HEIGHT * dpi / 96;
        },
        // SAFETY: for this message `lparam` points at the new position.
        WM_DPICHANGED => unsafe {
            let area = &*(lparam as *const RECT);
            SetWindowPos(
                window,
                null_mut(),
                area.left,
                area.top,
                area.right - area.left,
                area.bottom - area.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        },
        WM_DESTROY => {
            OPEN.store(0, Ordering::SeqCst);
            // Otherwise the panels could stay on the screen without a way to finish.
            // SAFETY: posts a plain number to our own main window.
            unsafe { PostMessageW(OWNER.get(), WM_COMMAND, tray::ID_PANELS_STAY, 0) };
            if let Some(host) = HOST.take() {
                // SAFETY: a plain call. The page and its processes end here.
                let _ = unsafe { host.controller.Close() };
            }
            // SAFETY: ends the message loop of this thread.
            unsafe { PostQuitMessage(0) };
        }
        // SAFETY: passes the parameters on unchanged.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, SelectObject,
    };
    use windows_sys::Win32::Storage::Xps::PrintWindow;
    use windows_sys::Win32::UI::WindowsAndMessaging::PW_RENDERFULLCONTENT;

    /// Saves pictures of the real window in `target/window`. Reads League, changes nothing.
    #[test]
    #[ignore = "opens a window for a few seconds"]
    fn shows_the_page() {
        let companion = Arc::new(Companion::new(null_mut(), true));
        let updater = Arc::new(Updater::new(null_mut(), companion.clone()));
        open(companion, updater, null_mut());
        thread::sleep(Duration::from_secs(7));
        let window = OPEN.load(Ordering::SeqCst) as HWND;
        assert!(!window.is_null(), "the window did not open");
        let mut area = RECT::default();
        // SAFETY: every pointer is valid, and everything created here is released.
        unsafe {
            GetClientRect(window, &mut area);
            let (width, height) = (area.right, area.bottom);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let mut bits = null_mut();
            let context = CreateCompatibleDC(null_mut());
            let bitmap = CreateDIBSection(context, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            let old = SelectObject(context, bitmap);
            // 1 is PW_CLIENTONLY.
            PrintWindow(window, context, 1 | PW_RENDERFULLCONTENT);
            let pixels =
                std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize);
            let mut picture = format!("P6 {width} {height} 255\n").into_bytes();
            for pixel in pixels.as_chunks::<4>().0 {
                picture.extend([pixel[2], pixel[1], pixel[0]]);
            }
            fs::create_dir_all("target/window").unwrap();
            fs::write("target/window/matches.ppm", picture).unwrap();
            let bright = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[1] > 200)
                .count();
            assert!(bright > 1000, "the page is empty");
            SelectObject(context, old);
            DeleteObject(bitmap);
            DeleteDC(context);
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
        thread::sleep(Duration::from_secs(1));
        assert_eq!(OPEN.load(Ordering::SeqCst), 0, "the window did not close");
    }

    #[test]
    #[ignore = "opens a window for a few seconds"]
    fn survives_closing_while_it_loads() {
        let companion = Arc::new(Companion::new(null_mut(), false));
        let updater = Arc::new(Updater::new(null_mut(), companion.clone()));
        for wait in [0, 20, 100, 300] {
            open(companion.clone(), updater.clone(), null_mut());
            while OPEN.load(Ordering::SeqCst) == 0 {
                thread::sleep(Duration::from_millis(1));
            }
            thread::sleep(Duration::from_millis(wait));
            let window = OPEN.load(Ordering::SeqCst) as HWND;
            // SAFETY: posts a plain message to our own window.
            unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
            let mut waited = 0;
            while OPEN.load(Ordering::SeqCst) != 0 || STARTING.try_lock().is_err() {
                thread::sleep(Duration::from_millis(50));
                waited += 1;
                assert!(waited < 200, "stuck after closing at {wait} ms");
            }
        }
    }
}
