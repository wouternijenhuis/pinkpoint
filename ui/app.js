// Which page is open, and when it is drawn again.

import { app, main, h, api, say, tell, empty } from "./core.js";
import * as now from "./now.js";
import * as matches from "./matches.js";
import * as champions from "./champions.js";
import * as tiers from "./tiers.js";
import * as builds from "./builds.js";
import * as progress from "./progress.js";
import * as players from "./players.js";
import * as accounts from "./accounts.js";
import * as settings from "./settings.js";
import { leavePlan } from "./plan.js";

const PAGES = [
  ["now", "Now", "M3 11l9-8 9 8M5 9.5V20h5v-6h4v6h5V9.5"],
  ["matches", "Matches", "M4 6h16M4 12h16M4 18h10"],
  ["champions", "Champions", "M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6zM9 11h1M14 11h1M10 15h4"],
  ["tiers", "Tier list", "M5 20V10M12 20V4M19 20v-7"],
  ["builds", "Runes & items", "M12 3l8 9-8 9-8-9zM12 8v8M9 12h6"],
  ["progress", "Progress", "M4 19h16M5 15l4-5 4 3 6-8M15 5h4v4"],
  ["players", "Players", "M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM3 20c0-3.5 2.5-5.5 6-5.5s6 2 6 5.5M16 4.5a3.5 3.5 0 0 1 0 6.5M18 15c2 .7 3 2.5 3 5"],
  ["settings", "Settings", "M4 7h9M17 7h3M4 17h3M11 17h9M15 5v4M9 15v4"],
];

const route = () => {
  const [page, ...rest] = location.hash.slice(1).split("/");
  return PAGES.some(([id]) => id === page) ? [page, ...rest] : ["now"];
};

const tools = { draw: () => draw(), turnOn, refresh, openPlayer, goHome };

/* Rail */

function drawRail() {
  const [page] = route();
  const text = now.moment(app.live);
  const newer = app.live?.update;
  const link = ([id, label, path], index) => h("a", { href: `#${id}`, id: `rail-${id}`, "aria-current": id === page ? "page" : null, title: `Alt+${index + 1}` },
    h("svg", { viewBox: "0 0 24 24", "aria-hidden": "true" }, h("path", { d: path })), h("span", null, id === "now" && text ? text : label, id === "now" && h("time", { "aria-hidden": "true" })), id === "now" && text && h("span", { className: "point", "aria-hidden": "true" }),
    id === "settings" && newer && [h("span", { className: "point", "aria-hidden": "true" }), h("span", { className: "hidden" }, `, version ${newer} is ready`)]);
  const state = { on: "League is open", closed: "League is closed", off: "Companion is off" }[app.playing?.state] || "";
  const state_ = JSON.stringify([page, text, state, newer, app.me?.puuid, app.me?.name, app.me?.icon, app.playing?.accounts?.length]);
  const rail = document.getElementById("rail");
  // Only this text changes each second, so nobody loses the focus or a click.
  const time = () => { rail.querySelector("time").textContent = now.left() && ` ${now.left()}`; };
  if (rail.dataset.shown === state_) return time();
  rail.dataset.shown = state_;
  const kept = rail.contains(document.activeElement) && document.activeElement.id;
  rail.replaceChildren(...[accounts.button()].filter(Boolean), ...PAGES.slice(0, -1).map(link), h("span", { className: "grow" }), link(PAGES.at(-1), PAGES.length - 1), h("p", { className: "state" }, state));
  time();
  if (kept) document.getElementById(kept)?.focus();
}

/* Pages */

let shown = "";

function draw() {
  const [page, id, more] = route();
  const same = shown === location.hash;
  const kept = document.activeElement?.id;
  const scroll = [main.scrollTop, main.querySelector(".keep")?.scrollTop];
  if (!same) {
    if (shown === "#settings") settings.left();
    now.forget();
    leavePlan();
    delete main.dataset.moment;
    if (page === "matches" && shown !== "" && (id || more)) matches.show(id ? Number(id) : null, more);
    else if (page === "matches" && id) matches.show(Number(id));
    main.scrollTop = 0;
    main.classList.remove("enter");
    void main.offsetWidth;
    main.classList.add("enter");
  }
  shown = location.hash;
  drawRail();
  ({ now: () => now.draw(tools), matches: () => matches.draw(tools), champions: () => champions.draw(tools, id, more), tiers: () => tiers.draw(tools, id), players: () => players.draw(tools), builds: () => builds.draw(tools), progress: () => progress.draw(tools), settings: () => settings.draw(tools) })[page]();
  if (same) {
    main.scrollTop = scroll[0];
    const list = main.querySelector(".keep");
    if (list && scroll[1]) list.scrollTop = scroll[1];
    if (kept && kept !== "main") document.getElementById(kept)?.focus({ preventScroll: true });
  }
}

