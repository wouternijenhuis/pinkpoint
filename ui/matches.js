// The list of matches with the details of one beside it.

import { app, main, small, h, api, tell, picture, person, championName, queueName, count, clock, time, perMinute, ratio, kdaText, kda, wins, losses, tone, signed, day, counted, itemRow, select, scene, rankText, record, nothingYet, thousands, ownerOf, savedLine } from "./core.js";
import { accountOf } from "./accounts.js";
import { matchView } from "./match.js";
import { followButton } from "./players.js";

let filters = { queue: "", champion: "", custom: false };
let selected = null;
let reading = false;
let again = () => {};
const details = new Map();

export function show(id, champion) {
  // An old filter could hide the match that has to open.
  if (champion || id) filters = { queue: "", champion: champion ? String(champion) : "", custom: false };
  selected = id ?? null;
  reading = Boolean(id) && small.matches;
}

export function reset() {
  filters = { queue: "", champion: "", custom: false };
  selected = null;
  reading = false;
}

const filtered = () => (person()?.matches || []).filter((game) =>
  (filters.custom || !game.custom || game.id === selected)
  && (!filters.queue || queueName(game.queue) === filters.queue)
  && (!filters.champion || String(game.champion) === filters.champion));

/** Which account played, when all of them are shown. */
const account = (game) => game.owner && accountOf(game.owner)?.name;

/** What a match is called for somebody who cannot see the row. */
export const spoken = (game) => [game.result, Number.isInteger(game.lp) && `${signed(game.lp)} LP`, championName(game.champion),
  account(game) && `on ${account(game)}`, game.versus > 0 && `against ${championName(game.versus)}`, queueName(game.queue),
  `${count(game.kills, "kill")}, ${count(game.deaths, "death")}, ${count(game.assists, "assist")}`,
  `${perMinute(game)} CS per minute`, `${Math.round(game.length / 60)} minutes`, `${day(game.at)} ${time(game.at)}`].filter(Boolean).join(", ");

export const setup = (game) => h("div", { className: "setup", "aria-hidden": "true" },
  picture("spell", game.spells?.[0], "spell"), picture("rune", game.keystone, "rune"),
  picture("spell", game.spells?.[1], "spell"), picture("style", game.style, "style"));

export const outcome = (game) => h("p", { className: "cut" }, h("span", { className: `strong ${tone(game.result)}` }, game.result),
  Number.isInteger(game.lp) && h("span", null, ` ${signed(game.lp)} LP`));

const side = (game) => ({ Win: "won", Loss: "lost" })[game.result] || "";

function row(game) {
  const played = game.result !== "Remake";
  return h("li", {
    className: `match ${side(game)}`, role: "option", id: `match-${game.id}`, "aria-label": spoken(game),
    "aria-selected": String(game.id === selected), tabindex: game.id === selected ? "0" : "-1", onclick: () => choose(game.id, true),
  },
    picture("champion", game.champion, "face"), setup(game),
    h("div", { className: "cut" }, outcome(game), h("p", { className: "quiet small cut" }, game.owner ? `${queueName(game.queue)} · ${account(game)}` : `${queueName(game.queue)} · ${clock(game.length)} · ${time(game.at)}`)),
    h("div", { className: "end" }, h("p", { className: "strong" }, `${game.kills} / ${game.deaths} / ${game.assists}`),
      played && h("p", { className: "quiet small" }, `${perMinute(game)} CS/min`)),
    itemRow(game.items));
}

/** Used on the first page, where a row is a link. */
export function recentRow(game) {
  return h("a", { className: `match ${side(game)} link-row`, href: `#matches/${game.id}`, "aria-label": spoken(game) },
    picture("champion", game.champion, "face"), setup(game),
    h("div", { className: "cut" }, outcome(game), h("p", { className: "quiet small cut" }, [queueName(game.queue), account(game)].filter(Boolean).join(" · "))),
    h("div", null, h("p", { className: "strong" }, `${game.kills} / ${game.deaths} / ${game.assists}`), h("p", { className: "quiet small" }, kdaText(ratio(game.kills, game.deaths, game.assists)))),
    h("div", { className: "rate" }, h("p", null, perMinute(game)), h("p", { className: "quiet small" }, "CS/min")),
    itemRow(game.items),
    h("div", { className: "end" }, h("p", null, clock(game.length)), h("p", { className: "quiet small" }, day(game.at) === "Today" ? time(game.at) : day(game.at))));
}

