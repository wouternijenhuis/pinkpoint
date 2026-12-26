// How the user's own matches change over time, and the goals they set.

import { app, main, h, api, say, tell, championName, picture, count, wins, rate, day, panel, select, tabs, tabPanel, nothingYet, ROLES } from "./core.js";
import { MEASURES, GOALS, laned, average, goalText, reached, patterns } from "./coach.js";
import { chart } from "./chart.js";

/** Compared are this many matches with the same number before them. */
const RECENT = 10;
const SHOWN = 60;
/** Single matches jump up and down, so the lines show the average of a few. */
const SMOOTH = 5;

let role = "";
let champion = "";
let look = "roles";
let adding = { what: "cs", to: GOALS.cs.first, role: "" };

export function draw(tools) {
  if (!app.me?.matches?.length) return void main.replaceChildren(nothingYet(tools.turnOn));
  const all = laned(app.me.matches);
  const again = () => draw(tools);
  const set = (change) => (value) => {
    const kept = document.activeElement?.id;
    change(value);
    again();
    document.getElementById(kept)?.focus();
  };
  const roles = Object.keys(ROLES).filter((one) => all.some((game) => game.role === one));
  if (role && !roles.includes(role)) role = "";
  const inRole = all.filter((game) => !role || game.role === role);
  const played = [...new Set(inRole.map((game) => game.champion))].map((id) => [String(id), championName(id)]).sort((a, b) => a[1].localeCompare(b[1]));
  if (champion && !played.some(([id]) => id === champion)) champion = "";
  const games = inRole.filter((game) => !champion || String(game.champion) === champion);
  main.replaceChildren(h("div", { className: "page plain progress" },
    h("div", { className: "row apart" }, h("div", null, h("h1", null, "Progress"), h("p", { className: "quiet" }, `${count(games.length, "match")} on Summoner's Rift, only yours`)),
      h("div", { className: "row" }, select("progress-role", "Role", [["", "All roles"], ...roles.map((one) => [one, ROLES[one]])], role, set((value) => { role = value; })),
        select("progress-champion", "Champion", [["", "All champions"], ...played], champion, set((value) => { champion = value; })))),
    h("div", { className: "columns" }, h("div", { className: "stack" }, change(games), lines(games), table(all, set)),
      h("div", { className: "stack" }, goals(all, tools, again), often(games)))));
}

/** The last matches beside the ones before them. */
function change(games) {
  const [now, before] = [games.slice(0, RECENT), games.slice(RECENT, 2 * RECENT)];
  if (now.length < 3) return panel("Lately", h("p", { className: "quiet" }, "Play three matches like this and your averages appear here."));
  const compared = before.length >= 3;
  const rows = Object.entries(MEASURES).map(([what, { name, show, less, close }]) => {
    const [mine, old] = [average(what, now), average(what, before)];
    if (mine === null) return null;
    const moved = old === null ? "" : Math.abs(mine - old) < close ? "About the same" : (mine > old) === !less ? "Better" : "Worse";
    return h("tr", null, h("td", null, name), h("td", { className: "strong" }, show(mine)), compared && [h("td", { className: "quiet" }, old === null ? "" : show(old)),
      h("td", { className: { Better: "win", Worse: "loss" }[moved] || "quiet" }, moved && moved !== "About the same" ? `${mine > old ? "▲" : "▼"} ${moved}` : moved)]);
  });
  return panel(`Your last ${count(now.length, "match")}`, h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, ["", "Now", ...(compared ? [`The ${before.length} before`, ""] : [])].map((head) => h("th", { scope: "col" }, head)))), h("tbody", null, rows.filter(Boolean)))),
    !compared && h("p", { className: "quiet small" }, "With more matches you also see what changed."));
}

function lines(games) {
  const old = games.slice(0, SHOWN).reverse();
  if (old.length < SMOOTH + 2) return null;
  const smooth = (what) => old.map(MEASURES[what].of).map((_, index, values) => {
    const some = values.slice(Math.max(0, index - SMOOTH + 1), index + 1).filter((one) => typeof one === "number");
    return some.length ? some.reduce((total, one) => total + one, 0) / some.length : null;
  });
  // A line needs a value everywhere, so a gap keeps the one before it. At the start the first one is used.
  const whole = (values) => {
    let last = values.find((one) => one !== null);
    return values.map((value) => last = value ?? last);
  };
  const tracks = ["cs", "deaths", "vision"].map((what) => ({ what, values: smooth(what) })).filter(({ values }) => values.some((value) => value !== null)).map(({ what, values }) => ({ what, values: whole(values) }));
  const show = { cs: MEASURES.cs.show, deaths: (value) => value.toFixed(1), vision: MEASURES.vision.show };
  const last = old.length - 1;
  return panel("Over time", chart({
    last, tracks: tracks.map(({ what, values }) => ({ title: MEASURES[what].name, height: 80, show: show[what], lines: [{ look: "you", values }] })),
    ticks: [[0, day(old[0].at)], [last, day(old[last].at)]],
    read: (at) => [h("b", null, day(old[at].at)), tracks.map(({ what, values }) => h("span", null, `${MEASURES[what].name} ${show[what](values[at])}`))],
    story: `Averages of ${SMOOTH} matches over your last ${old.length}.`,
    table: [["Day", ...tracks.map(({ what }) => MEASURES[what].name)], old.map((game, at) => [day(game.at), ...tracks.map(({ what, values }) => show[what](values[at]))])],
  }), h("p", { className: "quiet small" }, `Each point is the average of up to ${SMOOTH} matches.`));
}

