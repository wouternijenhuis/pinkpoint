// All champions the user plays, and a page for each one.

import { app, main, h, once, picture, name, champions, championName, scene, art, still, person, counted, wins, rate, percent, count, kda, kdaText, sum, thousands, ROLES, panel, tabs, tabPanel, select, meter, fact, day, useSetup, runeList, nothingYet } from "./core.js";
import { chart } from "./chart.js";
import { statistics, loadStatistics, enough, howTo, source, sorted, PLACES } from "./tiers.js";
import { recentRow } from "./matches.js";
import { startSet } from "./builds.js";
import { planFor, swap, choosing, useBuild } from "./plan.js";

let search = "";
let role = "";
let table = false;
let order = { by: "games", down: true };
let build = "";
let by = "games";

const lines = () => {
  const groups = Map.groupBy(counted(person()?.matches || []).filter((game) => !role || game.role === role), (game) => game.champion);
  return [...groups].map(([id, games]) => {
    const minutes = Math.max(1, sum(games, "length") / 60);
    const deaths = sum(games, "deaths");
    return { id, name: championName(id), games: games.length, won: wins(games), rate: wins(games) / games.length, kda: deaths ? (sum(games, "kills") + sum(games, "assists")) / deaths : Infinity, kdaShown: kda(games),
      cs: sum(games, "cs") / minutes, damage: sum(games, "damage") / minutes, last: games[0].at };
  }).filter((one) => one.name.toLowerCase().includes(search.toLowerCase()));
};

export function draw(tools, id, part) {
  if (id) return one(tools, Number(id), part);
  if (!person()?.matches?.length) return void main.replaceChildren(nothingYet(tools.turnOn));
  const render = () => {
    const way = order.down ? -1 : 1;
    const list = lines().sort((a, b) => order.by === "name" ? way * a.name.localeCompare(b.name) : way * (a[order.by] === b[order.by] ? 0 : a[order.by] - b[order.by]) || b.games - a.games);
    const others = search.length > 1 ? champions().filter((one) => one.name.toLowerCase().includes(search.toLowerCase()) && !list.some((mine) => mine.id === one.id)).slice(0, 12) : [];
    body.replaceChildren(...[table ? asTable(list, render) : [!search && !role && list.length > 3 && h("div", { className: "stars" }, list.slice(0, 3).map(star)), h("div", { className: "tiles" }, (!search && !role && list.length > 3 ? list.slice(3) : list).map(tile))],
      !list.length && !others.length && h("p", { className: "quiet" }, "No champion fits."),
      others.length > 0 && [h("h2", null, "Other champions"), h("div", { className: "tiles" }, others.map((one) => h("a", { className: "tile", href: `#champions/${one.id}` }, h("div", { className: "row tight" }, picture("champion", one.id, "face"), h("b", { className: "cut" }, one.name)))))]].flat(Infinity).filter(Boolean));
  };
  const body = h("div", { className: "stack" });
  main.replaceChildren(h("div", { className: "page plain" }, h("div", null, h("h1", null, "Champions"), h("p", { className: "quiet small" }, `From ${count(counted(person().matches).length, "match")}${app.other ? ` of ${app.other.name}` : " saved on this PC"}. Remakes and custom games do not count.`)),
    h("div", { className: "row" }, h("input", { type: "search", id: "search", placeholder: "Find a champion", "aria-label": "Find a champion", value: search, oninput: (event) => { search = event.target.value; render(); } }),
      select("role", "Role", [["", "All roles"], ...Object.entries(ROLES)], role, (value) => { role = value; render(); }),
      h("label", { className: "tick" }, h("input", { type: "checkbox", id: "table", checked: table, onchange: (event) => { table = event.target.checked; render(); } }), "Show as table")), body));
  render();
}

/** The three most played ones, with their art. */
const star = (one) => h("a", { className: "star", href: `#champions/${one.id}` }, art(one.id),
  h("div", null, h("p", { className: "big cut" }, one.name), h("div", { className: "row apart" }, h("span", null, `${rate(one.won, one.games)} won`), h("span", { className: "quiet" }, `${count(one.games, "match")} · ${kdaText(one.kdaShown)}`)), meter(one.rate, "won")));

const tile = (one) => h("a", { className: "tile", href: `#champions/${one.id}` }, h("div", { className: "row tight" }, picture("champion", one.id, "face"), h("div", { className: "cut" }, h("p", { className: "strong cut" }, one.name), h("p", { className: "quiet small" }, count(one.games, "match")))),
  h("div", null, h("div", { className: "row apart" }, h("span", null, `${rate(one.won, one.games)} won`), h("span", { className: "quiet small" }, kdaText(one.kdaShown))), meter(one.rate, "won")));

