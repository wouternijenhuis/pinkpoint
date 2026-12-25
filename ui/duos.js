// Pairs of champions that win together, and the people the user plays with.

import { app, h, picture, championName, champions, counted, percent, rate, points, thousands, wins, panel, select, tabs, tabPanel, ROLES } from "./core.js";
import { enough, steady } from "./tiers.js";

const PAIRS = { bot: ["BOTTOM", "UTILITY"], mid: ["JUNGLE", "MIDDLE"], top: ["JUNGLE", "TOP"] };
const SHOWN = 40;
/** People with fewer matches are in the list of the first page only. */
const FEWEST = 3;

let pair = "bot";
let by = "score";
let champion = "0";

const odds = (rate) => Math.log(rate / (1 - rate));

/** What two champions would win if they were only as good together as each is alone, and what they do win. */
function together(one, alone, other) {
  const expected = 1 / (1 + Math.exp(-(odds(steady(alone)) + odds(steady(other)))));
  // Few games are pulled towards what the two do alone.
  const score = (one.wins + 50 * expected) / (one.games + 50);
  return { games: one.games, wins: one.wins, expected, score, more: score - expected };
}

/** All pairs of two roles that were counted. */
export function pairs(data, [first, second]) {
  return Object.entries(data.champions).flatMap(([id, roles]) => (roles[first]?.duo || []).filter((one) => one.role === second && data.champions[one.id]?.[second])
    .map((one) => ({ ids: [Number(id), one.id], ...together(one, roles[first], data.champions[one.id][second]) })));
}

/** Who wins most beside a champion, the best first. */
export const partners = (data, id, role) => (data.champions[id]?.[role]?.duo || []).filter((one) => enough(one.games) && data.champions[one.id]?.[one.role])
  .map((one) => ({ id: one.id, role: one.role, ...together(one, data.champions[id][role], data.champions[one.id][one.role]) })).sort((a, b) => b.score - a.score);

/** People from the user's own team in more than one saved match, most matches first. */
export function people(matches) {
  const all = new Map();
  for (const game of counted(matches)) {
    for (const mate of game.mates || []) {
      const one = all.get(mate.puuid) || { ...mate, games: 0, won: 0 };
      one.games++;
      one.won += game.result === "Win" ? 1 : 0;
      all.set(mate.puuid, one);
    }
  }
  return [...all.values()].filter((one) => one.games > 1 && one.name).sort((a, b) => b.games - a.games);
}

function own(tools) {
  const games = counted(app.me?.matches || []).filter((game) => game.mates);
  const often = people(games).filter((one) => one.games >= FEWEST).slice(0, 10);
  if (!often.length) return panel("People you play with", h("p", { className: "quiet" }, `Whoever is in your team in ${FEWEST} saved matches appears here.`));
  const won = wins(games);
  return panel("People you play with", h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, ["Player", "Won together", "Won without them"].map((text) => h("th", { scope: "col" }, text)))),
    h("tbody", null, often.map((one) => h("tr", { className: "go" }, h("td", null, h("button", { className: "link", onclick: () => tools.openPlayer(one.puuid) }, one.name)),
      h("td", null, h("b", null, rate(one.won, one.games)), one.games >= 10 && h("span", { className: "quiet" }, ` of ${one.games}`)),
      h("td", { className: "quiet" }, games.length > one.games ? rate(won - one.won, games.length - one.games) : "–")))))),
  h("p", { className: "quiet small" }, `From your ${games.length} saved matches in which League told who played. A handful of matches says little.`));
}

export function duos(data, tools, render) {
  const change = (set) => (value) => { set(value); render(); };
  if (!data?.matches) return [h("p", { className: "quiet" }, "Pairs of champions appear here once you count matches. That is switched on under Champions."), own(tools)];
  const [first, second] = PAIRS[pair];
  const all = pairs(data, PAIRS[pair]);
  const usable = all.filter((one) => enough(one.games));
  const list = usable.filter((one) => champion === "0" || one.ids.includes(Number(champion))).sort((a, b) => b[by] - a[by] || b.games - a.games);
  const known = new Set(all.flatMap((one) => one.ids));
  const cell = (id, role) => h("span", { className: "who" }, picture("champion", id, "face middle"), h("a", { className: "link", href: `#champions/${id}/builds` }, championName(id)), h("span", { className: "hidden" }, `, ${ROLES[role]}`));
  return [
    tabs("pair", Object.entries(PAIRS).map(([key, roles]) => [key, roles.map((role) => ROLES[role]).join(" + ")]), pair, change((value) => { pair = value; })),
    tabPanel("pair", pair, h("div", { className: "row" }, select("duo-with", "Champion", [["0", "Any champion"], ...champions().filter((one) => known.has(one.id) || String(one.id) === champion).map((one) => [one.id, one.name])], champion, change((value) => { champion = value; })),
      select("duo-by", "Order", [["score", "Wins most"], ["more", "Better together than alone"], ["games", "Most played"]], by, change((value) => { by = value; }))),
    list.length ? h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, [ROLES[first], ROLES[second], "Win rate", "Together", "Games"].map((text) => h("th", { scope: "col" }, text)))),
      h("tbody", null, list.slice(0, SHOWN).map((one) => h("tr", { className: "go" }, h("td", null, cell(one.ids[0], first)), h("td", null, cell(one.ids[1], second)),
        h("td", null, h("b", null, percent(one.wins, one.games))), h("td", null, `${points(one.more)} points`), h("td", null, thousands(one.games)))))))
      : h("p", { className: "quiet" }, all.length ? "No pair here has 30 games yet." : "No pairs counted yet. Pinkpoint counts them since version 0.8, so they build up from now on."),
    h("p", { className: "quiet small" }, `“Together” compares the pair with what both champions win on their own. Pairs with few games are pulled towards that, so luck does not put them on top.${list.length > SHOWN ? ` You see ${SHOWN} of ${list.length} pairs.` : ""}`)),
    own(tools)];
}
