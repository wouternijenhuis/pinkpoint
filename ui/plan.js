// "For this game": the skill order, the item set and the notes that the panels in the game show.

import { app, h, api, picture, championName, champions, select, say, tell, waitsFor, percent, rate, name, thousands } from "./core.js";

import { statistics, enough, bestAgainst, PLACES } from "./tiers.js";
import { blocksOf } from "./builds.js";

const ORDERS = ["QWE", "QEW", "WQE", "WEQ", "EQW", "EWQ"];
const UDYR = 77;
const LONGEST = 600;

let sets = null;
let setsOf = "";
/** The sets are a copy from before, because League was closed. */
let setsSaved = false;
/** The editor on screen. It stays the same element while the page around it changes. */
let editor = null;
/** Notes that are not saved yet, by champion and opponent. They outlive the editor. */
const unsaved = new Map();
/** One request at a time, so an old answer never replaces a newer choice. */
let line = Promise.resolve();
let waiting = 0;

const send = (champion, what) => {
  const answer = line.then(() => api(`plan/${champion}`, what));
  line = answer.catch(() => null);
  return line;
};

/** What could not be saved stays in the list, and is tried again. */
async function save() {
  clearTimeout(waiting);
  let failed = false;
  await Promise.all([...unsaved].map(async ([key, note]) => {
    const [champion, enemy] = key.split("/").map(Number);
    const answer = await send(champion, { enemy, note });
    if (!answer) failed = true;
    else {
      if (unsaved.get(key) === note) unsaved.delete(key);
      if (editor?.champion === champion) editor.saved(answer);
    }
  }));
  if (!failed) return;
  tell("Your note is not saved yet. Pinkpoint tries again");
  clearTimeout(waiting);
  waiting = setTimeout(save, 3000);
}

/** A place for the editor of a champion. `enemies` are offered first in the list of opponents. */
export function planFor(champion, enemies = [], role = null, rival = 0) {
  if (editor?.champion !== champion) editor = make(champion);
  else editor.again();
  editor.offer(enemies);
  editor.advise(role, rival);
  return h("div", { "data-plan": true });
}

/** Saves the items as a set in League, and keeps them and the skill order for the game. */
export async function useBuild(champion, place, all, account = app.playing) {
  // A second click would save a second set before the first one is known.
  if (building) return;
  building = true;
  try { await build(champion, place, all, account); } finally { building = false; }
}

let building = false;

async function build(champion, place, all, account) {
  tell("Saving…", true);
  const path = `itemsets/${account?.puuid}`;
  const title = `${championName(champion)} ${PLACES[place]}`;
  const have = (await api(path))?.sets;
  // The same set is used again, so they do not pile up.
  const old = have?.find((one) => one.ours && one.title === title && one.champions.includes(champion));
  const answer = have && await api(path, { uid: old?.uid, title, champion, blocks: blocksOf(all).filter((one) => one.items.length) });
  const set = answer?.sets.find((one) => one.ours && one.title === title && one.champions.includes(champion));
  if (answer?.lost) return tell("League changed your own sets, and putting them back failed. Check them in League");
  if (!set || !answer.saved) return tell(have ? "League did not confirm this. Look at your item sets in League, and try again" : "This was not saved. Open League once and try again");
  if (account.puuid === app.playing.puuid) [sets, setsOf] = [answer.sets, account.puuid];
  const skills = all.skills?.[0];
  const max = ORDERS.includes(skills?.max) && champion !== UDYR ? skills.max : null;
  // Some start with the same skill twice. The order of finishing them is the best guess then.
  const order = max && { start: ORDERS.includes(skills.start) ? skills.start : max, max };
  const plan = await send(champion, { ...order, set: { uid: set.uid, title: set.title, blocks: set.blocks } });
  if (plan && editor?.champion === champion) editor.saved(plan, true);
  tell(plan ? answer.waiting ? waitsFor(account) : "Saved. You see it in your next game on this champion" : "The item set is saved, but was not saved for the panels. Try again");
}

