// Win rates of all champions, from the user's own count with the `stats` program.

import { app, main, h, api, counted, wins, rate, count, kda, kdaText, sum, panel, patchName, tell, picture, championName, thousands, tabs, ROLES, meter, day, tabPanel, art, percent } from "./core.js";
import { duos } from "./duos.js";
import { patches, loadChanges } from "./patch.js";

const VIEWS = [["list", "Champions"], ["duos", "Duos"], ["patch", "Patch changes"]];

let data = null;
let view = "list";
let tools = null;
let role = "TOP";
let all = false;
let order = { by: "score", down: true };

export const statistics = () => data;
/** With fewer games a percentage says nothing. */
export const enough = (games) => games >= 30;

/** Roles, and ARAM where nobody has one. */
export const PLACES = { ...ROLES, ARAM: "ARAM" };

export async function loadStatistics() {
  // The builds page has to know whether the counter is there, too.
  const [answer, found] = await Promise.all([api(`statistics/${data?.version || 0}`), counter ? null : api("counter")]);
  counter ||= found;
  if (!answer || answer.same) return data;
  for (const [id, places] of Object.entries(answer.aram?.champions || {})) if (places.ANY) (answer.champions[id] ||= {}).ARAM = places.ANY;
  return data = answer;
}

/** Few games are pulled towards 50%, so a lucky start does not lead the list. */
export const steady = (one) => (one.wins + 50) / (one.games + 100);
/** The choices of a role, most played first, or those that win most if enough players took them. */
/** The build that wins most against one lane opponent, in the form of a role. What is not known for this opponent comes from all games and is marked with `everybody`. */
export function bestAgainst(id, role, rival) {
  const all = data?.champions?.[id]?.[role];
  const one = rival > 0 && all?.matchups?.[rival];
  if (!one) return null;
  const usual = (kind) => sorted(all, "rate")[kind].map((choice) => ({ ...choice, everybody: true }));
  return { games: one.games, wins: one.wins, late: all.late, ...Object.fromEntries(["runes", "spells", "start", "boots", "core", "skills"].map((kind) => [kind, one[kind].length ? one[kind] : usual(kind)])) };
}

export function sorted(all, by) {
  if (by !== "rate") return all;
  const order = (list) => {
    const usual = (one) => enough(one.games) && one.games >= all.games / 20;
    return [...list.filter(usual).sort((a, b) => steady(b) - steady(a)), ...list.filter((one) => !usual(one))];
  };
  return { ...all, ...Object.fromEntries(["runes", "spells", "start", "boots", "core", "late", "skills"].map((kind) => [kind, order(all[kind] || [])])) };
}

const LETTERS = [["S", 0.53], ["A", 0.515], ["B", 0.5], ["C", 0.485], ["D", 0]];

export function rows(of = role) {
  return Object.entries(data?.champions || {}).filter(([, roles]) => roles[of]?.games > 0).map(([id, roles]) => {
    const one = roles[of];
    const score = steady(one);
    return { id: Number(id), name: championName(id), games: one.games, wins: one.wins, score, win: one.wins / one.games, pick: one.games / total(of), ban: (data.bans?.[id] || 0) / data.matches,
      letter: LETTERS.find(([, least]) => score >= least)[0] };
  });
}

const TIER = { EMERALD_PLUS: "Emerald and higher" };
export const source = (place) => h("p", { className: "quiet small" }, `Patch ${(data.patches || [data.patch]).map(patchName).join(" and ")} · ${thousands(total(place))} ${place === "ARAM" ? "ARAM" : "ranked"} games · ${TIER[data.tier] || data.tier[0] + data.tier.slice(1).toLowerCase()} on ${data.platform.toUpperCase()} · ${data.shared ? "from a file" : "counted by you"}, updated ${day(data.updated).toLowerCase()}`);
const total = (place) => (place === "ARAM" ? data.aram?.matches : data.matches) || 0;

export function howTo() {
  return h("div", { className: "panel" }, h("h2", null, "Collect your own statistics"),
    h("p", null, "Riot allows a personal key for your own use, so these numbers come from a small program that you run yourself. Pinkpoint only reads its result."),
    counter?.installed ? h("p", null, here() ? "It needs your own Riot key first. Then switch it on above." : ["Switch it on under ", h("a", { className: "link", href: "#tiers" }, "Tier list"), "."])
      : h("ol", { className: "stack" }, [["1. Get a personal key at ", "developer.riotgames.com"], ["2. Save only the key in ", KEY], ["3. In the folder of Pinkpoint's source code, open stats and run ", "cargo run --release --locked"]]
        .map(([text, code]) => h("li", null, text, h("code", null, code)))),
    h("p", { className: "quiet" }, "The list fills while it runs. The most played champions are useful after about two days, and a steady list takes about two weeks. You can stop and go on at any time."));
}