export function draw(tools) {
  again = tools.draw;
  if (!person()?.matches?.length && !app.other) return void main.replaceChildren(nothingYet(tools.turnOn));
  const games = filtered();
  if (!games.some((game) => game.id === selected)) {
    selected = games[0]?.id ?? null;
    reading = false;
  }
  const groups = [];
  for (const game of games) {
    const label = day(game.at);
    if (groups.at(-1)?.label !== label) groups.push({ label, games: [] });
    groups.at(-1).games.push(game);
  }
  const all = person().matches;
  const visible = all.filter((game) => filters.custom || !game.custom);
  const queues = [...new Set(visible.map((game) => queueName(game.queue)))].sort();
  if (filters.queue && !queues.includes(filters.queue)) queues.push(filters.queue);
  const picked = [...new Set(all.map((game) => game.champion))].map((id) => [id, championName(id)]).sort((a, b) => a[1].localeCompare(b[1]));
  const set = (key) => (value) => { filters[key] = value; again(); };
  const list = games.length
    ? h("div", { className: "rows keep", role: "listbox", "aria-label": "Matches", onkeydown: keys }, groups.map((group, index) => {
      const some = counted(group.games);
      return h("div", { role: "group", "aria-labelledby": `day-${index}` },
        h("div", { className: "day", role: "presentation" }, h("h2", { id: `day-${index}`, role: "presentation" }, group.label),
          some.length > 0 && h("p", { className: "quiet small" }, `${wins(some)}W ${losses(some)}L · ${kdaText(kda(some))}`)),
        h("ul", { role: "presentation" }, group.games.map(row)));
    }))
    : h("div", { className: "empty" }, h("h2", null, all.length ? "No matches with these filters" : "League shows no recent matches of this player"),
      all.length > 0 && h("button", { className: "button", onclick: () => { filters = { queue: "", champion: "", custom: filters.custom }; again(); } }, "Clear filters"));
  const listing = h("section", { className: "list", "aria-label": "Match list" },
      app.other && header(tools),
      h("div", { className: "filters" },
        select("queue", "Queue", [["", "All queues"], ...queues.map((one) => [one, one])], filters.queue, set("queue")),
        select("champion", "Champion", [["", "All champions"], ...picked], filters.champion, set("champion")),
        all.some((game) => game.custom) && h("label", { className: "tick" }, h("input", {
          type: "checkbox", id: "custom", checked: filters.custom, onchange: (event) => set("custom")(event.target.checked),
        }), "Custom games")),
      list, !app.other && !app.me.all && games.length > 0 && older(tools));
  // An open match stays as it is, with its place and its tab, while the list is drawn again.
  const open = document.getElementById("browse");
  if (open) open.querySelector(".list").replaceWith(listing);
  else main.replaceChildren(h("div", { id: "browse", className: "browse" }, listing, h("section", { className: "detail", "aria-label": "Match details", tabindex: "-1" })));
  setReading(reading);
  drawDetail(tools);
}

let counter = null;

/** League lists only the last 20 matches. Riot knows more, for somebody with an own key. */
function older(tools) {
  const place = h("div", { className: "older" });
  const fill = () => {
    if (!counter) return;
    const left = app.me.older;
    const can = counter.running && app.me.state === "on";
    const told = app.me.older_told;
    const resting = app.me.older_resting;
    const text = left ? app.me.state === "on" ? `Fetching older matches, ${left} to go. This stops while you play.` : `${count(left, "older match")} to go. Open League to get them.`
      : counter.asked ? can ? "Asking Riot for older matches. This can take a few minutes." : "Riot is asked for older matches as soon as counting runs."
      : resting ? `League did not send ${count(resting, "older match")}. Pinkpoint tries again within the hour.`
      : told === false ? "Riot did not tell your older matches. Try again later."
      : told ? "Riot was asked for your older matches, up to 300. The ones that League still opens are here."
      : can ? "League lists only your last 20 matches. With your own key, Riot tells the older ones."
      : "League lists only your last 20 matches. Pinkpoint keeps every match it has seen.";
    place.replaceChildren(h("p", { id: "older-state", className: "quiet small", role: "status", tabindex: "-1" }, text),
      can && !left && !counter.asked ? h("button", { id: "older", className: "button", onclick: async () => {
        if (!await api("older", {})) return tell("This did not work. Try again");
        await look();
        document.getElementById("older-state")?.focus();
        tools.refresh();
      } }, told ? "Look again" : "Get older matches") : "");
  };
  const look = async () => {
    counter = await api("counter");
    fill();
    // The list is only drawn again when the matches change.
    if (counter?.asked) setTimeout(() => { if (place.isConnected) look(); }, 5000);
  };
  fill();
  look();
  return place;
}

let mastery = { of: "", all: null };

/** The champions somebody else has the most points on. */
function mastered(puuid) {
  const place = h("div", { className: "items wrap" });
  const fill = () => place.replaceChildren(...(mastery.all || []).slice(0, 6).map((one) => h("a", { href: `#champions/${one.champion}`, title: `${championName(one.champion)}, ${thousands(one.points)} mastery points`, "aria-label": `${championName(one.champion)}, ${thousands(one.points)} mastery points` }, picture("champion", one.champion, "face middle"))));
  if (mastery.of === puuid) fill();
  else api(`mastery/${puuid}`).then((all) => {
    if (!all || app.other?.puuid !== puuid) return;
    mastery = { of: puuid, all };
    fill();
  });
  return place;
}

