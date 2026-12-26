# Pinkpoint

A tiny Windows app that makes your mouse cursor big and pink in games, so you stop losing it in the middle of a fight. Outside your games, Windows keeps its normal cursors. Yellow and blue are there too.

![Arrow, sword, circle and "no" sign in pink, yellow and blue, and in the opposite colours](docs/in-game.png)

Left: over the ground, over an enemy, attack-move, and when you cannot attack. Right: the same while you target champions only.

- One small exe. No installer, no login, no ads, no admin rights. It goes online only to [update itself](#updates).
- An optional [League companion](#league-companion) with your matches, champion select, live game, runes and item sets.
- Every cursor is 64x64.
- It sleeps until you need it.

## Use it

1. Download `Pinkpoint.exe` from the [releases page](https://github.com/wouternijenhuis/pinkpoint/releases) and run it.
2. Click the pink icon near the clock to open the window. Right-click it for the menu, where you can change the colour, start it with Windows, or exit.
3. Press `Ctrl+Alt+P` to switch it on or off.

The exe is not signed, so Windows may show a SmartScreen warning. The release page lists its SHA-256 checksum.

Leaving the game or exiting puts your own cursors back. If the app was killed and the pink stays, start it and choose **Exit**.

## Updates

Once a day Pinkpoint asks GitHub whether there is a newer version. If there is, you get one message, and **Settings** shows what is new with an **Update** button. One click downloads it, checks its SHA-256 checksum and restarts Pinkpoint. Your settings and matches stay. It never updates by itself, and not during a game. With the League companion on, champion select counts too.

Like any website, GitHub sees your internet address. Pinkpoint sends nothing about you or League there. Switch off **Look for updates once a day** and it asks only when you press **Check now**.

Version 0.2.0 and older cannot update themselves, so download the new one once.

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

- **Now** follows you. At home it shows your rank, tonight's matches, your LP over time and your champions. In a lobby it shows the group, with large buttons for the ready check. After that come champion select, the running game and the match that just ended.
- **Champion select:** both teams, bans and the timer, with the rune pages that Riot recommends. One button saves runes and summoner spells in League. Pinkpoint names its page, for example "Malphite - Arcane Comet", and replaces only that page the next time. It leaves your other pages alone, and its own page too once you rename it.
- **Pick and ban ideas:** also in champion select, in modes with roles. Several champions, each with its reason: your own results in that role, the matchup, your team's damage and, with [your own statistics](#your-own-statistics), everybody's win rates. Pinkpoint also guesses which role each enemy plays, to find your lane opponent. You can correct it.
- **While the game loads:** your results in the matchup, your plan and your notes for it.
- **In game:** your CS per minute beside your own average, KDA, gold, vision, skills and the scoreboard. [Small panels](#panels-in-the-game) show the rest on top of the game.
- **Matches:** gold, experience, CS, kills and objectives on one timeline with a map, all ten players, their damage and their runes. Click a player to see their recent matches, as far as League shows them.
- **After a match:** what went well and what cost you, on Summoner's Rift: CS and gold against your lane opponent, deaths, vision and objectives. Most have a link to that moment on the timeline. It is counted from the match and from your own average, only for you, and it says when things happened, not why.
- **Progress:** your last ten matches against the ten before, per role and champion, what often comes back, and your own goals.
- **Champions:** your results over time, lane opponents, items, runes and all abilities.
- **Runes & items:** make a rune page or an item set and save it in League. Pinkpoint changes only the sets that it made.
- **Players:** find anybody on your server by Riot ID, or in the Challenger, Grandmaster and Master ladders. You see their ranks, champions and recent matches, as far as League shows them. Follow a player to find them back, for example a pro. Custom games and profiles that somebody hides are not shown.
- **Tier list, duos, patch changes, builds and counters:** only after you collect your own statistics, see below.
- **Lolalytics:** while you have a champion, a button opens its page in your browser, with your lane opponent as soon as that is clear.

Pinkpoint changes something in League only when you click. It never accepts a match, picks or bans a champion, or shows names that League hides. It also does not look up the rank or recent matches of the players in your game, because Riot has not allowed that.

Every account you log in to while Pinkpoint runs is saved on this PC. The button at the top left switches between them, or shows them all together. While League is closed you still see full matches, mastery, item sets, the ladder and players you opened, each as it was last time. Runes and item sets that you save then wait, and go into League when that same account opens. Under **Settings** you can remove an account with everything saved about it.

League only gives the last 20 matches. Pinkpoint keeps the ones it has seen in `%LOCALAPPDATA%\Pinkpoint`, so the list grows and you can read it while League is closed. While you count [your own statistics](#your-own-statistics), **Get older matches** under the list asks Riot for up to 300, with your key. That sends the number of one of your matches, and then your account number, to Riot only. LP per match, your LP over time, and the order of your items and skills exist only for games played while Pinkpoint runs.

The window uses Microsoft Edge WebView2, which is part of Windows 11. Its page loads nothing from the internet. WebView2 itself is a Microsoft component with its own updates.

It asks League itself, through the two services that the client and the game run on your own computer. Riot does not officially support other apps using the client's service, so a League update can break the companion.

### Panels in the game

Each panel has its own switch, size and see-through level under **Settings**, and you can drag it to another place. The mouse goes straight through. They need borderless or windowed mode.

- **Your numbers:** CS, KDA and gold, with your own average on Summoner's Rift.
- **Dragon and Baron:** counted from the kills that the game announces, on Summoner's Rift only. In Swiftplay it shows Elder Dragon and the first Baron, because Riot publishes no other times for that mode.
- **Skill order, item set and notes:** what you chose yourself for this champion, with your level marked and a tick at each item you carry. Notes can be about one lane opponent. Choose them in champion select, or on the page of a champion under **For the game**. They stay the same during a game: Pinkpoint does not tell you what to buy or do next.

`Ctrl+Alt+H` hides or shows all of them, and `Ctrl+Alt+N` only your notes. You can choose other keys. Pinkpoint takes these keys only while the game is in front.

### Your own statistics

League has no win rates for everybody. The separate program in [`stats/`](stats/README.md) counts them from ranked and ARAM matches with your own Riot key. That gives you:

- **Tier list** per role and for ARAM. In ARAM champion select, the bench shows how often each champion wins.
- **Duos:** champions that win together in the bottom lane, or with the jungler, and how you do with the people you play with.
- **Patch changes:** who wins or is picked more or less than in the patch before, and what Riot changed in base stats, cooldowns, costs, ranges and items. Most damage changes are only in Riot's patch notes, one click away.
- **Builds and counters** per champion, with its best partners. Choose a lane opponent to see what wins most against that champion. Champion select offers the same build once your opponent is clear. **Top players** has recent builds of Challenger and Grandmaster players one by one, without saying who played.

The program is for your own use and is not in the download. Put it beside Pinkpoint and you can switch it on under **Tier list**. It then counts while Pinkpoint runs, and waits while you play. Expect a few days of counting before rare champions mean something.

You can give the result to a friend, who opens it under **Tier list**. It has only totals, nothing about players.

## Build

You need [Rust](https://rustup.rs) on Windows:

```
cargo build --release
```

`cargo test --lib` runs the quick tests. `cargo test --bin pinkpoint -- --ignored` draws the panels into `target/panel`, opens the window for a few seconds and reads from a running League client. `cargo test --release --test smoke -- --ignored` drives the real app and takes over your mouse for about 15 seconds.

To release a version, raise it in `Cargo.toml`, add its part to `CHANGELOG.md`, merge that into `main` and run `.\scripts\release.ps1`. GitHub then tests, builds and publishes it as a pre-release, and every Pinkpoint finds it within a day.

While you work on it, `.\scripts\dev.ps1` rebuilds and restarts the app after every change.

The artwork is in `assets/` as grey SVG files, and the app adds the colour. After changing it, redraw the picture above with `cargo run --example contact_sheet docs/in-game.png`.

## Licence

[MIT](LICENSE), artwork included. The cursors were drawn for this project. Pinkpoint is not connected to YoloMouse.

Pinkpoint isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc.
