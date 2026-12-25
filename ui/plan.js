// "For this game": the skill order, the item set and the notes that the panels in the game show.

import { app, h, api, picture, championName, champions, select, say, tell } from "./core.js";

const ORDERS = ["QWE", "QEW", "WQE", "WEQ", "EQW", "EWQ"];
const UDYR = 77;
const LONGEST = 600;

let sets = null;
/** The editor on screen. It stays the same element while champion select changes around it. */
let editor = null;

/** The editor for a champion. `enemies` are offered first in the list of opponents. */
export function planFor(champion, enemies = []) {
  if (editor?.champion !== champion) {
    editor?.save();
    editor = make(champion);
  }
  editor.offer(enemies);
  return editor.place;
}

/** Other pages change item sets, so the next editor asks for them again. */
export function leavePlan() {
  editor?.save();
  editor = null;
  sets = null;
}

function make(champion) {
  const place = h("section", { className: "panel plan", "aria-label": "For this game" });
  let plan = null;
  let enemy = 0;
  let enemies = [];
  let unsaved = null;
  let waiting = 0;
  let line = Promise.resolve();

  /** One at a time, so an old answer never replaces a newer choice. */
  const change = (what, keep) => {
    line = line.then(async () => {
      const answer = await api(`plan/${champion}`, what);
      if (!answer) return tell("This did not save. Try again");
      plan = answer;
      say("Saved");
      if (!keep) draw();
    });
    return line;
  };
  const save = () => {
    clearTimeout(waiting);
    const note = unsaved;
    unsaved = null;
    return note ? change(note, true) : line;
  };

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
    unsaved = { enemy, note: box.value };
    clearTimeout(waiting);
    waiting = setTimeout(save, 400);
  }, onchange: () => save() });
  const against = h("div");
  const drawAgainst = () => {
    const noted = Object.keys(plan?.notes || {}).map(Number).filter(Boolean);
    const first = [...new Set([...enemies, ...noted, enemy].filter(Boolean))];
    const rest = champions().map((one) => one.id).filter((id) => !first.includes(id));
    const mark = (id) => `${championName(id)}${noted.includes(id) ? " (has a note)" : ""}`;
    against.replaceChildren(select("plan-enemy", "Note about", [["0", "Against everybody"], ...[...first, ...rest].map((id) => [id, mark(id)])], enemy, async (value) => {
      await save();
      enemy = Number(value);
      box.value = plan.notes?.[enemy] || "";
      drawAgainst();
      document.getElementById("plan-enemy")?.focus();
    }));
  };

  const top = h("div", { className: "plan-parts" });
  const draw = () => {
    const kept = document.activeElement?.id;
    top.replaceChildren(h("div", { className: "stack" }, h("h3", null, "Skill order"), order()), h("div", { className: "stack" }, h("h3", null, "Items"), build()));
    if (kept?.startsWith("plan-") && kept !== "plan-note") document.getElementById(kept)?.focus({ preventScroll: true });
  };

  const load = async () => {
    const [known, own] = await Promise.all([api(`plan/${champion}`), sets || api("itemsets")]);
    sets = own || null;
    if (!known) return void place.replaceChildren(h("h2", null, "For this game"), h("p", null, "Your choices did not load."), h("button", { id: "plan-again", className: "button", onclick: load }, "Try again"));
    plan = known;
    box.value = plan.notes?.[enemy] || "";
    draw();
    drawAgainst();
    place.replaceChildren(h("h2", null, "For this game"), h("p", { className: "quiet small" }, `The small panels show this each time you play ${championName(champion)}. It saves by itself.`), top,
      h("div", { className: "stack" }, h("h3", null, "Notes"), against, box));
  };
  load();

  return { champion, place, save, offer: (list) => {
    if (String(list) === String(enemies)) return;
    enemies = list;
    // An open list would close when it is replaced.
    if (plan && document.activeElement?.id !== "plan-enemy") drawAgainst();
  } };
}
