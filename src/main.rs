#![windows_subsystem = "windows"]

#[cfg(windows)]
mod api;
#[cfg(windows)]
mod app;
#[cfg(windows)]
mod assets;
#[cfg(windows)]
mod companion;
#[cfg(windows)]
mod counter;
#[cfg(windows)]
mod gdi;
#[cfg(windows)]
mod http;
#[cfg(windows)]
mod lcu;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod panel;
#[cfg(windows)]
mod picture;
#[cfg(windows)]
mod saved;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod system;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod updater;
#[cfg(windows)]
mod window;

#[cfg(windows)]
fn main() {
    app::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Pinkpoint runs on Windows only.");
}