/* Other players */

/** Goes up with every page and player, so a late answer cannot replace a newer choice. */
let asked = 0;

async function openPlayer(puuid) {
  if (puuid === app.me?.puuid) {
    goHome();
    location.hash = "#matches";
    return;
  }
  if (accounts.isOwn(puuid)) return accounts.choose(puuid);
  tell("Loading the player…", true);
  const mine = ++asked;
  const answer = await api(`profile/${encodeURIComponent(puuid)}`);
  if (mine !== asked) return tell("");
  if (answer?.private) return tell("This player hides their profile in League");
  if (!answer) return tell(app.playing?.state === "on" ? "League does not show this player" : "This player is not saved yet. Open League to see them");
  tell("");
  app.other = answer;
  matches.reset();
  await players.loadFollowed();
  if (mine !== asked) return;
  if (location.hash === "#matches") draw();
  else location.hash = "#matches";
  say(`Profile of ${answer.name}`);
  main.focus();
}

function goHome() {
  asked++;
  app.other = null;
  matches.reset();
  draw();
  main.focus();
}

/* Staying up to date */

async function turnOn() {
  await api("settings", { name: "companion", value: true });
  await refresh();
}

let profileBefore = "";
let refreshed = 0;

async function refresh() {
  const mine = ++refreshed;
  const answer = await api("profile");
  if (!answer || mine !== refreshed) return;
  const view = await accounts.view(answer);
  if (mine !== refreshed) return;
  const text = JSON.stringify([answer, view === answer ? null : view]);
  const nameless = !Object.keys(app.catalog).length;
  if (text === profileBefore && !nameless) return;
  const switched = app.playing && app.playing.state !== answer.state;
  const another = app.me && (app.me.puuid !== view.puuid || app.me.all !== view.all);
  const waited = JSON.stringify(app.me?.waiting) !== JSON.stringify(view.waiting);
  accounts.tellSent(app.playing, answer);
  profileBefore = text;
  app.me = view;
  app.playing = answer;
  if (another) {
    if (app.other) goHome();
    matches.reset();
  }
  if (switched || nameless) {
    app.catalog = await api("catalog") || app.catalog;
    if (mine !== refreshed) return void (profileBefore = "");
  }
  drawRail();
  const [page] = route();
  if (page === "now" || page === "progress" || (page === "builds" && (switched || waited)) || another || (page === "settings" && switched) || (!app.other && (page === "matches" || page === "champions")) || (nameless && page !== "settings")) draw();
}

accounts.onPick(async () => {
  await refresh();
  if (app.other) goHome();
  say(`${app.me.name} is shown`);
  document.getElementById("account")?.focus();
});

async function look() {
  const live = await api("live");
  if (!live) return;
  const over = app.live?.kind === "game" && live.kind !== "game";
  const began = ["draft", "loading", "game"].includes(live.kind) && app.live?.kind !== live.kind;
  app.live = live;
  // The game is about the account that plays it.
  if ((began || over) && accounts.follow()) refresh();
  now.follow(live);
  drawRail();
  if (live.show_update) location.hash = "#settings";
  if (route()[0] === "now") now.draw(tools);
  if (over) refresh();
  if (began) tiers.loadStatistics().then((all) => { if (all?.matches && route()[0] === "now") { now.forget(); now.draw(tools); } });
}

addEventListener("hashchange", () => {
  asked++;
  if (route()[0] === "now" && app.other) {
    app.other = null;
    matches.reset();
  }
  draw();
});
addEventListener("keydown", (event) => {
  if (event.altKey && PAGES[event.key - 1]) {
    event.preventDefault();
    location.hash = `#${PAGES[event.key - 1][0]}`;
  } else if (event.key === "Escape" && !document.querySelector(":popover-open")) {
    if (route()[0] === "matches" && matches.closeDetail()) return;
    if (app.other) goHome();
    else if (route()[0] === "champions" && route()[1]) location.hash = "#champions";
  }
});

main.replaceChildren(empty("Loading your matches…"));
await Promise.all([refresh(), look(), tiers.loadStatistics()]);
now.forget();
draw();
setInterval(() => {
  if (document.hidden) return;
  look();
  if (route()[0] === "settings") settings.follow(tools);
}, 1000);
// Looks more often while there is no League or something waits for it, so a change shows up quickly.
let passed = 0;
setInterval(() => {
  passed += 2;
  if (document.hidden || (app.playing?.state === "on" && Object.keys(app.catalog).length && !app.playing.waiting?.some((one) => !one.problem) && passed < 10)) return;
  passed = 0;
  refresh();
}, 2000);