/** Shows `fresh` as the page. The editor moves along without losing the focus or half a character. */
export function swap(main, fresh) {
  const old = [...main.childNodes];
  main.append(fresh);
  const slot = fresh.querySelector("[data-plan]");
  if (slot && editor.place.isConnected && slot.moveBefore) slot.moveBefore(editor.place, null);
  else slot?.append(editor.place);
  for (const one of old) one.remove();
}

/** A redraw would close an open list. */
export const choosing = () => CSS.supports("selector(select:open)") && Boolean(document.querySelector(".plan select:open, #rival:open, #build-rival:open"));

/** Item sets and opponents can be different the next time, so then there is a new editor. */
export function leavePlan() {
  save();
  editor = null;
  sets = null;
}

function make(champion) {
  const place = h("section", { className: "panel plan", "aria-label": "For this game" });
  let plan = null;
  let enemy = 0;
  let enemies = [];
  let busy = false;
  let shown = false;

  const change = async (what) => {
    const answer = await send(champion, what);
    if (answer) {
      plan = answer;
      say("Saved");
    } else tell("This did not save. Try again");
    draw();
  };
  const key = () => `${champion}/${enemy}`;
  const noteNow = () => unsaved.get(key()) ?? plan.notes?.[enemy] ?? "";

  const order = () => {
    if (champion === UDYR) return h("p", { className: "quiet" }, "Udyr has no ultimate, so there is no skill order for him yet.");
    const words = (one) => [...one].join(", ");
    const pick = (what, value) => change(value ? { start: plan.start || value, max: plan.max || value, [what]: value } : { start: "", max: "" });
    const options = (none) => [["", none], ...ORDERS.map((one) => [one, words(one)])];
    return h("div", { className: "stack" }, h("div", { className: "row" },
      h("label", { className: "field" }, h("span", { className: "small quiet" }, "First three levels"), select("plan-start", "First three levels", options("No skill order"), plan.start || "", (value) => pick("start", value))),
      h("label", { className: "field" }, h("span", { className: "small quiet" }, "Which one to finish first"), select("plan-max", "Which skill to finish first", options("No skill order"), plan.max || "", (value) => pick("max", value)))),
    plan.order && h("ol", { className: "levels-row", "aria-label": `Skill order: ${words(plan.order)}` }, [...plan.order].map((skill, index) => h("li", { "aria-hidden": "true", className: skill === "R" ? "ultimate" : null }, h("b", null, skill), h("small", null, index + 1)))));
  };

  const build = () => {
    const mine = (sets || []).filter((one) => !one.champions.length || one.champions.includes(champion));
    const chosen = plan.set;
    // A set of another account, or one that is gone in League, stays usable.
    const all = chosen && !mine.some((one) => one.uid === chosen.uid) ? [chosen, ...mine] : mine;
    const pick = (uid) => { const set = all.find((one) => one.uid === uid); return change({ set: set ? { uid: set.uid, title: set.title, blocks: set.blocks } : false }); };
    return h("div", { className: "stack" }, all.length ? h("label", { className: "field" }, h("span", { className: "small quiet" }, "Item set"), select("plan-set", "Item set", [["", "No item set"], ...all.map((one) => [one.uid, one.title])], chosen?.uid || "", pick))
      : h("p", { className: "quiet" }, sets ? `No item set for ${championName(champion)} yet. ` : "Open League to choose one of your item sets. ", sets && h("a", { className: "link", href: "#builds" }, "Make one")),
    chosen && chosen.blocks.map((one) => one.items.length > 0 && h("div", null, h("p", { className: "quiet small" }, one.name), h("div", { className: "items wrap" }, one.items.map((id) => picture("item", id, "item", true))))));
  };

  const box = h("textarea", { id: "plan-note", rows: 4, maxlength: LONGEST, "aria-label": "Note", placeholder: "What do you want to remember?", oninput: () => {
    unsaved.set(key(), box.value);
    clearTimeout(waiting);
    waiting = setTimeout(save, 100);
  }, onchange: save });
  const against = h("div");
  const label = (id) => `${championName(id)}${plan.notes?.[id] ? " (has a note)" : ""}`;
  const drawAgainst = () => {
    const first = [...new Set([...enemies, ...Object.keys(plan.notes || {}).map(Number), enemy].filter(Boolean))];
    const rest = champions().map((one) => one.id).filter((id) => !first.includes(id));
    against.replaceChildren(select("plan-enemy", "Note about", [["0", "Against everybody"], ...[...first, ...rest].map((id) => [id, label(id)])], enemy, (value) => {
      enemy = Number(value);
      box.value = noteNow();
    }));
  };
  /** Changes only the texts, so the list keeps the focus and what was typed to search in it. */
  const mark = () => {
    for (const option of against.querySelectorAll("option")) {
      const id = Number(option.value);
      if (id && option.text !== label(id)) option.text = label(id);
    }
  };

  /** The most played build from the statistics, for the role of this game. */
  const advice = h("div");
  let advised = null;
  const advise = (role, rival) => {
    const places = statistics()?.champions?.[champion] || {};
    const place = role && places[role] ? role : Object.keys(places).filter((one) => one !== "ARAM").sort((a, b) => places[b].games - places[a].games)[0];
    const all = places[place];
    const usable = all && enough(all.games) && all.core?.length > 0;
    const now = usable ? `${place} ${statistics().version} ${rival}` : "";
    if (now === advised) return;
    advised = now;
    const special = usable && bestAgainst(champion, place, rival);
    const winning = special?.core.length > 0 && !special.core[0].everybody && h("div", { className: "row" }, h("button", { id: "plan-rival", className: "button", onclick: () => useBuild(champion, place, special) }, `Use the build that wins most against ${championName(rival)}`), h("p", { className: "quiet small" }, `${rate(special.core[0].wins, special.core[0].games)} won in this matchup with ${name("item", special.core[0].ids[0])} first. Saves an item set in League.`));
    advice.replaceChildren(...(usable ? [h("div", { className: "stack" }, winning, h("div", { className: "row" }, h("button", { id: "plan-most", className: "button", onclick: () => useBuild(champion, place, all) }, `Use the most played build (${PLACES[place]})`), h("p", { className: "quiet small" }, `${percent(all.wins, all.games)} wins in ${thousands(all.games)} games. Saves an item set in League.`)))] : []));
  };

  const top = h("div", { className: "plan-parts" });
  const draw = () => {
    const kept = document.activeElement?.id;
    top.replaceChildren(h("div", { className: "stack" }, h("h3", null, "Skill order"), order()), h("div", { className: "stack" }, h("h3", null, "Items"), build()));
    if (kept?.startsWith("plan-") && kept !== "plan-note") document.getElementById(kept)?.focus({ preventScroll: true });
  };

  const load = async () => {
    if (busy) return;
    busy = true;
    // Asking for the sets also brings the chosen one up to date, so that goes first.
    if (setsOf !== app.playing?.puuid) sets = null;
    setsOf = app.playing?.puuid;
    if (!sets || setsSaved) {
      const answer = await api(`itemsets/${setsOf}`);
      [sets, setsSaved] = [answer?.sets || sets, Boolean(answer?.saved_at)];
    }
    const answer = await send(champion);
    busy = false;
    if (!answer) return void place.replaceChildren(h("h2", null, "For this game"), h("p", null, "Your choices did not load."), h("button", { id: "plan-again", className: "button", onclick: load }, "Try again"));
    plan = answer;
    draw();
    if (shown) return;
    shown = true;
    box.value = noteNow();
    drawAgainst();
    place.replaceChildren(h("h2", null, "For this game"), h("p", { className: "quiet small" }, `The small panels show this each time you play ${championName(champion)}. It saves by itself.`), advice, top,
      h("div", { className: "stack" }, h("h3", null, "Notes"), against, box));
  };
  load();

  return {
    champion,
    place,
    advise,
    saved: (answer, changed) => {
      plan = answer;
      if (!shown) return;
      mark();
      if (changed) draw();
    },
    /** League can be opened later than this page. */
    again: () => { if (plan && (!sets || setsSaved) && app.playing?.state === "on") load(); },
    offer: (list) => {
      if (String(list) === String(enemies)) return;
      enemies = list;
      if (plan && document.activeElement?.id !== "plan-enemy") drawAgainst();
    },
  };
}
