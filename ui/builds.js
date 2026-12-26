// Runes and item sets: read, change and save in League. Saving only happens after a click.

import { waiting } from "./accounts.js";
import { app, main, h, api, picture, name, championName, champions, ROLES, tabs, tabPanel, select, scene, useSetup, tell, empty, thousands, target, waitsFor, savedLine } from "./core.js";

let part = "runes";
let champion = 0;
let role = "TOP";
let page = null;
let pages = [];
let look = null;

let sets = null;
let setsOf = "";
let savedAt = null;
let tools = null;
let failed = false;
let set = null;
let block = 0;
let search = "";

const pickChampion = (champion, change) => select("for", "Champion", [["0", "Choose a champion"], ...champions().map((one) => [one.id, one.name])], champion, (value) => change(Number(value)));

export async function draw(given) {
  tools = given || tools;
  if (setsOf !== target()?.puuid) {
    // A set belongs to one account.
    setsOf = target()?.puuid;
    [sets, set, failed] = [null, null, false];
  }
  if (!Object.keys(app.catalog).length) return void main.replaceChildren(empty("Runes & items", "Open League once with the companion on, so Pinkpoint knows the names."));
  if (!champion) champion = app.me?.matches?.[0]?.champion || 0;
  render();
  if (part === "runes" && !page) await findRunes();
  if (part === "items") await findSets();
}

const here = () => location.hash.slice(1) === "builds";

function render() {
  if (!here()) return;
  const inside = main.contains(document.activeElement) && document.activeElement !== main;
  const kept = document.activeElement?.id;
  const scroll = main.scrollTop;
  const shop = main.querySelector(".shop")?.scrollTop;
  const shown = part === "items" && set ? set.champion : champion;
  main.replaceChildren(h("div", { className: "page" }, scene(shown, "low", h("h1", null, "Runes & items"), shown > 0 && h("p", { className: "big" }, championName(shown))),
    waiting(target(), () => { sets = null; tools.refresh(); draw(); }),
    tabs("builds", [["runes", "Runes"], ["items", "Item sets"]], part, (value) => { part = value; draw(); }), app.me?.all && h("p", { className: "quiet" }, `For ${target().name}. Choose another account at the top left.`), tabPanel("builds", part, part === "runes" ? runes() : items())));
  main.scrollTop = scroll;
  if (shop) main.querySelector(".shop")?.scrollTo(0, shop);
  // What had the focus can be gone, for example a removed item.
  if (inside) (document.getElementById(kept) || main.querySelector("#title, #new-set, #save-runes"))?.focus({ preventScroll: true });
}

/* Runes */

async function findRunes() {
  if (!champion) return;
  const mine = `${champion}/${role}`;
  const answer = await api(`runes/${mine}`);
  if (mine !== `${champion}/${role}`) return;
  pages = answer || [];
  const [first, second] = app.catalog.trees || [];
  if (pages[0]) use(pages[0]);
  else if (second) use({ primary: first.id, secondary: second.id, runes: Array(9).fill(0) });
}

function use(from) {
  // Only runes: this page says nothing about summoner spells.
  page = { primary: from.primary, secondary: from.secondary, runes: [...from.runes], spells: [] };
  render();
}

const tree = (id) => app.catalog.trees?.find((one) => one.id === id);

/** Two runes from the second tree, each from another row. The oldest choice makes room. */
function pickSecond(rune) {
  const rows = tree(page.secondary).slots.slice(1, 4);
  const row = rows.findIndex((ids) => ids.includes(rune));
  const old = [page.runes[4], page.runes[5]].filter((one) => one && one !== rune);
  const same = old.filter((one) => rows[row].includes(one));
  const others = old.filter((one) => !same.includes(one));
  const next = [...(same.length ? others : others.slice(-1)), rune];
  page.runes[4] = next[0] || 0;
  page.runes[5] = next[1] || 0;
}

