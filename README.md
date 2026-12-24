# Pinkpoint

A tiny Windows app that makes your mouse cursor big and pink, so you stop losing it in the middle of a fight. Yellow and blue are there too.

![All cursors in pink, yellow and blue](docs/cursors.png)

- One small exe. No installer, no settings window, no admin rights, no internet access.
- Every cursor is 48x48.
- It sleeps until you need it.

## Use it

1. Download `Pinkpoint.exe` from the [releases page](https://github.com/wouternijenhuis/pinkpoint/releases) and run it.
2. Click the pink icon near the clock to change the colour, start it with Windows, or exit.
3. Press `Ctrl+Alt+P` to switch it on or off.

The exe is not signed, so Windows may show a SmartScreen warning. The release page lists its SHA-256 checksum.

Exiting puts your own cursors back. If the app was killed and the pink stays, start it and choose **Exit**.

## Games

Some games use the standard Windows cursors. Those turn pink with no extra delay.

Other games, League of Legends included, set their own cursor. For those, Pinkpoint draws its cursor on top in a separate window that ignores the mouse. League is on the list from the start. To add another game, open it, switch back to the desktop, click the pink icon and choose **Use in ...**.

The overlay has limits:

- The game must run in borderless or windowed mode. In League: `Esc`, **Video**, **Window Mode**, **Borderless**.
- It trails the real cursor by about a frame.
- While it shows, the game's own cursor is hidden through the Windows Magnification API.
- It cannot see when the game changes its cursor, for example over an enemy. Pick Point, Attack or Target in the menu and it keeps that shape.

**Anti-cheat:** Pinkpoint does not inject code, open the game's process, or change game files. I found no statement from Riot that allows or forbids cursor overlays, so using one is your own call.

Windows can scale cursors itself. They are exactly 48 pixels at the default mouse pointer size and 100% display scaling. Other settings have not been tested.

## Build

You need [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

`cargo test --lib` runs the quick tests. `cargo test --release --test smoke -- --ignored` drives the real app and takes over your mouse for about 15 seconds.

While you work on it, `.\scripts\dev.ps1` rebuilds and restarts the app after every change.

The artwork is in `assets/` as grey SVG files, and the app adds the colour. After changing it, redraw the picture above with `cargo run --example contact_sheet docs/cursors.png`.

## Licence

[MIT](LICENSE), artwork included. The cursors were drawn for this project. Pinkpoint is not connected to Riot Games or YoloMouse.