function asTable(list, render) {
  const heads = [["name", "Champion"], ["games", "Matches"], ["rate", "Won"], ["kda", "KDA"], ["cs", "CS/min"], ["damage", "Damage/min"], ["last", "Last played"]];
  return h("div", { className: "panel wide" }, h("table", null, h("thead", null, h("tr", null, heads.map(([key, text]) => h("th", { scope: "col", "aria-sort": order.by === key ? (order.down ? "descending" : "ascending") : null },
    h("button", { id: `sort-${key}`, onclick: () => { order = { by: key, down: order.by === key ? !order.down : key !== "name" }; render(); document.getElementById(`sort-${key}`)?.focus(); } }, text, order.by === key && (order.down ? " ↓" : " ↑")))))),
  h("tbody", null, list.map((one) => h("tr", { className: "go" }, h("td", null, h("div", { className: "who" }, picture("champion", one.id, "face middle"), h("a", { className: "link", href: `#champions/${one.id}` }, one.name))),
    h("td", null, one.games), h("td", { className: "strong" }, rate(one.won, one.games)), h("td", null, one.kdaShown), h("td", null, one.cs.toFixed(1)), h("td", null, thousands(one.damage)), h("td", null, day(one.last)))))));
}

/* One champion */

async function one(tools, id, part = "you") {
  const here = location.hash;
  const [champion] = await Promise.all([once(`champion/${id}`), loadStatistics()]);
  if (location.hash !== here || (part === "plan" && choosing())) return;
  const kept = document.activeElement?.id;
  const games = counted(person()?.matches || []).filter((game) => game.champion === id);
  const views = { you: () => mine(id, games), builds: () => builds(id), abilities: () => abilities(champion), plan: () => planFor(id) };
  const body = views[part] || views.you;
  swap(main, h("div", { className: "page" }, scene(id, "part-of", h("a", { className: "link", href: "#champions" }, "All champions"), h("div", null, h("h1", { className: "giant" }, championName(id)), h("p", { className: "big" }, champion?.title || "")),
  games.length > 0 && h("p", null, h("b", null, `${rate(wins(games), games.length)} won`), ` · ${kdaText(kda(games))} · ${count(games.length, "match")}`)),
  tabs("champion", [["you", app.other ? app.other.name : "You"], ["builds", "Builds and counters"], ["abilities", "Abilities"], ["plan", "For the game"]], views[part] ? part : "you", (to) => { location.hash = `#champions/${id}/${to}`; }), tabPanel("champion", views[part] ? part : "you", body())));
  if (kept && kept !== "main" && document.activeElement?.id !== kept) document.getElementById(kept)?.focus({ preventScroll: true });
  if (document.activeElement === document.body) document.getElementById(`tab-champion-${part}`)?.focus({ preventScroll: true });
}