function runes() {
  const change = () => { page = null; render(); findRunes(); };
  const top = h("div", { className: "row" }, pickChampion(champion, (value) => { champion = value; change(); }), select("lane", "Role", [...Object.entries(ROLES), ["ARAM", "ARAM"]], role, (value) => { role = value; change(); }),
    pages.length > 0 && h("p", { className: "quiet" }, "Riot's advice. Start from one of these, or choose your own runes."));
  const cards = pages.length > 0 && h("div", { className: "cards" }, pages.map((one, index) => h("button", { id: `page-${index}`, className: "card", "aria-pressed": String(page && String(page.runes) === String(one.runes)), onclick: () => use(one) },
    picture("rune", one.runes[0], "keystone"), h("span", { className: "stack" }, h("span", { className: "big" }, name("rune", one.runes[0])), h("span", { className: "quiet" }, `${name("style", one.primary)} and ${name("style", one.secondary)}`),
      h("span", { className: "items" }, one.runes.slice(1, 6).map((rune) => picture("rune", rune, "rune")))))));
  if (!page) return h("div", { className: "stack" }, top, h("p", { className: "quiet" }, champion ? "Loading…" : "Choose a champion to start from Riot's advice."));
  const all = app.catalog.trees || [];
  const first = tree(page.primary);
  const second = tree(page.secondary);
  const button = (rune, on, click, key) => h("button", { id: `${key}-${rune}`, "aria-pressed": String(on), onfocus: () => tellRune(rune), onmouseenter: () => tellRune(rune), onclick: () => { click(); render(); } }, picture("rune", rune, "rune"), h("span", null, name("rune", rune)));
  const styles = (current, other, set, key) => h("div", { className: "slot styles" }, all.filter((one) => one.id !== other).map((one) => h("button", { id: `${key}-${one.id}`, "aria-pressed": String(one.id === current), "aria-label": name("style", one.id), title: name("style", one.id), onclick: () => { set(one.id); render(); } }, picture("style", one.id, "rune"))));
  const ready = page.runes.length === 9 && page.runes.every(Boolean) && champion > 0;
  const text = h("div", { id: "rune-text", className: "stack" });
  const save = () => useSetup(champion, { ...page, title: name("rune", page.runes[0]), keystone: name("rune", page.runes[0]) });
  const place = h("div", { className: "stack wide-gap" }, top, cards, h("div", { className: "editor" }, h("div", { className: "trees" },
    h("section", null, h("h2", null, name("style", page.primary)), styles(page.primary, null, (id) => { page.primary = id; page.runes.splice(0, 4, 0, 0, 0, 0); if (page.secondary === id) { page.secondary = all.find((one) => one.id !== id).id; page.runes.splice(4, 2, 0, 0); } }, "first"),
      first.slots.slice(0, 4).map((ids, row) => h("div", { className: `slot ${row ? "" : "keystones"}`, role: "group", "aria-label": row ? `Row ${row}` : "Keystone" }, ids.map((rune) => button(rune, page.runes[row] === rune, () => { page.runes[row] = rune; }, "a"))))),
    h("section", null, h("h2", null, name("style", page.secondary)), styles(page.secondary, page.primary, (id) => { page.secondary = id; page.runes.splice(4, 2, 0, 0); }, "second"),
      second.slots.slice(1, 4).map((ids, row) => h("div", { className: "slot", role: "group", "aria-label": `Row ${row + 1}` }, ids.map((rune) => button(rune, page.runes.slice(4, 6).includes(rune), () => pickSecond(rune), "b")))),
      h("h2", null, "Shards"), first.slots.slice(4, 7).map((ids, row) => h("div", { className: "slot", role: "group", "aria-label": `Shard ${row + 1}` }, ids.map((rune) => button(rune, page.runes[6 + row] === rune, () => { page.runes[6 + row] = rune; }, `c${row}`))))),
  ), h("div", { className: "stack side" }, h("div", { className: "panel" }, text), h("button", { id: "save-runes", className: "button main large", disabled: !ready, onclick: save }, app.playing?.state === "on" && setsOf === app.playing.puuid ? "Save in League" : "Save for later"),
    h("p", { className: "quiet small" }, ready ? `Becomes your page "${championName(champion)} - ${name("rune", page.runes[0])}". It replaces only the page that Pinkpoint made earlier.` : champion ? "Choose a rune in every row first. The second tree needs two." : "Choose a champion first."))));
  const tellRune = (rune) => { look = rune; text.replaceChildren(picture("rune", rune, "keystone"), h("p", { className: "big" }, name("rune", rune)), h("p", null, app.catalog.rune?.[rune]?.text || "")); };
  tellRune(look || page.runes[0] || first.slots[0][0]);
  return place;
}

