// What the newest patch did: to the win rates of the user's own count, and to champions and items.

import { h, api, picture, championName, patchName, points, panel, select, thousands, ROLES } from "./core.js";
import { PLACES } from "./tiers.js";

const SHOWN = 8;
/** Under this a percentage jumps too much to compare. */
const FEWEST = 100;
/** How many times what luck usually does. Luck alone gives this about 1 in 300 times. */
const RARE = 3;

let place = "";
let changes = null;

/** How far two shares lie apart, measured in what luck usually does. */
function apart([wins, games], [before, all]) {
  const both = (wins + before) / (games + all);
  return Math.abs(wins / games - before / all) / Math.sqrt(both * (1 - both) * (1 / games + 1 / all) || 1);
}

/** Champions that win or are picked clearly more or less than in the patch before. */
export function movers(change, where) {
  const board = where === "ARAM" ? "aram" : "ranked";
  const [now, before] = [change.now[board], change.before[board]];
  const win = [], pick = [];
  if (Math.min(now.matches, before.matches) < FEWEST) return { win, pick };
  const nothing = { games: 0, wins: 0 };
  for (const id of new Set([...Object.keys(now.champions), ...Object.keys(before.champions)])) {
    for (const role of new Set([...Object.keys(now.champions[id] || {}), ...Object.keys(before.champions[id] || {})])) {
      if (where && board === "ranked" && role !== where) continue;
      const [one, old] = [now.champions[id]?.[role] || nothing, before.champions[id]?.[role] || nothing];
      const add = (list, a, b) => {
        if (apart(a, b) >= RARE) list.push({ id: Number(id), role, from: b[0] / b[1], to: a[0] / a[1], by: a[0] / a[1] - b[0] / b[1] });
      };
      if (Math.min(one.games, old.games) >= FEWEST) add(win, [one.wins, one.games], [old.wins, old.games]);
      if (Math.max(one.games, old.games) >= FEWEST) add(pick, [one.games, now.matches], [old.games, before.matches]);
    }
  }
  return { win, pick };
}

function moved(title, list, down) {
  const some = list.filter((one) => down ? one.by < 0 : one.by > 0).sort((a, b) => down ? a.by - b.by : b.by - a.by).slice(0, SHOWN);
  const share = (part) => `${(part * 100).toFixed(1)}%`;
  return panel(title, some.length ? h("ul", { className: "lines" }, some.map((one) => h("li", null, picture("champion", one.id, "face middle"),
    h("div", { className: "grow" }, h("a", { className: "link", href: `#champions/${one.id}/builds` }, championName(one.id)), one.role !== "ANY" && h("p", { className: "quiet small" }, ROLES[one.role])),
    h("span", { className: "quiet" }, `${share(one.from)} → ${share(one.to)}`), h("b", null, points(one.by)))))
    : h("p", { className: "quiet" }, "Nothing that stands out."));
}

function rates(data, render) {
  const change = data?.change;
  if (!change) return h("p", { className: "quiet" }, data?.matches ? "Comparing win rates needs matches from two patches. They appear here by themselves." : "Win rates of two patches appear here once you count matches. That is switched on under Champions.");
  const { win, pick } = movers(change, place);
  const matches = (side) => thousands(side[place === "ARAM" ? "aram" : "ranked"].matches);
  return h("section", { className: "stack" }, h("div", { className: "row apart" }, h("h2", null, `Patch ${patchName(change.now.patch)} beside ${patchName(change.before.patch)}`),
    select("patch-place", "Role", [["", "All roles"], ...Object.entries(PLACES)], place, (value) => { place = value; render(); })),
  h("div", { className: "halves" }, moved("Wins more", win), moved("Wins less", win, true), moved("Picked more", pick), moved("Picked less", pick, true)),
  h("p", { className: "quiet small" }, `From ${matches(change.now)} and ${matches(change.before)} matches ${data.shared ? "in the file you opened" : "of your count"}. Only differences that luck rarely gives are shown, but with this many champions one or two can still be luck.`));
}

const line = (one) => h("li", null, h("span", { className: "grow" }, one.what), h("span", null, `${one.from} → ${one.to}`),
  one.better !== null && h("b", { className: one.better ? "win" : "loss" }, one.better ? "Better" : "Worse"));

const changed = (kind) => (one) => h("section", { className: "panel" }, h("div", { className: "row tight" }, picture(kind, one.id, kind === "item" ? "item" : "face middle"), h("h3", { className: "cut" }, one.name),
  (one.new || one.gone) && h("span", { className: "quiet" }, one.new ? "New" : "No longer sold")), one.changes.length > 0 && h("ul", { className: "lines" }, one.changes.map(line)));

function official() {
  const notes = h("button", { id: "notes", className: "button", onclick: () => api("changes/notes", {}) }, "Open Riot's patch notes");
  if (!changes) return h("section", { className: "stack" }, h("h2", null, "What Riot changed"), h("p", { className: "quiet" }, "The list appears once counting runs. Riot's own notes are always complete."), h("div", null, notes));
  const group = (title, list, kind) => list.length > 0 && [h("h3", null, title), h("div", { className: "abilities" }, list.map(changed(kind)))];
  return h("section", { className: "stack" }, h("div", { className: "row apart" }, h("h2", null, `What Riot changed in ${patchName(changes.now)}`), notes),
    h("p", { className: "quiet" }, "Base stats, cooldowns, costs, ranges and items. Riot's data has almost no damage numbers, so those changes are only in the patch notes."),
    group("Champions", changes.champions, "champion"), group("Items", changes.items, "item"), !changes.champions.length && !changes.items.length && h("p", { className: "quiet" }, "Nothing of this kind changed."));
}

export const loadChanges = async () => { changes = await api("changes") || changes; };
export const patches = (data, render) => [rates(data, render), official()];