const here = () => location.hash.slice(1).split("/")[0] === "tiers";

/* The program that counts */

const KEY = "%LOCALAPPDATA%\\Pinkpoint\\riot-key.txt";
let counter = null;
let timer = 0;

function doing() {
  const { key, wanted, running, state } = counter;
  if (!key) return ["Get a key at developer.riotgames.com and save only the key in ", h("code", null, KEY), ". Never share it."];
  if (!wanted) return [running ? "Stopping. It saves first." : "Off. What was counted stays."];
  if (state === "refused") return ["Your key does not work, or it has expired. A development key lasts 24 hours. Save a new one, and it goes on by itself."];
  if (!running) return [state === "failed" ? "It stopped because of an error. It tries again every minute." : "Starting…"];
  return [{ resting: "Starts within two minutes, because Riot limits how much it may ask.", paused: "Waiting until your game is over.", offline: "No answer from Riot. It keeps trying." }[state] || "Counting. It pauses by itself during a game."];
}

function counting() {
  if (!counter?.installed) return null;
  const line = h("p", { className: "quiet small", id: "counter-state", role: "status" }, doing());
  return h("label", { className: "setting panel" }, h("span", null, h("span", { className: "strong" }, "Count matches while Pinkpoint runs"), line),
    h("input", { type: "checkbox", role: "switch", id: "counting", checked: counter.wanted, onchange: async (event) => {
      if (!await api("settings", { name: "counting", value: event.target.checked })) tell("This did not save. Try again");
      await follow();
    } }));
}

/** Only the line about the program changes, so nothing jumps. */
async function follow() {
  clearTimeout(timer);
  const before = JSON.stringify(counter);
  counter = await api("counter") || counter;
  if (!here()) return;
  timer = setTimeout(follow, 5000);
  const line = document.getElementById("counter-state");
  if (!line) return;
  // Also after a choice that was not saved.
  document.getElementById("counting").checked = counter.wanted;
  if (JSON.stringify(counter) !== before) line.replaceChildren(...doing());
}

function sharing() {
  const send = async (path, body, done) => {
    if (!await api(path, body)) return tell(done ? "This file has no usable win rates. Nothing changed" : "There is no file yet");
    if (!done) return;
    tell(done);
    await draw(tools, view);
  };
  const pick = h("input", { type: "file", id: "friend", className: "hidden", accept: ".json", tabindex: -1, "aria-hidden": "true", onchange: async () => {
    const [file] = pick.files;
    if (!file) return;
    const text = await file.text();
    // So that the same file can be chosen again.
    pick.value = "";
    let all = null;
    try { all = JSON.parse(text); } catch { /* The answer below tells it. */ }
    await send("statistics", all || {}, "These win rates come from the file now");
  } });
  return h("section", { className: "stack" }, h("h2", null, "Share with a friend"), h("p", { className: "quiet" }, data?.shared ? `You see the win rates from a file.${data.own ? " Your own count is kept, but not shown." : ""}` : "The file has only totals per champion, nothing about players. Riot allows this for a small group, so do not put it online."),
    h("div", { className: "row" }, (data?.shared ? data.own : data?.matches > 0) && h("button", { id: "show-file", className: "button", onclick: () => send("statistics/show", {}) }, "Show my file"),
      h("button", { id: "open-friend", className: "button", onclick: () => pick.click() }, "Open a friend's file"), pick,
      data?.shared && h("button", { id: "own", className: "button", onclick: () => send("statistics/own", {}, "The file is gone") }, "Stop using the file")));
}

export async function draw(given, wanted) {
  tools = given;
  view = VIEWS.some(([id]) => id === wanted) ? wanted : "list";
  [counter] = await Promise.all([api("counter"), loadStatistics(), view === "patch" && loadChanges()]);
  if (!here()) return;
  render();
  clearTimeout(timer);
  timer = setTimeout(follow, 2000);
}

const views = () => tabs("tiers", VIEWS, view, (value) => { location.hash = `#tiers/${value}`; });

/** The user's own matches in ARAM, above the list of all champions there. */
function ownAram() {
  const games = counted(app.me?.matches || []).filter((game) => game.queue === 450);
  if (!games.length) return null;
  const minutes = Math.max(1, sum(games, "length") / 60);
  const groups = [...Map.groupBy(games, (game) => game.champion)].sort((a, b) => b[1].length - a[1].length).slice(0, 6);
  return panel("Your ARAM", h("p", null, h("b", null, `${rate(wins(games), games.length)} won`), ` · ${count(games.length, "match")} · ${kdaText(kda(games))} · ${thousands(sum(games, "damage") / minutes)} damage per minute`),
    h("ul", { className: "lines two" }, groups.map(([id, list]) => h("li", null, picture("champion", id, "face middle"), h("a", { className: "link grow", href: `#champions/${id}` }, championName(id)), h("span", { className: "quiet" }, `${rate(wins(list), list.length)} won`)))));
}