/* Item sets */

async function findSets() {
  const mine = setsOf;
  const answer = await api(`itemsets/${mine}`);
  if (mine !== setsOf) return;
  failed = !answer;
  if (answer) [sets, savedAt] = [answer.sets, answer.saved_at];
  if (part === "items") render();
}

const blank = () => ({ title: `${championName(champion)} set`, champion, blocks: [{ name: "Start", items: [] }, { name: "Core", items: [] }, { name: "Later", items: [] }] });

/** The groups of an item set, from one role in the statistics. */
export const blocksOf = (all) => [["Start", all.start?.slice(0, 1)], ["Boots", all.boots], ["First three", all.core?.slice(0, 1)], ["Later", all.late]]
  .map(([name, list]) => ({ name, items: [...new Set((list || []).flatMap((one) => one.ids))] }));

/** Opens the editor with the most played items of the statistics. */
export function startSet(id, all, kind) {
  if (setsOf !== target()?.puuid) [setsOf, sets, failed] = [target()?.puuid, null, false];
  block = 0;
  set = { title: `${championName(id)} ${kind}`, champion: id, blocks: blocksOf(all) };
  part = "items";
  location.hash = "#builds";
}

function items() {
  if (set) return editor();
  if (!sets) return failed ? h("div", { className: "row" }, h("p", null, "Your item sets are not here yet. They are saved the first time this account opens in League."), h("button", { className: "button", onclick: () => { failed = false; render(); findSets(); } }, "Try again")) : h("p", { className: "quiet" }, "Loading your item sets…");
  const open = (one) => { set = { uid: one.uid, title: one.title, champion: one.champions[0] || champion, blocks: one.blocks.map((block) => ({ name: block.name, items: [...block.items] })) }; block = 0; render(); };
  return h("div", { className: "stack" }, h("div", { className: "row" }, h("button", { id: "new-set", className: "button main", onclick: () => { if (!champion) champion = champions()[0].id; set = blank(); block = 0; render(); } }, "New item set")),
    sets.length ? h("div", { className: "abilities" }, sets.map((one) => h("section", { className: "panel shop-set" }, h("div", { className: "row tight" }, one.champions[0] > 0 && picture("champion", one.champions[0], "face middle"), h("h2", { className: "grow cut" }, one.title),
      one.ours ? h("button", { className: "button", "aria-label": `Change ${one.title}`, onclick: () => open(one) }, "Change") : h("span", { className: "quiet small" }, "Made in League")),
    one.blocks.map((block) => h("div", null, h("p", { className: "quiet small" }, block.name), h("div", { className: "items wrap" }, block.items.map((id) => picture("item", id, "item", true)))))))) : h("p", { className: "quiet" }, "No item sets yet. A set shows up in the shop of the game."),
    h("p", { className: "quiet small" }, "Pinkpoint changes only sets that it made. Your own sets stay as they are."), savedLine(savedAt));
}

