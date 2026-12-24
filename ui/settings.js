import { main, h, api, say, tell, empty, panel } from "./core.js";

let before = "";
let moving = false;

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
    panel("Companion", h("div", null, toggle("companion", "League companion", "Matches, runes and in-game numbers, read from League on this PC"), toggle("autostart", "Start with Windows", "Pinkpoint waits in the tray"))),
    panel("Small panels", h("div", null, toggle("panel_runes", "Runes in champion select", "Beside the League client"), toggle("panel_numbers", "Your numbers in the game", "CS, KDA and gold"), toggle("panel_timers", "Dragon and Baron in the game", "Counted from the kills that the game announces to everyone")),
      moving ? h("div", { className: "note" }, h("p", { className: "grow", role: "status" }, "Drag the panels where you want them."), h("button", { id: "back", className: "button", onclick: () => panels("back") }, "Usual places"), h("button", { id: "move", className: "button main", onclick: () => panels("stay") }, "Done"))
        : h("div", { className: "row" }, h("button", { id: "move", className: "button", onclick: () => panels("move") }, "Move the panels"), h("p", { className: "quiet small" }, "In the game they need borderless or windowed mode."))),
    panel("Cursor", toggle("enabled", "Pinkpoint cursor", "Also with Ctrl+Alt+P"), choice("colour", "Colour", settings.colours, true), choice("shape", "In games", settings.shapes, false)),
    panel("About", h("p", null, `Pinkpoint ${settings.version}`), h("p", { className: "quiet" }, "Everything stays on this PC. The app only talks to League, and changes something there only when you click."),
      h("p", { className: "quiet small" }, "Pinkpoint isn't endorsed by Riot Games and doesn't reflect the views or opinions of Riot Games or anyone officially involved in producing or managing Riot Games properties. Riot Games, and all associated properties are trademarks or registered trademarks of Riot Games, Inc."))));
  if (kept) document.getElementById(kept)?.focus();
}

/** The tray menu and the hotkey change settings too. */
export async function follow(tools) {
  const settings = await api("settings");
  if (settings && JSON.stringify(settings) !== before) draw(tools, settings);
}

export const left = () => { if (moving) { moving = false; api("panels", { action: "stay" }); } };
