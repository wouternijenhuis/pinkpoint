// "For this game": the skill order, the item set and the notes that the panels in the game show.

import { app, h, api, picture, championName, champions, select, say, tell } from "./core.js";

const ORDERS = ["QWE", "QEW", "WQE", "WEQ", "EQW", "EWQ"];
const UDYR = 77;
const LONGEST = 600;

let sets = null;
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
export function planFor(champion, enemies = []) {
  if (editor?.champion !== champion) editor = make(champion);
  else editor.again();
  editor.offer(enemies);
  return h("div", { "data-plan": true });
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
export const choosing = () => CSS.supports("selector(select:open)") && Boolean(document.querySelector(".plan select:open"));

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
    sets = sets || await api("itemsets");
    const answer = await send(champion);
    busy = false;
    if (!answer) return void place.replaceChildren(h("h2", null, "For this game"), h("p", null, "Your choices did not load."), h("button", { id: "plan-again", className: "button", onclick: load }, "Try again"));
    plan = answer;
    draw();
    if (shown) return;
    shown = true;
    box.value = noteNow();
    drawAgainst();
    place.replaceChildren(h("h2", null, "For this game"), h("p", { className: "quiet small" }, `The small panels show this each time you play ${championName(champion)}. It saves by itself.`), top,
      h("div", { className: "stack" }, h("h3", null, "Notes"), against, box));
  };
  load();

  return {
    champion,
    place,
    saved: (answer) => {
      plan = answer;
      mark();
    },
    /** League can be opened later than this page. */
    again: () => { if (plan && !sets && app.me?.state === "on") load(); },
    offer: (list) => {
      if (String(list) === String(enemies)) return;
      enemies = list;
      if (plan && document.activeElement?.id !== "plan-enemy") drawAgainst();
    },
  };
}