function render() {
  const kept = document.activeElement?.id;
  if (view === "list") list();
  else main.replaceChildren(h("div", { className: "page plain" }, h("div", null, h("h1", null, "Tier list"), view === "duos" && data?.matches > 0 && source("TOP")), views(),
    tabPanel("tiers", view, view === "duos" ? duos(data, tools, render) : patches(data, render))));
  if (kept) document.getElementById(kept)?.focus({ preventScroll: true });
}

function list() {
  if (role === "ARAM" && !data?.aram?.matches) role = "TOP";
  if (!data?.matches) return void main.replaceChildren(h("div", { className: "page plain" }, h("h1", null, "Tier list"), views(), ownAram(), counting(), counter?.installed && counter.key ? h("p", { className: "quiet" }, "The first win rates appear a few minutes after it starts. The most played champions are useful after about two days.") : howTo(), sharing()));
  const change = (key, value) => { if (key === "role") { role = value; if (order.by === "ban") order.by = "score"; } else all = value; render(); };
  const rated = rows();
  const shown = rated.filter((one) => all || enough(one.games));
  const best = rated.filter((one) => enough(one.games)).sort((a, b) => b.score - a.score).slice(0, 3);
  const way = order.down ? -1 : 1;
  shown.sort((a, b) => order.by === "name" ? way * a.name.localeCompare(b.name) : way * (a[order.by] - b[order.by]) || b.games - a.games);
  const heads = [["score", "Tier"], ["name", "Champion"], ["win", "Win rate"], ["pick", "Picked"], ["ban", "Banned"], ["games", "Games"]].filter(([key]) => key !== "ban" || role !== "ARAM");
  main.replaceChildren(h("div", { className: "page plain" },
    h("div", null, h("h1", null, "Tier list"), source(role)), views(), counting(),
    h("div", { className: "row apart" }, tabs("role", Object.entries(data.aram?.matches ? PLACES : ROLES), role, (value) => change("role", value)),
      h("label", { className: "tick" }, h("input", { id: "all", type: "checkbox", checked: all, onchange: (event) => change("all", event.target.checked) }), "Show champions with under 30 games")),
    tabPanel("role", role, (role === "ARAM" || !data.aram?.matches) && ownAram(), best.length === 3 && h("div", { className: "stars" }, best.map((one) => h("a", { className: "star", href: `#champions/${one.id}/builds` }, art(one.id), h("div", null, h("div", { className: "row apart" }, h("div", null, h("p", { className: "title cut" }, one.name), h("p", { className: "quiet" }, `Tier ${one.letter} · ${thousands(one.games)} games`)), h("p", null, h("span", { className: "huge" }, percent(one.wins, one.games)), h("span", { className: "quiet" }, " won"))))))),
      shown.length ? h("div", { className: "panel wide" }, h("table", null, h("thead", null, h("tr", null, heads.map(([key, text]) => h("th", { scope: "col", "aria-sort": order.by === key ? (order.down ? "descending" : "ascending") : null },
      h("button", { id: `sort-${key}`, onclick: () => { order = { by: key, down: order.by === key ? !order.down : key !== "name" }; render(); } }, text, order.by === key && (order.down ? " ↓" : " ↑")))))),
    h("tbody", null, shown.map((one) => h("tr", { className: "go" }, h("td", null, enough(one.games) ? h("span", { className: `tier ${"SA".includes(one.letter) ? "top" : ""}` }, one.letter) : h("span", { className: "quiet" }, "–")),
      h("td", null, h("div", { className: "who" }, picture("champion", one.id, "face middle"), h("a", { className: "link", href: `#champions/${one.id}/builds` }, one.name))),
      h("td", null, enough(one.games) ? [h("b", null, `${(one.win * 100).toFixed(1)}%`), meter((one.win - 0.4) * 5, "won")] : `${one.wins} of ${one.games}`),
      h("td", null, `${(one.pick * 100).toFixed(1)}%`), role !== "ARAM" && h("td", null, `${(one.ban * 100).toFixed(1)}%`), h("td", null, thousands(one.games))))))) : h("p", { className: "quiet" }, `No champion has 30 games in this role yet. ${rated.length ? "Tick the box to see them anyway." : ""}`)),
    h("p", { className: "quiet small" }, "The tier follows the win rate. A champion with few games is counted closer to 50%, so luck does not put it on top. The bars start at 40%."), sharing()));
}
