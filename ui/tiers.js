// Win rates of all champions, from the user's own count with the `stats` program.

import { main, h, api, picture, championName, thousands, tabs, ROLES, meter, day, tabPanel, art, percent } from "./core.js";

let data = null;
let role = "TOP";
let all = false;
let order = { by: "score", down: true };

export const statistics = () => data;
/** With fewer games a percentage says nothing. */
export const enough = (games) => games >= 30;

export async function loadStatistics() {
  data = await api("statistics") || data;
  return data;
}

/** Few games are pulled towards 50%, so a lucky start does not lead the list. */
const steady = (one) => (one.wins + 50) / (one.games + 100);
const LETTERS = [["S", 0.53], ["A", 0.515], ["B", 0.5], ["C", 0.485], ["D", 0]];

export function rows(of = role) {
  return Object.entries(data?.champions || {}).filter(([, roles]) => roles[of]?.games > 0).map(([id, roles]) => {
    const one = roles[of];
    const score = steady(one);
    return { id: Number(id), name: championName(id), games: one.games, wins: one.wins, score, win: one.wins / one.games, pick: one.games / data.matches, ban: (data.bans?.[id] || 0) / data.matches,
      letter: LETTERS.find(([, least]) => score >= least)[0] };
  });
}

export const source = () => h("p", { className: "quiet small" }, `Patch ${data.patch} · ${thousands(data.matches)} ranked games · ${data.tier[0]}${data.tier.slice(1).toLowerCase()} on ${data.platform.toUpperCase()} · counted by you, updated ${day(data.updated).toLowerCase()}`);

export function howTo() {
  return h("div", { className: "panel" }, h("h2", null, "Collect your own statistics"),
    h("p", null, "Riot allows a personal key for your own use, so these numbers come from a small program that you run yourself. Pinkpoint only reads its result."),
    h("ol", { className: "stack" }, [["1. Get a personal key at ", "developer.riotgames.com"], ["2. Save only the key in ", "%LOCALAPPDATA%\\Pinkpoint\\riot-key.txt"], ["3. In the folder of Pinkpoint's source code, open stats and run ", "cargo run --release --locked"]]
      .map(([text, code]) => h("li", null, text, h("code", null, code)))),
    h("p", { className: "quiet" }, "The list fills while it runs. Expect a few days before rare champions mean something. You can stop and go on at any time."));
}

export async function draw() {
  await loadStatistics();
  if (location.hash.slice(1) !== "tiers") return;
  render();
}

function render() {
  if (!data?.matches) return void main.replaceChildren(h("div", { className: "page plain" }, h("h1", null, "Tier list"), howTo()));
  const change = (key, value) => { if (key === "role") role = value; else all = value; render(); };
  const list = rows();
  const shown = list.filter((one) => all || enough(one.games));
  const best = list.filter((one) => enough(one.games)).sort((a, b) => b.score - a.score).slice(0, 3);
  const way = order.down ? -1 : 1;
  shown.sort((a, b) => order.by === "name" ? way * a.name.localeCompare(b.name) : way * (a[order.by] - b[order.by]) || b.games - a.games);
  const heads = [["score", "Tier"], ["name", "Champion"], ["win", "Win rate"], ["pick", "Picked"], ["ban", "Banned"], ["games", "Games"]];
  const kept = document.activeElement?.id;
  main.replaceChildren(h("div", { className: "page plain" },
    h("div", null, h("h1", null, "Tier list"), source()),
    h("div", { className: "row apart" }, tabs("role", Object.entries(ROLES), role, (value) => change("role", value)),
      h("label", { className: "tick" }, h("input", { id: "all", type: "checkbox", checked: all, onchange: (event) => change("all", event.target.checked) }), "Show champions with under 30 games")),
    tabPanel("role", role, best.length === 3 && h("div", { className: "stars" }, best.map((one) => h("a", { className: "star", href: `#champions/${one.id}/builds` }, art(one.id), h("div", null, h("div", { className: "row apart" }, h("div", null, h("p", { className: "title cut" }, one.name), h("p", { className: "quiet" }, `Tier ${one.letter} · ${thousands(one.games)} games`)), h("p", null, h("span", { className: "huge" }, percent(one.wins, one.games)), h("span", { className: "quiet" }, " won"))))))),
      shown.length ? h("div", { className: "panel wide" }, h("table", null, h("thead", null, h("tr", null, heads.map(([key, text]) => h("th", { scope: "col", "aria-sort": order.by === key ? (order.down ? "descending" : "ascending") : null },
      h("button", { id: `sort-${key}`, onclick: () => { order = { by: key, down: order.by === key ? !order.down : key !== "name" }; render(); } }, text, order.by === key && (order.down ? " ↓" : " ↑")))))),
    h("tbody", null, shown.map((one) => h("tr", { className: "go" }, h("td", null, enough(one.games) ? h("span", { className: `tier ${"SA".includes(one.letter) ? "top" : ""}` }, one.letter) : h("span", { className: "quiet" }, "–")),
      h("td", null, h("div", { className: "who" }, picture("champion", one.id, "face middle"), h("a", { className: "link", href: `#champions/${one.id}/builds` }, one.name))),
      h("td", null, enough(one.games) ? [h("b", null, `${(one.win * 100).toFixed(1)}%`), meter((one.win - 0.4) * 5, "won")] : `${one.wins} of ${one.games}`),
      h("td", null, `${(one.pick * 100).toFixed(1)}%`), h("td", null, `${(one.ban * 100).toFixed(1)}%`), h("td", null, thousands(one.games))))))) : h("p", { className: "quiet" }, `No champion has 30 games in this role yet. ${list.length ? "Tick the box to see them anyway." : ""}`)),
    h("p", { className: "quiet small" }, "The tier follows the win rate. A champion with few games is counted closer to 50%, so luck does not put it on top. The bars start at 40%.")));
  if (kept) document.getElementById(kept)?.focus();
}
