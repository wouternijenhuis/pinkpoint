// Other players: found by Riot ID, followed, or at the top of the ladder.

import { app, main, h, api, tell, picture, rate, thousands, select, tabs, tabPanel, panel, savedLine, seenText } from "./core.js";

const QUEUES = [["RANKED_SOLO_5x5", "Solo/Duo"], ["RANKED_FLEX_SR", "Flex"]];
const TIERS = [["CHALLENGER", "Challenger"], ["GRANDMASTER", "Grandmaster"], ["MASTER", "Master"]];
const PROBLEMS = {
  form: "Write the name and the tag, such as Name#EUW.",
  none: "Nobody on your server has this Riot ID. Check the tag after the #.",
  off: "Turn on the League companion under Settings first. The search goes through your League client.",
  closed: "This player is not saved yet. Open League to search your whole server.",
};

let part = "followed";
let wanted = "";
let problem = "";
let searching = false;
let queue = QUEUES[0][0];
let tier = TIERS[0][0];
/** The ladder so far. `null` while it is not loaded, `false` if League did not send it. */
let ladder = null;
let followed = null;
/** Goes up with each choice, so a late answer cannot replace a newer one. */
let asked = 0;

/** Players that were opened before, and are saved. */
let recent = [];

const here = () => location.hash === "#players";

export async function loadFollowed() {
  followed = await api("players") || followed;
}

const follows = (puuid) => Boolean(followed?.some((one) => one.puuid === puuid));

/** Starts or stops following. `done` draws the page again. */
export function followButton(player, done) {
  const now = follows(player.puuid);
  return h("button", { id: `follow-${player.puuid}`, className: "button", "aria-label": `${now ? "Stop following" : "Follow"} ${player.name}`, onclick: async () => {
    const answer = await api("players", { player, follow: !now });
    if (!answer) return tell("This did not save. You can follow up to 100 players");
    followed = answer;
    done();
  } }, now ? "Stop following" : "Follow");
}

export async function draw(tools) {
  if (!followed) await loadFollowed();
  recent = await api("players/recent") || recent;
  if (!here()) return;
  render(tools);
  if (ladder?.saved_at && app.playing?.state === "on") ladder = null;
  if (part === "ladder" && !ladder) await more(tools);
}