function mine(id, games) {
  if (!games.length) return h("p", { className: "quiet" }, `No saved matches on ${championName(id)} yet.`);
  const old = games.slice(0, 30).reverse();
  const per = old.map((game) => game.cs / Math.max(1, game.length / 60));
  const damage = old.map((game) => game.damage / Math.max(1, game.length / 60));
  const last = old.length - 1;
  const minutes = sum(games, "length") / 60;
  const items = new Map();
  for (const game of games) for (const item of new Set(game.items.slice(0, 6))) if (app.catalog.item?.[item]?.finished && app.catalog.item[item].price >= 900) items.set(item, [...(items.get(item) || []), game]);
  const keystones = [...Map.groupBy(games.filter((game) => game.keystone > 0), (game) => game.keystone)].sort((a, b) => b[1].length - a[1].length).slice(0, 5);
  const against = [...Map.groupBy(games.filter((game) => game.versus > 0), (game) => game.versus)].sort((a, b) => b[1].length - a[1].length).slice(0, 10);
  const line = (kind, look) => ([what, list]) => h("li", null, picture(kind, what, look), h("span", { className: "grow cut" }, name(kind, what)), h("span", { className: "quiet" }, count(list.length, "match")), h("b", null, `${wins(list)}W ${list.length - wins(list)}L`));
  return h("div", { className: "columns" }, h("div", { className: "stack" },
    panel(null, h("dl", { className: "facts" }, fact("CS per minute", (sum(games, "cs") / minutes).toFixed(1)), fact("Damage per minute", thousands(sum(games, "damage") / minutes)), fact("Gold per minute", thousands(sum(games, "gold") / minutes)), fact("KDA", kda(games), ["kills", "deaths", "assists"].map((key) => (sum(games, key) / games.length).toFixed(1)).join(" / ")))),
    old.length > 2 && panel("Over time", chart({ last, tracks: [{ title: "CS per minute", height: 90, show: (value) => value.toFixed(1), lines: [{ look: "you", values: per }] }, { title: "Damage per minute", height: 90, show: (value) => thousands(value), lines: [{ look: "you", values: damage }] }],
      ticks: [[0, day(old[0].at)], [last, day(old[last].at)]], read: (at) => [h("b", { className: old[at].result === "Win" ? "win" : "loss" }, old[at].result), h("span", null, `${per[at].toFixed(1)} CS/min`), h("span", null, `${thousands(damage[at])} damage/min`), h("span", { className: "quiet" }, day(old[at].at))],
      story: `CS and damage per minute over ${old.length} matches.`, table: [["Day", "Result", "CS/min", "Damage/min"], old.map((game, at) => [day(game.at), game.result, per[at].toFixed(1), thousands(damage[at])])] })),
    h("section", { className: "stack" }, h("div", { className: "row apart" }, h("h2", null, "Matches"), h("a", { className: "link", href: `#matches//${id}` }, "All of them")), h("div", { className: "recent" }, games.slice(0, 5).map(recentRow)))),
  h("div", { className: "stack" },
    against.length > 0 && panel("Lane opponents", h("ul", { className: "lines" }, against.map(line("champion", "face middle")))),
    items.size > 0 && panel("Items at the end", h("ul", { className: "lines" }, [...items].sort((a, b) => b[1].length - a[1].length).slice(0, 8).map(line("item", "item")))),
    keystones.length > 0 && panel("Runes you took", h("ul", { className: "lines" }, keystones.map(line("rune", "rune"))))));
}

function abilities(champion) {
  if (!champion) return h("p", { className: "quiet" }, "Open League once to load the abilities.");
  return h("div", { className: "abilities" }, champion.abilities.map((ability, index) => h("div", { className: "panel" }, h("div", { className: "row tight" }, picture("ability", champion.id * 10 + index, "ability"), h("div", null, h("p", { className: "quiet small" }, ability.key), h("h2", null, ability.name))), h("p", null, ability.text))));
}

