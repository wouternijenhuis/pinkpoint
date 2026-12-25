# pinkpoint-stats

Counts League of Legends win rates, builds and counters from ranked solo and ARAM games, and writes them to
a file that Pinkpoint reads.

This is for your own private use, with your own Riot API key. It is not part of the public
Pinkpoint download, and Pinkpoint itself never uses your key.

## Get a key

1. Sign in at <https://developer.riotgames.com>.
2. Copy the development key on your dashboard (it lasts 24 hours), or register a personal
   application to get a personal key that keeps working. Riot's rules for your key apply.
3. Save only the key in `%LOCALAPPDATA%\Pinkpoint\riot-key.txt`.

The key is only sent to Riot's API, over HTTPS. It is never printed or written anywhere else. Do not
share the file.

## Run it with Pinkpoint

Build it in this folder, and put the program beside `Pinkpoint.exe`:

```
cargo build --release --locked
```

The program is then `target\release\pinkpoint-stats.exe`. Pinkpoint shows a switch for it under **Tier list**. While
that is on, it runs in the background and ends together with Pinkpoint.

## Run it by itself

```
cargo run --release --locked
cargo run --release --locked -- --platform na1 --tier GOLD --minutes 120
```

`--platform` is your server (default `euw1`), `--tier` is `IRON` to `DIAMOND` or `EMERALD_PLUS`
(default, Emerald and everything above it), and `--minutes` stops the run after that time. `--help`
lists the choices. Without a server and tier, an earlier count goes on, also when Pinkpoint starts it.

## What it counts

- Ranked solo games, and ARAM apart from those. One in four players is asked for ARAM.
- The last two patches together, until the newest has 30,000 ranked matches. Then only that one.
- Builds per lane opponent, by keystone and first finished item. A matchup shows from 20 games.
- Pairs of champions in the same team: bottom with support, and jungle with top and mid.
- The newest patch and the one before it beside each other, to see what changed.
- With `EMERALD_PLUS` also recent builds of Challenger and Grandmaster players. After one in eight
  players, one of them has a turn. Those matches do not count for the win rates.
- Nothing while League runs a game. It waits, so it does not use your connection.

## Speed

Riot limits a personal key to 100 requests per two minutes, and a match takes two. That is at most
about 34,000 matches a day, and in practice fewer. Expect a few days of running before the numbers
for less played champions and combinations mean much.

## Stop

Press Ctrl+C whenever you like, or use the switch in Pinkpoint. It saves first. It also saves every ten
minutes, so a crash costs little. After a restart it can wait up to two minutes, for Riot's limit. No match counts twice. The next run goes on at the start of the
group of players that this one was at, so it first checks some old matches for a few minutes.

One count is of one server and tier. To count another, delete `statistics-work.json` first.

## What it stores

In `%LOCALAPPDATA%\Pinkpoint`:

- `statistics.json`: the result that Pinkpoint reads. Totals per champion and role only.
- `top-builds.json`: up to 12 recent builds per champion and role from the top of the ladder, from
  the last 45 days. With the hour, patch, length in minutes, tier, LP, result, KDA, lane opponent,
  whether it is the player's main champion, runes, spells, items and skill order. Without a name,
  an account id or a match id. Old builds go away while it counts.
- `patch-changes.json`: what the newest patch changed in champions and items, from Riot's public
  Data Dragon files.
- `statistics-status.json`: whether it is counting, waiting or stopped.
- `statistics-work.json`: the raw totals, the ids of the matches already looked at, and how far
  through the player list the run is. Rare rune and item combinations are dropped,
  but it can still grow to tens of megabytes.

- `history-wanted.json` and `history-found.json`: only while you get your own older matches in
  Pinkpoint, after a click. The question has one of your matches and your account id, which stays on
  this computer. The answer has the numbers of up to 300 of your matches. Pinkpoint then deletes it.

Apart from your own question, the files contain no player names or account ids. Arena and augments
are not counted.
