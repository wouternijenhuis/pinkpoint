import { main, h, api, say, tell, empty, panel } from "./core.js";

let before = "";
let moving = false;

/** When GitHub last answered, in words. */
function lastLook(checked) {
  if (!checked) return "Not checked yet";
  const day = new Date(checked);
  const time = day.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  return `Last checked ${day.toDateString() === new Date().toDateString() ? "today" : day.toLocaleDateString([], { day: "numeric", month: "long" })} at ${time}`;
}

/** The notes of a release are Markdown. Its lines are shown as they are, without the signs. */
function notes(text) {
  const lines = text.split(/\r?\n/).map((line) => line.trim()).filter(Boolean);
  return h("ul", { className: "news" }, lines.map((line) => h("li", { className: /^#/.test(line) ? "strong" : null }, line.replace(/^(#+|[-*])\s+/, "").replace(/\*\*|`/g, ""))));
}

let told = null;

function updates({ version, update }, toggle, tools) {
  const { stage, release, known, problem, checked, busy } = update;
  const act = (action) => async () => {
    if (!await api("update", { action })) return tell("This did not work. Try again");
    // Shows that it started, sooner than the next look of this page.
    setTimeout(() => follow(tools), 100);
  };
  const doing = { checking: "Checking…", downloading: "Downloading…", restarting: "Restarting…" }[stage];
  const button = release
    ? h("button", { id: "update", className: "button main", "aria-disabled": doing || busy ? "true" : null, onclick: doing || busy ? null : act("install") }, doing || `Update to ${release.version}`)
    : h("button", { id: "update", className: "button", "aria-disabled": doing ? "true" : null, onclick: doing ? null : act("look") }, doing || "Check now");
  const state = busy ? "You can update after the game." : release ? "Takes a few seconds. Pinkpoint restarts, and your settings and matches stay." : known ? `Version ${known} was found earlier. Check now to get it.` : checked && !problem ? `This is the newest version. ${lastLook(checked)}.` : `${lastLook(checked)}.`;
  // Each redraw replaces the text, so a screen reader would miss what changed.
  const news = problem ? "" : doing || `${release ? `Pinkpoint ${release.version} is ready. ` : ""}${state}`;
  if (told !== null && news && news !== told) say(news);
  told = news;
  return panel("Updates", h("div", { className: "row" }, h("div", { className: "grow" }, h("p", { className: "strong" }, release ? `Pinkpoint ${release.version} is ready` : `Pinkpoint ${version}`), h("p", { className: "quiet small" }, release && `You have ${version}. `, state)), button),
    problem && h("div", { className: "note" }, h("p", { className: "grow", role: "alert" }, problem), h("button", { id: "releases", className: "button", onclick: act("page") }, "Open releases page")),
    release?.notes && h("div", null, h("p", { className: "strong" }, "What is new"), notes(release.notes)),
    toggle("updates", "Look for updates once a day", "Asks GitHub for the newest version. Nothing about you or League is sent."));
}

export async function draw(tools, known) {
  const settings = known || await api("settings");
  if (location.hash.slice(1) !== "settings") return;
  before = JSON.stringify(settings);
  if (!settings) return void main.replaceChildren(empty("The settings did not load", null, h("button", { className: "button", onclick: () => draw(tools) }, "Try again")));
  const kept = document.activeElement?.id;
  const change = async (what, value) => {
    const answer = await api("settings", { name: what, value });
    if (answer) say("Saved");
    else tell("This did not save. Try again");
    await draw(tools, answer);
    if (what === "companion") tools.refresh();
  };
  const panels = async (action) => {
    const before = moving;
    if (action !== "back") moving = action === "move";
    if (!await api("panels", { action })) {
      moving = before;
      return tell("This did not work. Try again");
    }
    // Somebody who has left in the meantime no longer sees the button that ends it.
    if (action === "move" && location.hash.slice(1) !== "settings") return void api("panels", { action: "stay" });
    await draw(tools, settings);
  };
  const toggle = (id, label, text) => h("label", { className: "setting" }, h("span", null, h("span", { className: "strong" }, label), h("br"), h("span", { className: "quiet small" }, text)),
    h("input", { type: "checkbox", role: "switch", id, checked: settings[id], onchange: (event) => change(id, event.target.checked) }));
  const choice = (id, legend, all, swatch) => h("fieldset", null, h("legend", { className: "strong" }, legend), h("div", { className: "choices" }, all.map((value) => h("label", null,
    h("input", { type: "radio", name: id, id: `${id}-${value}`, value, checked: settings[id] === value, onchange: () => change(id, value) }), swatch && h("span", { className: `swatch ${value.toLowerCase()}` }), value))));
  main.replaceChildren(h("div", { className: "page plain settings" }, h("h1", null, "Settings"),
    updates(settings, toggle, tools),
    panel("Companion", h("div", null, toggle("companion", "League companion", "Matches, runes and in-game numbers, read from League on this PC"), toggle("autostart", "Start with Windows", "Pinkpoint waits in the tray"))),
    panel("Small panels", h("div", null, toggle("panel_runes", "Runes in champion select", "Beside the League client"), toggle("panel_numbers", "Your numbers in the game", "CS, KDA and gold"), toggle("panel_timers", "Dragon and Baron in the game", "Counted from the kills that the game announces to everyone")),
      moving ? h("div", { className: "note" }, h("p", { className: "grow", role: "status" }, "Drag the panels where you want them."), h("button", { id: "back", className: "button", onclick: () => panels("back") }, "Usual places"), h("button", { id: "move", className: "button main", onclick: () => panels("stay") }, "Done"))
        : h("div", { className: "row" }, h("button", { id: "move", className: "button", onclick: () => panels("move") }, "Move the panels"), h("p", { className: "quiet small" }, "In the game they need borderless or windowed mode."))),
    panel("Cursor", toggle("enabled", "Pinkpoint cursor", "Also with Ctrl+Alt+P"), choice("colour", "Colour", settings.colours, true), choice("shape", "In games", settings.shapes, false)),
    panel("About", h("p", { className: "quiet" }, "Your matches and settings stay on this PC. The app talks to League, and changes something there only when you click. It goes online only to look for updates and to download them from GitHub."),
      h("p", { className: "quiet small" }, "Pinkpoint isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc."))));
  if (kept) document.getElementById(kept)?.focus();
}

/** The tray menu and the hotkey change settings too. */
export async function follow(tools) {
  const settings = await api("settings");
  if (settings && JSON.stringify(settings) !== before) draw(tools, settings);
}

export const left = () => { if (moving) { moving = false; api("panels", { action: "stay" }); } };
