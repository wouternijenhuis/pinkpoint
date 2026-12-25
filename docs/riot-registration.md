# Registering with Riot

Riot wants every product for players to be registered, also if it only talks to the League client on the player's own PC. Riot asks which functions of the client an app uses, and for what. This page has the texts to send.

There are two products, because Riot wants one registration per project and does not allow a personal key in a public app:

| Product | For whom | Key |
|---|---|---|
| **Pinkpoint** | Everybody | None. It only talks to League on the same PC |
| **Pinkpoint statistics** | The developer and a few friends | Personal key |

## How to send it

1. Log in at <https://developer.riotgames.com> with your own Riot account.
2. Choose **Register Product**. For the first product, choose the kind for a larger audience. If the form only offers products with a key, write in the description that no key is needed.
3. Paste the texts below. Send the statistics as a second product, as a **personal** project.
4. Never put a key in this repository, a chat or a screenshot.

## Pinkpoint

**Name:** Pinkpoint

**Address:** <https://github.com/wouternijenhuis/pinkpoint>

**Description**

> Pinkpoint is a free, open-source Windows app for League of Legends players. It makes the mouse cursor larger, and it has an optional companion that is off until the player switches it on. The companion shows the player's own matches, rank history and champion results, helps in champion select with Riot's own recommended runes and several ideas for picks and bans, and shows small panels during a game.
>
> It has no ads, no account, no server and no payments. All data stays on the player's PC. It does not use a Riot API key. It reads the League Client API and the Live Client Data API on the same PC. It does not read the game's memory, inject code or change game files.
>
> The player can look up others by Riot ID, on the ladders that the client has, or with a click in a finished match. The app then shows the rank, champion mastery and last 20 matches of that player, as far as the client shows them, but no custom games and no profiles that are set to private. The player can keep a list of players to follow on their own PC. None of this is offered for people whose names League hides. A button opens the page of the player's champion and lane opponent on Lolalytics in the browser.
>
> The download contains no win rates. A separate program in the repository can count them from ranked and ARAM matches with a user's own personal key. If a user puts it beside the app, the app can start and stop it and shows its file. After a click the app also asks it for the numbers of the user's own older matches, and opens those through the client. A user can also open the file of a friend. Augments and Arena items are not counted. From that count the app shows win rates and builds per champion, role and lane opponent, pairs of champions, differences between the last two patches, and recent builds of Challenger and Grandmaster players without saying who played. In ARAM champion select it shows the win rate of each champion on the bench, without advice which one to take.
>
> The ideas for picks and bans always give a choice of several champions with reasons, or nothing, from the player's own results and totals per champion. The app guesses the role of each enemy champion from where that champion is usually played. It uses only champions, never who the other players are.
>
> It changes something in the client only after a click: runes, summoner spells, item sets, a bench swap in ARAM, and the answer to a found match. It never picks, bans or accepts by itself. It does not show names that League hides.
>
> The panels in the game show the player's own CS, KDA and gold beside their own average, the skill order, item set and notes that the player chose before the game, and when Dragon and Baron appear. Those times are counted from kills that the game announces to everyone. It shows no enemy cooldowns.

### Functions of the League client

| Function | What for |
|---|---|
| `GET /lol-gameflow/v1/gameflow-phase`, `/session` | What to show: lobby, champion select, game or result |
| `GET /lol-summoner/v1/current-summoner` | Name and icon of the player |
| `GET /lol-summoner/v2/summoners/puuid/{puuid}`, `/summoners?ids=...` | Names in the player's own lobby and on the ladder, and a player that the user opens |
| `GET /lol-summoner/v1/alias/lookup` | Finds a player by Riot ID, after a click |
| `GET /lol-ranked/v1/apex-leagues/{queue}/{tier}` | The Challenger, Grandmaster and Master ladders |
| `GET /lol-ranked/v1/current-ranked-stats`, `/ranked-stats/{puuid}`, `/current-lp-change-notification` | Rank and LP over time, and the rank of a player that the user opens |
| `GET /lol-match-history/v1/products/lol/{puuid}/matches`, `/games/{id}`, `/game-timelines/{id}` | Match list and details of the player, with what went well and what cost them after the match, and of a player that the user opens |
| `GET /lol-champion-mastery/v1/local-player/champion-mastery`, `/{puuid}/champion-mastery` | Mastery of the player, and of a player that the user opens |
| `GET /lol-lobby/v2/lobby` | Who is in the lobby |
| `GET /lol-matchmaking/v1/ready-check`, `POST .../accept`, `POST .../decline` | Shows a found match, and answers after a click |
| `GET /lol-champ-select/v1/session` | Teams, bans and the timer. Names are not read |
| `GET /lol-champ-select/v1/pickable-champion-ids` | So that it suggests only champions that the player can pick |
| `PATCH /lol-champ-select/v1/session/my-selection` | Sets summoner spells after a click |
| `POST /lol-champ-select/v1/session/bench/swap/{champion}` | Swaps in ARAM after a click |
| `GET /lol-perks/v1/recommended-pages/...`, `/styles`, `/inventory`, `/pages`, `/pages/{id}` | Riot's recommended runes, and room for a page |
| `POST /lol-perks/v1/pages`, `PUT /pages/{id}`, `PUT /currentpage` | Saves runes after a click. Replaces only the page that Pinkpoint made |
| `GET` and `PUT /lol-item-sets/v1/item-sets/{id}/sets` | Shows item sets, and saves one after a click. The player's own sets stay as they are |
| `GET /lol-patch/v1/game-version`, `/lol-game-data/assets/...` | Names, texts and pictures |

### Functions of the running game

`GET /liveclientdata/activeplayer`, `playerlist`, `gamestats` and `eventdata`: the player's own numbers, the scoreboard, and announced Dragon and Baron kills.

### Questions for Riot

> 1. May the app show the total price of the items of each lane opponent beside the player's own? All items are on the scoreboard of the game.
> 2. May it count down until an inhibitor comes back, from the announced moment that it fell?
> 3. May it show rank and recent results of players on the loading screen, only for players whose names the game shows?
> 4. May it save Riot's recommended runes by itself when the player locks a champion, if the player switched that on?

> 5. May it show win rates of the champions on the bench in ARAM champion select?
> 6. May the private statistics keep recent builds of Challenger and Grandmaster players, without names or match numbers?

Pinkpoint does none of the first four today. The last two are in the app, but show nothing until a user adds the counting program with their own key or, for the bench, opens the file of a friend.

## Pinkpoint statistics

**Name:** Pinkpoint statistics

**Description**

> A private program that counts win rates of champions, runes, items and matchups from ranked and ARAM matches, for the developer and a few friends. It uses the ranked lists and match data of the Riot API within the limits of a personal key. It counts pairs of champions and compares patches too. It also keeps up to 12 recent builds per champion and role from Challenger and Grandmaster matches, with the hour, patch, length, tier, LP, result, KDA, lane opponent, runes, spells, items and skill order, but without names, account ids or match numbers. For that it asks for the champion mastery of players on those ladders. Otherwise it stores only totals. When the user asks for it, it also gets the numbers of up to 300 of the user's own matches, so that the app can open them through the client. The result is not published. Its source code is public, and anybody else who runs it needs their own key. The Pinkpoint app contains no win rates and no key, and only starts this program, if a user added it, and shows the file that it made. The developer gives that file to a few friends by hand.

## After sending

New League features go into a public release only after Riot has answered. Riot has said that its rules and the functions for personal keys will change, so check them again before each public release.