function builds(id) {
  const data = statistics();
  if (!data?.matches) return howTo();
  const roles = Object.entries(data.champions[id] || {}).sort((a, b) => (a[0] === "ARAM") - (b[0] === "ARAM") || b[1].games - a[1].games);
  if (!roles.length) return h("p", { className: "quiet" }, "This champion is not in your statistics yet.");
  const holder = h("div", { className: "stack" });
  const render = (to) => {
    build = roles.some(([key]) => key === to) ? to : roles[0][0];
    const all = sorted(data.champions[id][build], by);
    const told = (one) => h("span", { className: "small end" }, h("b", null, enough(one.games) ? percent(one.wins, one.games) : `${one.wins} of ${one.games}`), h("br"), h("span", { className: "quiet" }, count(one.games, "game")));
    const small = (one) => h("span", { className: "quiet small" }, enough(one.games) ? `${percent(one.wins, one.games)} wins in ${count(one.games, "game")}` : `${one.wins} of ${one.games} won`);
    const save = (one) => useSetup(id, { title: name("rune", one.runes[0]), keystone: name("rune", one.runes[0]), primary: one.primary, secondary: one.secondary, runes: one.runes, spells: [] });
    const saver = (one, look) => h("button", { className: `button ${look}`, "aria-label": `Save ${name("rune", one.runes[0])} in League`, onclick: () => save(one) }, "Save in League");
    const [rune, ...runes] = (all.runes || []).slice(0, 3);
    const pictures = (ids, big) => h("div", { className: `items ${big ? "goods" : "grow"}` }, ids.map((item) => big ? h("figure", null, picture("item", item, "item"), h("figcaption", null, name("item", item))) : picture("item", item, "item", ids.length > 1)), !big && ids.length === 1 && h("span", { className: "cut" }, name("item", ids[0])));
    const step = (title, one) => one && h("section", null, h("h3", null, title), pictures(one.ids, true), small(one));
    const max = all.skills?.[0];
    const spells = all.spells?.[0];
    const others = (title, list, look) => list?.length > 0 && panel(title, h("ul", { className: "lines" }, list.map((one) => h("li", null, look(one), told(one)))));
    const versus = (all.versus || []).filter((one) => enough(one.games)).map((one) => ({ ...one, rate: one.wins / one.games })).sort((a, b) => b.rate - a.rate);
    const half = Math.ceil(versus.length / 2);
    const foes = (title, list) => list.length > 0 && panel(title, h("ul", { className: "foes" }, list.map((one) => h("li", { className: "foe" }, still(one.id), h("a", { className: "link big", href: `#champions/${one.id}/builds` }, championName(one.id)), told(one)))));
    holder.replaceChildren(...[h("div", { className: "row apart" }, tabs("lane", roles.map(([key, one]) => [key, `${PLACES[key]} (${thousands(one.games)})`]), build, render), source(build)),
      tabs("order", [["games", "Most played"], ["rate", "Highest win rate"]], by, (value) => { by = value; render(build); }),
      !enough(all.games) && h("p", { className: "care" }, "Under 30 games, so these numbers are mostly luck."),
      tabPanel("lane", build, h("section", { className: "build" },
        h("div", { className: "row apart" }, h("div", null, h("h2", null, by === "rate" ? "Build with the highest win rate" : "Most played build"), h("p", { className: "quiet" }, by === "rate" ? "From choices with at least 30 games that 1 in 20 players took. Without those, the most played one." : "Each part is counted on its own.")),
          h("p", { className: "end" }, h("span", { className: "huge" }, enough(all.games) ? percent(all.wins, all.games) : `${all.wins} of ${all.games}`), h("br"), h("span", { className: "quiet" }, `won ${build === "ARAM" ? "in ARAM" : `as ${ROLES[build]}`} in ${count(all.games, "game")}`))),
        h("div", { className: "columns" }, rune ? h("section", { className: "stack" }, h("div", { className: "row" }, picture("rune", rune.runes[0], "keystone"), h("div", { className: "grow" }, h("p", { className: "title" }, name("rune", rune.runes[0])), small(rune)), saver(rune, "main large")), runeList(rune.primary, rune.secondary, rune.runes)) : h("p", { className: "quiet" }, "No runes counted yet."),
          h("div", { className: "stack wide-gap" }, max && h("section", null, h("h3", null, "Skill order"), h("ol", { className: "max" }, [...max.max].map((key) => h("li", null, picture("ability", id * 10 + "QWER".indexOf(key) + 1, "ability"), h("b", { className: "big" }, key)))), h("p", null, `Start ${[...max.start].join(", ")}`), small(max)),
            spells && h("section", null, h("h3", null, "Summoner spells"), h("div", { className: "items goods" }, spells.ids.map((spell) => h("figure", null, picture("spell", spell, "item"), h("figcaption", null, name("spell", spell))))), small(spells)))),
        h("div", { className: "path" }, step("Start", all.start?.[0]), step("Boots", all.boots?.[0]), step("First three items", all.core?.[0])),
        all.core?.length > 0 && h("div", { className: "row" }, h("button", { id: "use-build", className: "button main large", onclick: () => useBuild(id, build, all) }, "Use items and skill order"), h("button", { className: "button large", onclick: () => startSet(id, all, by) }, "Change the item set first"), h("p", { className: "quiet small" }, "Saves the item set in League, and shows both in your game."))),
      build === "ARAM" ? null : versus.length > 0 ? h("div", { className: "halves" }, foes("Best lanes", versus.slice(0, Math.min(5, half))), foes("Hardest lanes", versus.slice(half).slice(-5).reverse())) : h("p", { className: "quiet" }, "No lane opponent has 30 games yet."),
      h("div", { className: "halves" }, runes.length > 0 && panel("Other runes", h("ul", { className: "lines" }, runes.map((one) => h("li", null, picture("rune", one.runes[0], "rune key"), h("div", { className: "grow" }, h("p", { className: "strong" }, name("rune", one.runes[0])), h("div", { className: "items" }, one.runes.slice(1, 6).map((rune) => picture("rune", rune, "tiny", true)))), told(one), saver(one, ""))))),
        others("Other first three items", all.core?.slice(1), (one) => pictures(one.ids)), others("Later items", all.late, (one) => pictures(one.ids)), others("Other starts", all.start?.slice(1), (one) => pictures(one.ids)), others("Other boots", all.boots?.slice(1), (one) => pictures(one.ids)),
        others("Other skill orders", all.skills?.slice(1), (one) => h("span", { className: "grow" }, h("b", null, [...one.max].join(" › ")), h("br"), h("span", { className: "quiet small" }, `Start ${[...one.start].join(", ")}`))),
        others("Other summoner spells", all.spells?.slice(1), (one) => h("div", { className: "items grow" }, one.ids.map((spell) => picture("spell", spell, "item", true))))))].flat().filter(Boolean));
  };
  render(build);
  return holder;
}