/** Whose matches these are, if they are not the user's own. */
function header(tools) {
  const { puuid, name, tag, icon, ranks } = app.other;
  return h("div", { className: "filters" }, picture("profile", icon, "face"),
    h("div", { className: "grow" }, h("h1", { className: "big cut" }, name), h("p", { className: "quiet small cut" }, `#${tag}`)),
    followButton({ puuid, name, tag, icon }, again), h("button", { className: "button", onclick: tools.goHome }, "Back to me"), savedLine(app.other.saved_at),
    h("p", { className: "small quiet" }, ranks.filter((rank) => rank.tier).map((rank) => `${rank.name} ${rankText(rank)}, ${rank.lp} LP, ${record(rank)}`).join(" · ") || "Unranked"), mastered(puuid));
}

function choose(id, open) {
  selected = id;
  for (const one of main.querySelectorAll(".match")) {
    const current = one.id === `match-${id}`;
    one.setAttribute("aria-selected", String(current));
    one.tabIndex = current ? 0 : -1;
    if (current) {
      one.focus({ preventScroll: true });
      one.scrollIntoView({ block: "nearest" });
    }
  }
  if (open && small.matches) setReading(true);
  drawDetail();
  if (reading) main.querySelector(".back")?.focus();
}

/** On a small window the details cover the list. */
function setReading(on) {
  reading = on;
  document.getElementById("browse")?.classList.toggle("reading", on);
}

/** Returns whether there was something to close. */
export function closeDetail() {
  if (!reading || !small.matches) return false;
  setReading(false);
  document.getElementById(`match-${selected}`)?.focus();
  return true;
}

function keys(event) {
  const games = filtered();
  const at = games.findIndex((game) => game.id === selected);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: games.length - 1, PageDown: at + 8, PageUp: at - 8 }[event.key];
  if (event.key === "Enter" || event.key === " ") choose(selected, true);
  else if (to !== undefined) choose(games[Math.max(0, Math.min(games.length - 1, to))].id, false);
  else return;
  event.preventDefault();
}

/** The full match from League, or `null` if it did not send it. */
export async function load(id, puuid) {
  const key = `${id}/${puuid}`;
  if (!details.has(key)) {
    const answer = await api(`match/${Math.floor(id)}/${puuid}`);
    if (!answer) return null;
    // League makes the timeline some time after the game. Without it, the match is asked for again.
    const age = Date.now() - (person()?.matches?.find((game) => game.id === id)?.at || 0);
    if (answer.lead.length < 2 && age < 3 * 3600000) return answer;
    details.set(key, answer);
  }
  return details.get(key);
}

let tools = null;
let asked = 0;

async function drawDetail(given) {
  tools = given || tools;
  const place = main.querySelector(".detail");
  const line = person()?.matches?.find((game) => game.id === selected);
  if (!place) return;
  if (!line) {
    delete place.dataset.shown;
    delete place.dataset.match;
    return void place.replaceChildren();
  }
  const shows = JSON.stringify([line.id, line.lp, line.build, Boolean(line.moments), ownerOf(line)]);
  if (place.dataset.shown === shows) return;
  const mine = ++asked;
  const back = h("button", { className: "button back", onclick: closeDetail }, "Back to matches");
  const top = (match) => scene(line.champion, "low", back, h("div", null,
    h("div", null, h("h1", null, championName(line.champion)),
      h("p", null, h("span", { className: `strong ${tone(line.result)}` }, line.result), Number.isInteger(line.lp) && h("b", null, ` ${signed(line.lp)} LP`),
        ` · ${queueName(line.queue)} · ${clock(line.length)} · ${day(line.at)} ${time(line.at)}`))));
  // The art stays while only the details are filled in.
  const head = `${line.id}/${line.lp}/${ownerOf(line)}`;
  if (place.dataset.match !== head) {
    place.dataset.match = head;
    place.replaceChildren(top(), h("div", { className: "body", "aria-busy": "true" }, h("p", { className: "quiet" }, "Loading the match…")));
    place.scrollTop = 0;
  }
  const match = await load(line.id, ownerOf(line));
  if (mine !== asked || !place.isConnected) return;
  if (match) place.dataset.shown = shows;
  else delete place.dataset.shown;
  const live = app.playing.state === "on";
  place.lastElementChild.replaceWith(h("div", { className: "body" }, match ? matchView(match, line, tools) : [
    h("h2", null, "The full match is not available"),
    h("p", { className: "quiet" }, live ? "League did not send it. Try again in a moment." : "This match is not saved in full yet. Pinkpoint fetches it the next time this account opens in League."),
    live && h("div", null, h("button", { className: "button", onclick: () => drawDetail() }, "Try again"))]));
}