function editor() {
  const wanted = search.toLowerCase();
  const shop = Object.entries(app.catalog.item || {}).filter(([, one]) => one.shop && one.name.toLowerCase().includes(wanted)).sort((a, b) => a[1].price - b[1].price);
  const full = () => Boolean(set.title.trim()) && set.blocks.some((one) => one.items.length);
  const send = async (path, body, done) => {
    tell("Saving…", true);
    const answer = await api(`itemsets/${setsOf}${path}`, body);
    if (!answer) return tell("This was not saved. Nothing changed");
    sets = answer.sets;
    set = null;
    tell(answer.lost ? "League changed your own sets, and putting them back failed. Check them in League" : answer.waiting ? waitsFor(target()) : answer.saved ? done : "Sent, but League shows something else or nothing yet. Check the set in League");
    render();
    tools.refresh();
  };
  return h("div", { className: "editor" }, h("div", { className: "stack" },
    h("div", { className: "row" }, h("input", { type: "text", id: "title", "aria-label": "Name of the set", value: set.title, maxlength: 75, oninput: (event) => { set.title = event.target.value; document.getElementById("save-set").disabled = !full(); } }), pickChampion(set.champion, (value) => { set.champion = value || set.champion; render(); })),
    set.blocks.map((one, index) => h("section", { className: `block ${index === block ? "current" : ""}` }, h("div", { className: "row apart" },
      h("label", { className: "tick" }, h("input", { type: "radio", name: "block", id: `block-${index}`, checked: index === block, onchange: () => { block = index; render(); } }), h("span", { className: "hidden" }, `Add items to ${one.name}`), h("input", { type: "text", id: `name-${index}`, "aria-label": "Name of the group", value: one.name, oninput: (event) => { one.name = event.target.value; } })),
      h("button", { className: "link", "aria-label": `Remove group ${one.name}`, onclick: () => { set.blocks.splice(index, 1); block = Math.max(0, Math.min(block, set.blocks.length - 1)); render(); } }, "Remove")),
    h("div", { className: "items wrap" }, one.items.length ? one.items.map((id, at) => h("button", { id: `have-${index}-${at}`, title: `Remove ${name("item", id)}`, "aria-label": `Remove ${name("item", id)}`, onclick: () => { one.items.splice(at, 1); render(); } }, picture("item", id, "item"))) : h("p", { className: "quiet small" }, "Empty. Choose this group, then click items in the shop.")))),
    h("div", { className: "row" }, h("button", { id: "add-block", className: "button", onclick: () => { set.blocks.push({ name: "More", items: [] }); block = set.blocks.length - 1; render(); } }, "Add group")),
    h("div", { className: "row" }, h("button", { id: "save-set", className: "button main large", disabled: !full(), onclick: () => send("", set, "Saved. The set is in the shop of your next game") }, app.playing?.state === "on" && setsOf === app.playing.puuid ? "Save in League" : "Save for later"),
      h("button", { className: "button large", onclick: () => { set = null; if (!sets) findSets(); render(); } }, "Cancel"),
      set.uid && h("button", { className: "button large", onclick: (event) => { if (event.target.dataset.sure) send("/remove", { uid: set.uid, title: set.title, champion: set.champion }, "The set is gone"); else { event.target.dataset.sure = 1; event.target.textContent = "Click again to delete"; } } }, "Delete set"))),
  h("div", { className: "panel side" }, h("h2", null, "Shop"), h("input", { type: "search", id: "find-item", placeholder: "Find an item", "aria-label": "Find an item", value: search, oninput: (event) => { search = event.target.value; render(); } }),
    shop.length ? h("div", { className: "shop" }, shop.map(([id, one]) => h("button", { id: `shop-${id}`, title: `${one.name}, ${thousands(one.price)} gold\n${one.text}`, "aria-label": `Add ${one.name}, ${one.price} gold`, disabled: !set.blocks.length, onclick: () => { set.blocks[block].items.push(Number(id)); render(); } }, picture("item", id, "item")))) : h("p", { className: "quiet" }, "No item with this name.")));
}