async function find(tools) {
  if (searching) return;
  searching = true;
  problem = "";
  render(tools);
  let answer = await api("players/find", { id: wanted });
  if (["closed", "off"].includes(answer?.problem)) {
    const same = (one) => `${one.name}#${one.tag}`.toLowerCase() === wanted.replace(/\s*#\s*/, "#").trim().toLowerCase();
    answer = [...(app.playing?.accounts || []), ...recent].find(same) || answer;
  }
  searching = false;
  if (!here()) return;
  problem = answer?.puuid ? "" : PROBLEMS[answer?.problem] || "The search did not work. Try again.";
  render(tools);
  if (answer?.puuid) return tools.openPlayer(answer.puuid);
  const field = document.getElementById("find-player");
  field.focus();
}

/** The next page of the ladder. */
async function more(tools) {
  const mine = ++asked;
  const answer = await api(`ladder/${queue}/${tier}/${ladder ? ladder.players.length : 0}`);
  if (mine !== asked) return;
  if (!answer && ladder) return tell("League did not send more players. Try again");
  ladder = answer && { all: answer.all, saved_at: ladder?.saved_at || answer.saved_at, players: [...(ladder ? ladder.players : []), ...answer.players] };
  ladder ||= false;
  if (here()) render(tools);
}

const nameOf = (one, tools) => one.name ? h("button", { className: "link", onclick: () => tools.openPlayer(one.puuid) }, one.name, h("span", { className: "quiet" }, ` #${one.tag}`)) : h("span", { className: "quiet" }, "Name not shown");

/** Whoever was opened lately. These open without League too. */
function opened(tools) {
  const some = recent.filter((one) => !follows(one.puuid));
  return some.length > 0 && panel("Opened before", h("ul", { className: "lines people" }, some.map((one) => h("li", null, picture("profile", one.icon, "face middle"), h("div", { className: "grow" }, nameOf(one, tools)), h("span", { className: "quiet small" }, `Saved ${seenText(one.saved_at)}`)))));
}

function following(tools) {
  if (!followed) return h("p", { className: "quiet" }, "Your list did not load. Open this page again.");
  return [followed.length ? h("ul", { className: "lines people" }, followed.map((one) => h("li", null, picture("profile", one.icon, "face middle"), h("div", { className: "grow" }, nameOf(one, tools)), followButton(one, () => { render(tools); document.getElementById("find-player")?.focus(); }))))
    : h("p", null, "You follow nobody yet. Find a player above, open their profile and press Follow."),
  h("p", { className: "quiet small" }, "For the builds of a pro, follow their account. Pinkpoint has no list of pro accounts, because Riot does not publish one. The list stays on this PC."), opened(tools)].filter(Boolean);
}

function standings(tools) {
  const change = (set) => (value) => { set(value); ladder = null; draw(tools); };
  const controls = h("div", { className: "row" }, select("ladder-queue", "Queue", QUEUES, queue, change((value) => { queue = value; })), select("ladder-tier", "Tier", TIERS, tier, change((value) => { tier = value; })));
  if (ladder === false) return [controls, h("div", { className: "row" }, h("p", null, app.playing?.state === "on" ? "League did not send the ladder." : app.playing?.state === "off" ? "Turn on the League companion under Settings to see the ladder of your server." : "Open League to see the ladder of your server."), h("button", { id: "ladder-again", className: "button", onclick: () => { ladder = null; draw(tools); } }, "Try again"))];
  if (!ladder) return [controls, h("p", { className: "quiet", role: "status" }, "Loading the ladder…")];
  if (!ladder.players.length) return [controls, h("p", { className: "quiet" }, "Nobody is in this tier yet. That is usual at the start of a season.")];
  return [controls, h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, ["Place", "Player", "LP", "Won", "Matches"].map((text) => h("th", { scope: "col" }, text)))),
    h("tbody", null, ladder.players.map((one) => h("tr", { className: "go" }, h("td", null, one.place), h("td", null, h("div", { className: "who" }, picture("profile", one.icon, "face middle"), nameOf(one, tools))),
      h("td", { className: "strong" }, thousands(one.lp)), h("td", null, rate(one.wins, one.wins + one.losses)), h("td", null, thousands(one.wins + one.losses))))))),
  h("div", { className: "row" }, ladder.players.length < ladder.all && h("button", { id: "more", className: "button", onclick: () => more(tools) }, "Show 50 more"),
    h("p", { className: "quiet small" }, `${thousands(ladder.players.length)} of ${thousands(ladder.all)} players on your server, as League shows them.`)), savedLine(ladder.saved_at)];
}

function render(tools) {
  const kept = document.activeElement?.id;
  const field = h("input", { type: "text", id: "find-player", value: wanted, placeholder: "Name#TAG", autocomplete: "off", spellcheck: "false", maxlength: 40, "aria-label": "Riot ID", "aria-describedby": "find-problem", "aria-invalid": problem ? "true" : null, oninput: (event) => { wanted = event.target.value; } });
  main.replaceChildren(h("div", { className: "page plain" }, h("div", null, h("h1", null, "Players"), h("p", { className: "quiet" }, "Look up anybody on your server. You see what League itself shows: ranks and the last 20 matches.")),
    h("form", { className: "stack", onsubmit: (event) => { event.preventDefault(); find(tools); } }, h("div", { className: "row" }, field, h("button", { id: "find", className: "button main", disabled: searching }, searching ? "Searching…" : "Find player")),
      h("p", { id: "find-problem", className: "care", role: "alert" }, problem)),
    tabs("players", [["followed", "Following"], ["ladder", "Ladder"]], part, (value) => { part = value; draw(tools); }),
    tabPanel("players", part, part === "ladder" ? standings(tools) : following(tools))));
  if (kept) document.getElementById(kept)?.focus({ preventScroll: true });
}