function table(all, set) {
  const byRole = look === "roles";
  const groups = [...Map.groupBy(all.filter((game) => !byRole || game.role), (game) => byRole ? game.role : game.champion)].filter(([, games]) => games.length >= 3).sort((a, b) => b[1].length - a[1].length).slice(0, 12);
  const columns = ["cs", "csgap", "goldgap", "deaths", "vision"];
  const heads = ["CS/min", "CS at 10 min", "Gold at 15 min", "Deaths", "Vision/min"];
  return panel("Side by side", tabs("side", [["roles", "Roles"], ["champions", "Champions"]], look, set((value) => { look = value; })),
    tabPanel("side", look, groups.length ? h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, [byRole ? "Role" : "Champion", "Matches", "Won", ...heads].map((head) => h("th", { scope: "col" }, head)))),
      h("tbody", null, groups.map(([key, games]) => h("tr", null, h("td", null, byRole ? ROLES[key] : h("div", { className: "who" }, picture("champion", key, "face middle"), h("a", { className: "link", href: `#champions/${key}` }, championName(key)))),
        h("td", null, games.length), h("td", null, rate(wins(games), games.length)), columns.map((what) => { const value = average(what, games); return h("td", null, value === null ? "–" : MEASURES[what].show(value)); }))))))
      : h("p", { className: "quiet" }, "Three matches are needed for a line here."),
    groups.length > 0 && h("p", { className: "quiet small" }, "CS at 10 min and gold at 15 min are against your lane opponent.")));
}

function often(games) {
  const found = patterns(games.slice(0, 20));
  const list = (title, good) => {
    const some = found.filter((one) => one.good === good).slice(0, 4);
    return some.length > 0 && h("div", null, h("h3", null, title), h("ul", { className: "lines" }, some.map((one) => h("li", null, h("span", { className: "grow" }, one.text), h("b", null, `${one.part} of ${one.of}`)))));
  };
  return panel("What comes back", found.length ? [list("Goes well", true), list("Costs you", false), h("p", { className: "quiet small" }, `From your last ${count(Math.min(20, games.length), "match")} here.`)]
    : h("p", { className: "quiet" }, games.length < 5 ? "With five matches you see what often comes back." : "Nothing comes back often enough to name."));
}

/* Goals */

function goals(all, tools, again) {
  if (app.me.all) return panel("Your goals", h("p", { className: "quiet" }, "Goals belong to one account. Choose one at the top left to see and change them."));
  const mine = app.me.goals || [];
  const save = async (next, done) => {
    if (!await api("goals", { account: app.me.puuid, goals: next })) return tell("Your goals did not save. Try again");
    app.me.goals = next;
    again();
    say(done);
  };
  const spec = GOALS[adding.what];
  const add = (event) => {
    event.preventDefault();
    const to = Number(document.getElementById("goal-to").value);
    if (!Number.isFinite(to) || to < 0 || to > spec.most) return tell(`Choose a number from 0 to ${spec.most}`);
    save([...mine.filter((goal) => goal.what !== adding.what || goal.role !== adding.role), { ...adding, to }], "Goal added").then(() => document.getElementById("goal-what")?.focus());
  };
  return panel("Your goals",
    mine.length ? h("ul", { className: "goals" }, mine.map((goal, index) => {
      const some = all.map((game) => ({ game, met: reached(goal, game) })).filter((one) => one.met !== null).slice(0, 20);
      const met = some.filter((one) => one.met).length;
      return h("li", null, h("div", { className: "row apart tight" }, h("p", { className: "strong" }, goalText(goal)),
        h("button", { className: "link", "aria-label": `Remove the goal ${goalText(goal)}`, onclick: () => save(mine.filter((_, at) => at !== index), "Goal removed").then(() => document.getElementById("goal-what")?.focus()) }, "Remove")),
        some.length > 0 && h("div", { className: "pins", role: "img", "aria-label": `Newest first: ${some.map((one) => one.met ? "reached" : "missed").join(", ")}` }, some.map((one) => h("i", { className: one.met ? "w" : "l", title: `${one.met ? "Reached" : "Missed"} on ${championName(one.game.champion)}, ${day(one.game.at)}` }))),
        h("p", { className: "quiet small" }, some.length ? `Reached in ${met} of your last ${count(some.length, "match")}, newest first` : "No match for this goal yet"));
    })) : h("p", { className: "quiet" }, "Set a goal, and every match shows whether you reached it."),
    mine.length < 5 || mine.some((goal) => goal.what === adding.what && goal.role === adding.role) ? h("form", { className: "goal-form", onsubmit: add },
      select("goal-what", "What the goal is about", Object.keys(GOALS).map((what) => [what, MEASURES[what].name]), adding.what, (value) => { adding = { ...adding, what: value, to: GOALS[value].first }; again(); document.getElementById("goal-what").focus(); }),
      h("label", { className: "row tight" }, h("span", null, adding.what === "deaths" ? "at most" : "at least"), h("input", { type: "number", id: "goal-to", "aria-label": `${MEASURES[adding.what].name}, ${adding.what === "deaths" ? "at most" : "at least"}`, min: "0", max: String(spec.most), step: String(spec.step), value: String(adding.to), oninput: (event) => { adding.to = event.target.value; } }), adding.what === "kills" && h("span", null, "%")),
      select("goal-role", "Role of the goal", [["", "In every role"], ...Object.entries(ROLES).map(([key, text]) => [key, `As ${text}`])], adding.role, (value) => { adding.role = value; }),
      h("button", { className: "button" }, "Add goal")) : h("p", { className: "quiet small" }, "Five goals is the most. Remove one to add another."));
}
