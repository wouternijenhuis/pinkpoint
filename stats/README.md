# pinkpoint-stats

Counts League of Legends win rates, builds and counters from ranked solo games, and writes them to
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

## Run

From this folder:

```
cargo run --release --locked
cargo run --release --locked -- --platform na1 --tier GOLD --minutes 120
```

`--platform` is your server (default `euw1`), `--tier` is `IRON` to `DIAMOND` (default `EMERALD`),
and `--minutes` stops the run after that time. `--help` lists the choices.

## Speed

Riot limits a personal key to 100 requests per two minutes, and a match takes two. That is at most
about 34,000 matches a day, and in practice fewer. Expect a few days of running before the numbers
for less played champions and combinations mean much.

## Stop

Press Ctrl+C whenever you like. At most the last 25 matches are lost, and no match counts twice. The next
run goes on at the start of the group of players that this one was at, so it first checks some old
matches for a few minutes. A new patch starts the count again.

One count is of one server and tier. To count another, delete `statistics-work.json` first.

## What it stores

In `%LOCALAPPDATA%\Pinkpoint`:

- `statistics.json`: the result that Pinkpoint reads. Totals per champion and role only.
- `statistics-work.json`: the raw totals, the ids of the matches already looked at, and how far
  through the player list the run is. Rare rune and item combinations are dropped to keep it small.

Neither file contains player names, account ids or anything else about players. Arena and augments
are not counted.
