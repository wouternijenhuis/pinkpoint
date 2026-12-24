# Pinkpoint

A tiny Windows app that makes your mouse cursor big and pink in games, so you stop losing it in the middle of a fight. Outside your games, Windows keeps its normal cursors. Yellow and blue are there too.

![Arrow, sword, circle and "no" sign in pink, yellow and blue, and in the opposite colours](docs/in-game.png)

Left: over the ground, over an enemy, attack-move, and when you cannot attack. Right: the same while you target champions only.

- One small exe. No installer, no login, no ads, no admin rights. It never goes online itself.
- An optional [League companion](#league-companion) with your matches, ranks and runes.
- Every cursor is 64x64.
- It sleeps until you need it.

## Use it

1. Download `Pinkpoint.exe` from the [releases page](https://github.com/wouternijenhuis/pinkpoint/releases) and run it.
2. Click the pink icon near the clock to open the window. Right-click it for the menu, where you can change the colour, start it with Windows, or exit.
3. Press `Ctrl+Alt+P` to switch it on or off.

The exe is not signed, so Windows may show a SmartScreen warning. The release page lists its SHA-256 checksum.

Leaving the game or exiting puts your own cursors back. If the app was killed and the pink stays, start it and choose **Exit**.

## Games

Pinkpoint only works in the games on its list. League of Legends is on it from the start. To add another game, open it, switch back to the desktop, right-click the pink icon and choose **Use in ...**.

Some games use the standard Windows cursors. Those turn pink with no extra delay.

Other games, League included, set their own cursor. For those, Pinkpoint draws its cursor on top in a separate window that ignores the mouse. It follows League's own changes: a sword over enemies, a "no" sign when you cannot attack, a circle for attack-move, and the opposite colour while you target champions only.

The overlay has limits:

- The game must run in borderless or windowed mode. In exclusive fullscreen you may see no cursor at all. In League: `Esc`, **Video**, **Window Mode**, **Borderless**.
- It trails the real cursor by about a frame.
- While it shows, the game's own cursor is hidden through the Windows Magnification API.
- It recognises League's cursors by how they look. In other games it may miss a change or pick the wrong shape. The shape you pick in the menu is used for the game's normal cursor.

**Anti-cheat:** Pinkpoint does not inject code, open the game's process, or change game files. I found no statement from Riot that allows or forbids cursor overlays, so using one is your own call.

Windows can scale cursors itself. They are exactly 64 pixels at the default mouse pointer size and 100% display scaling. Other settings have not been tested.

## League companion

Off by default. Click the pink icon and choose **Turn on League companion**. It uses the account that is open in the League client, so there is no login.

- **Matches:** your ranks and match history by day. Select a match for the gold difference, dragons, Barons and towers, your runes by name, and all ten players. Click a player to see their recent matches, as far as League shows them.
- **Champions:** win rate, KDA, CS and damage per champion.

- **Champion select:** a panel beside the League client, and the **Live** page, show the rune pages that Riot recommends for your champion and role. Click one to use it. Pinkpoint saves it with a name such as "Malphite - Arcane Comet" and replaces that page the next time. It leaves your other pages alone, and its own page too once you rename it. If you have no room for a new page, nothing changes.
- **In game:** a small panel shows your CS, KDA and gold, and when Dragon and Baron come back. The timers count from the kills that the game announces, on normal Summoner's Rift only. The mouse goes straight through the panel.
- **Lolalytics:** while you have a champion, the menu and the **Live** page can open its page in your browser, with your lane opponent once the game has started.

League only gives the last 20 matches. Pinkpoint keeps the ones it has seen in `%LOCALAPPDATA%\Pinkpoint`, so the list grows and you can read it while League is closed. LP per match appears for games that end while Pinkpoint runs.

The window uses Microsoft Edge WebView2, which is part of Windows 11. Its page loads nothing from the internet. WebView2 itself is a Microsoft component with its own updates.

It asks League itself, through the two services that the client and the game run on your own computer. Riot does not officially support other apps using the client's service, so a League update can break the rune panel.

## Build

You need [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

`cargo test --lib` runs the quick tests. `cargo test --bin pinkpoint -- --ignored` draws the panels into `target/panel`, opens the window for a few seconds and reads from a running League client. `cargo test --release --test smoke -- --ignored` drives the real app and takes over your mouse for about 15 seconds.

While you work on it, `.\scripts\dev.ps1` rebuilds and restarts the app after every change.

The artwork is in `assets/` as grey SVG files, and the app adds the colour. After changing it, redraw the picture above with `cargo run --example contact_sheet docs/in-game.png`.

## Licence

[MIT](LICENSE), artwork included. The cursors were drawn for this project. Pinkpoint is not connected to Riot Games or YoloMouse.
