# Pinkpoint

A tiny Windows app that makes your mouse cursor big and pink in games, so you stop losing it in the middle of a fight. Outside your games, Windows keeps its normal cursors. Yellow and blue are there too.

![Arrow, sword, circle and "no" sign in pink, yellow and blue, and in the opposite colours](docs/in-game.png)

Left: over the ground, over an enemy, attack-move, and when you cannot attack. Right: the same while you target champions only.

- One small exe. No installer, no settings window, no admin rights, no internet access.
- Every cursor is 64x64.
- It sleeps until you need it.

## Use it

1. Download `Pinkpoint.exe` from the [releases page](https://github.com/wouternijenhuis/pinkpoint/releases) and run it.
2. Click the pink icon near the clock to change the colour, start it with Windows, or exit.
3. Press `Ctrl+Alt+P` to switch it on or off.

The exe is not signed, so Windows may show a SmartScreen warning. The release page lists its SHA-256 checksum.

Leaving the game or exiting puts your own cursors back. If the app was killed and the pink stays, start it and choose **Exit**.

## Games

Pinkpoint only works in the games on its list. League of Legends is on it from the start. To add another game, open it, switch back to the desktop, click the pink icon and choose **Use in ...**.

Some games use the standard Windows cursors. Those turn pink with no extra delay.

Other games, League included, set their own cursor. For those, Pinkpoint draws its cursor on top in a separate window that ignores the mouse. It follows League's own changes: a sword over enemies, a "no" sign when you cannot attack, a circle for attack-move, and the opposite colour while you target champions only.

The overlay has limits:

- The game must run in borderless or windowed mode. In exclusive fullscreen you may see no cursor at all. In League: `Esc`, **Video**, **Window Mode**, **Borderless**.
- It trails the real cursor by about a frame.
- While it shows, the game's own cursor is hidden through the Windows Magnification API.
- It recognises League's cursors by how they look. In other games it may miss a change or pick the wrong shape. The shape you pick in the menu is used for the game's normal cursor.

**Anti-cheat:** Pinkpoint does not inject code, open the game's process, or change game files. I found no statement from Riot that allows or forbids cursor overlays, so using one is your own call.

Windows can scale cursors itself. They are exactly 64 pixels at the default mouse pointer size and 100% display scaling. Other settings have not been tested.

## Build

You need [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

`cargo test --lib` runs the quick tests. `cargo test --release --test smoke -- --ignored` drives the real app and takes over your mouse for about 15 seconds.

While you work on it, `.\scripts\dev.ps1` rebuilds and restarts the app after every change.

The artwork is in `assets/` as grey SVG files, and the app adds the colour. After changing it, redraw the picture above with `cargo run --example contact_sheet docs/in-game.png`.

## Licence

[MIT](LICENSE), artwork included. The cursors were drawn for this project. Pinkpoint is not connected to Riot Games or YoloMouse.
