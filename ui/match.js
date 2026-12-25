// The four tabs with everything about one match.

import { app, h, picture, name, championName, sideName, ROLES, count, thousands, short, clock, perMinute, percent, ratio, kdaText, sum, tone, usual, itemRow, fact, meter, panel, tabs } from "./core.js";
import { review, reached, goalText } from "./coach.js";
import { chart, minuteTicks, killMap, when } from "./chart.js";

/** Stays the same from match to match, so two matches are easy to compare. */
let tab = "overview";
/** The minute that the timeline opens at, after a click on a moment. */
let minute = null;

export function matchView(match, line, tools, start) {
  tab = start || tab;
  const place = h("div", { className: "stack", role: "tabpanel" });
  const holder = h("div", { className: "stack" });
  minute = null;
  const views = { overview, timeline, teams, runes };
  const show = (at) => {
    minute = Math.floor(at / 60);
    change("timeline");
    minute = null;
    place.querySelector(".chart svg")?.focus({ preventScroll: true });
  };
  const change = (to) => {
    tab = to;
    holder.replaceChildren(tabs("details", [["overview", "Overview"], ["timeline", "Timeline"], ["teams", "Teams"], ["runes", "Runes"]], tab, change), place);
    place.setAttribute("aria-labelledby", `tab-details-${tab}`);
    place.replaceChildren(...[views[tab](match, line, tools, show)].flat(Infinity).filter(Boolean));
  };
  change(tab);
  return holder;
}

const everyone = (match) => match.teams.flatMap((team) => team.players.map((player) => ({ ...player, team: team.id, win: team.win })));
const isMine = (match, player) => player.team === match.me?.team;
/** The words for whose match this is, which can be another player. */
const mineIs = () => app.other ? `${app.other.name}'s` : "Your";
const calls = (player) => player.me ? app.other?.name || "You" : championName(player.champion);

function sorted(match) {
  const order = Object.keys(ROLES);
  return [...match.teams].sort((a, b) => (b.id === match.me?.team) - (a.id === match.me?.team))
    .map((team) => ({ ...team, players: [...team.players].sort((a, b) => order.indexOf(a.role) - order.indexOf(b.role)) }));
}

function rival(match) {
  const all = everyone(match);
  const me = all.find((player) => player.me);
  const foe = me?.role && all.find((player) => player.team !== me.team && player.role === me.role);
  return { me, foe: foe || null };
}

/* Overview */

function overview(match, line, tools, show) {
  const { me, foe } = rival(match);
  // In Arena everybody is in one list, so there is no share of a team.
  const team = match.teams.length === 2 && match.teams.find((one) => one.id === match.me?.team);
  return [
    h("dl", { className: "facts" },
      fact("K / D / A", `${line.kills} / ${line.deaths} / ${line.assists}`, kdaText(ratio(line.kills, line.deaths, line.assists))),
      team && fact("Kill participation", percent(line.kills + line.assists, team.kills), `${count(team.kills, "team kill")}`),
      fact("CS per minute", perMinute(line), `${line.cs} CS`),
      fact("Damage", short(line.damage), team && `${percent(line.damage, sum(team.players, "damage"))} of the team`),
      fact("Gold", short(line.gold), `${Math.round(line.gold / Math.max(1, line.length / 60))} per minute`),
      fact("Vision score", line.vision)),
    coaching(match, line, show),
    h("div", { className: "halves" },
      versusUsual(match, line),
      foe && versusFoe(me, foe)),
    built(line),
    sorted(match).map((one) => scoreboard(match, one, line)),
  ];
}

/** What stood out, only in the user's own matches. */
function coaching(match, line, show) {
  if (app.other) return null;
  const found = review(match, line, usual(line.champion, line.id, line.role || ""));
  if (!found) return null;
  const list = (title, look, all, none) => panel(title, all.length ? h("ul", { className: "moments" }, all.map((one) => h("li", { className: look },
    h("div", { className: "grow" }, h("p", { className: "strong" }, one.title), one.text && h("p", { className: "quiet small" }, one.text)),
    one.at !== null && match.lead.length > 1 && h("button", { className: "link", "aria-label": `Show ${clock(one.at)} in the timeline`, onclick: () => show(one.at) }, `Show ${clock(one.at)}`)))) : h("p", { className: "quiet" }, none));
  const goals = (app.me?.goals || []).map((goal) => [goal, reached(goal, line)]).filter(([, met]) => met !== null);
  return [h("div", { className: "halves" }, list("What went well", "good", found.good, "Nothing stood out."), list("What cost you", "cost", found.cost, "Nothing stood out.")),
    goals.length > 0 && panel("Your goals", h("ul", { className: "lines" }, goals.map(([goal, met]) => h("li", null, h("span", { className: `strong ${met ? "win" : "loss"}` }, met ? "✓ Reached" : "✕ Missed"), h("span", null, goalText(goal))))))];
}

/** One comparison, with the player's own games. Nobody else's numbers are needed for that. */
function versusUsual(match, line) {
  const average = !app.other && (usual(line.champion, line.id, line.role || "") || usual(line.champion, line.id));
  if (!average || line.result === "Remake") return null;
  const minutes = line.length / 60;
  const team = match.teams.length === 2 && match.teams.find((one) => one.id === match.me?.team);
  const rows = [
    ["CS per minute", line.cs / minutes, average.cs, (value) => value.toFixed(1)],
    average.kills !== null && team?.kills > 0 && ["Kill participation", (line.kills + line.assists) / team.kills, average.kills, (value) => `${Math.round(value * 100)}%`],
    ["Damage per minute", line.damage / minutes, average.damage, thousands],
    ["Vision per minute", line.vision / minutes, average.vision, (value) => value.toFixed(2)],
  ].filter(Boolean);
  return panel("Compared with your average",
    h("table", null, h("thead", null, h("tr", null, ["", "This match", "Usually", ""].map((head) => h("th", { scope: "col" }, head)))),
      h("tbody", null, rows.map(([label, now, before, show]) => h("tr", null, h("td", null, label), h("td", { className: "strong" }, show(now)), h("td", { className: "quiet" }, show(before)),
        h("td", null, Math.abs(now - before) < before * 0.05 ? "About the same" : now > before ? "▲ Higher" : "▼ Lower"))))),
    h("p", { className: "quiet small" }, `From ${average.games} other ${average.own ? `matches on ${championName(line.champion)}` : "matches"}${average.role ? ` as ${ROLES[average.role]}` : ""}.`));
}

function versusFoe(me, foe) {
  const line = (label, key, show = (value) => value) => h("tr", null, h("td", null, label), h("td", { className: "strong" }, show(me[key])), h("td", null, show(foe[key])));
  return panel(`${mineIs()} lane: ${ROLES[me.role]}`,
    h("table", null, h("thead", null, h("tr", null, h("th", { scope: "col" }, ""), h("th", { scope: "col" }, h("div", { className: "who" }, picture("champion", me.champion, "tiny"), calls(me))),
      h("th", { scope: "col" }, h("div", { className: "who" }, picture("champion", foe.champion, "tiny"), championName(foe.champion))))),
      h("tbody", null, h("tr", null, h("td", null, "K / D / A"), h("td", { className: "strong" }, `${me.kills} / ${me.deaths} / ${me.assists}`), h("td", null, `${foe.kills} / ${foe.deaths} / ${foe.assists}`)),
        line("Damage", "damage", thousands), line("Gold", "gold", thousands), line("CS", "cs"), line("Vision score", "vision"))));
}

/** Only for games that Pinkpoint watched, because League does not keep this. */
function built(line) {
  if (!line.build) return null;
  const items = line.build.items.filter(([, id]) => app.catalog.item?.[id]);
  return panel("Your build",
    h("ol", { className: "order" }, items.map(([at, id]) => h("li", null, picture("item", id, "item", true), h("span", { className: "quiet small" }, clock(at))))),
    skillOrder(line.build.skills));
}

function skillOrder(skills) {
  return h("div", { className: "skills", role: "img", "aria-label": `Skill order: ${[...skills].join(", ")}` },
    ["Q", "W", "E", "R"].map((key) => h("div", { "aria-hidden": "true" }, h("b", null, key), [...skills].map((one, level) => h("i", { className: one === key ? "on" : "" }, one === key ? level + 1 : "")))));
}

function scoreboard(match, team, line, tools) {
  const versus = match.teams.length === 2;
  const ours = team.id === match.me?.team;
  const most = Math.max(1, ...everyone(match).map((player) => player.damage));
  const result = line.result === "Remake" ? "Remake" : team.win ? "Win" : "Loss";
  return h("div", { className: "wide panel" }, h("table", null,
    h("caption", null, h("span", { className: "strong" }, versus ? sideName(ours) : "All players"), versus && h("span", { className: `strong ${tone(result)}` }, result),
      h("span", { className: "quiet" }, [count(team.kills, "kill"), `${short(team.gold)} gold`].join(" · "))),
    h("thead", null, h("tr", null, ["Player", "K / D / A", "Damage", "Gold", "CS", "Vision", "Items"].map((text) => h("th", { scope: "col" }, text)))),
    h("tbody", null, team.players.map((player) => h("tr", { className: player.me ? "me" : "" },
      h("td", null, who(player, tools)),
      h("td", null, `${player.kills} / ${player.deaths} / ${player.assists}`),
      h("td", null, thousands(player.damage), meter(player.damage / most, player.me && "own")),
      h("td", null, short(player.gold)), h("td", null, player.cs), h("td", null, player.vision),
      h("td", null, itemRow(player.items)))))));
}

function who(player, tools) {
  const label = player.name || championName(player.champion);
  return h("div", { className: "who" }, picture("champion", player.champion, "face middle", Boolean(player.name)),
    tools && player.puuid && player.name && !player.me
      ? h("button", { className: "link", title: `Open ${player.name}#${player.tag}`, onclick: () => tools.openPlayer(player.puuid) }, label)
      : h("span", { className: "cut" }, label),
    player.role && h("span", { className: "quiet small" }, ROLES[player.role]));
}

/* Timeline */

const ahead = (value) => value === 0 ? "even" : `${short(Math.abs(value))} ${value > 0 ? "ahead" : "behind"}`;

function timeline(match) {
  const last = match.lead.length - 1;
  if (match.teams.length !== 2 || last < 1) return h("p", { className: "quiet" }, "League has no timeline of this match.");
  const { me, foe } = rival(match);
  const mine = match.series?.[me?.id];
  const theirs = foe && match.series?.[foe.id];
  const all = new Map(everyone(match).map((player) => [player.id, player]));
  const kills = match.kills.map((kill) => {
    const killer = all.get(kill.killer);
    const victim = all.get(kill.victim);
    return { ...kill, killer, victim, ours: victim ? !isMine(match, victim) : false, me: [kill.killer, kill.victim, ...kill.assists].includes(me?.id) };
  }).filter((kill) => kill.victim);
  const events = match.events.map((event) => ({ ...event, ours: event.mine }));
  const lines = (key) => [theirs && { look: "foe", values: theirs[key] }, { look: "you", values: mine[key] }].filter(Boolean);
  const [map, light] = match.map === 11 ? killMap(kills) : [null, () => {}];
  const tracks = [
    { title: `Gold, ${sideName(true).toLowerCase()} against the other`, height: 110, split: true, show: (value) => value ? `${value > 0 ? "+" : "−"}${short(Math.abs(value))}` : "0", lines: [{ look: "team", values: match.lead }] },
    { title: "Kills", height: 40, marks: kills.map((kill) => ({ at: kill.at / 60, ours: kill.ours, look: kill.me ? "you" : "" })) },
    { title: "Dragons, Barons, towers", height: 40, marks: events.map((event) => ({ at: event.at / 60, ours: event.ours })) },
    ...(mine ? [["gold", `${mineIs()} gold`], ["xp", `${mineIs()} experience`], ["cs", `${mineIs()} CS`]].map(([key, title]) =>
      ({ title: theirs ? `${title}, dashed: ${championName(foe.champion)}` : title, height: 80, floor: 0, show: short, lines: lines(key) })) : []),
  ];
  const at = (minute) => (one) => Math.floor(one.at / 60) === minute;
  const list = h("ul", { className: "lines small", "aria-label": "In this minute" });
  const told = (kill) => `${kill.killer ? calls(kill.killer) : "A tower or minions"} killed ${kill.victim.me && !app.other ? "you" : calls(kill.victim)}`;
  const moved = (minute) => {
    light(minute);
    const now = [...kills.filter(at(minute)).map((kill) => [kill.at, told(kill), kill.ours]),
      ...events.filter(at(minute)).map((event) => [event.at, `${event.what} for ${sideName(event.ours).toLowerCase()}`, event.ours])].sort((a, b) => a[0] - b[0]);
    list.replaceChildren(...(now.length ? now.map(([time, text, ours]) => h("li", null, when(time), h("span", { className: ours ? "win" : "loss" }, text)))
      : [h("li", { className: "quiet" }, "No kills or objectives in this minute")]));
  };
  const value = (key, minute) => mine[key][Math.min(minute, mine[key].length - 1)];
  const gap = (key, minute) => theirs ? ` (${ahead(value(key, minute) - theirs[key][Math.min(minute, theirs[key].length - 1)])})` : "";
  const read = (minute) => [h("b", null, `${minute} min`), h("span", null, `Team ${ahead(match.lead[minute])}`),
    mine && [h("span", null, `Level ${value("level", minute)}`), h("span", null, `${short(value("gold", minute))} gold${gap("gold", minute)}`), h("span", null, `${value("cs", minute)} CS${gap("cs", minute)}`)]];
  const graph = chart({
    last, tracks, ticks: minuteTicks(last), read, moved, start: Math.min(last, minute ?? Math.round(last / 2)),
    story: `Timeline of ${last} minutes. Gold difference of the teams: best ${ahead(Math.max(...match.lead))}, worst ${ahead(Math.min(...match.lead))}, at the end ${ahead(match.lead[last])}.`,
    table: [["Minute", "Team gold", ...(mine ? ["gold", "XP", "CS"].map((what) => `${mineIs()} ${what}`).concat("Level") : []), "Events"], match.lead.map((lead, minute) => [minute, ahead(lead),
      ...(mine ? ["gold", "xp", "cs", "level"].map((key) => thousands(value(key, minute))) : []),
      [...kills.filter(at(minute)).map((kill) => `${clock(kill.at)} ${told(kill)}`), ...events.filter(at(minute)).map((event) => `${clock(event.at)} ${event.what} for ${sideName(event.ours).toLowerCase()}`)].join("; ")])],
  });
  return h("div", { className: "timeline" }, h("div", { className: "panel" }, graph), h("div", { className: "side" }, map, h("div", { className: "panel" }, h("h2", null, "In this minute"), list)));
}

/* Teams */

function teams(match, line, tools) {
  const versus = match.teams.length === 2;
  const most = Math.max(1, ...everyone(match).map((player) => player.damage));
  const bans = (team) => team.bans?.length > 0 && h("div", { className: "row" }, h("span", { className: "quiet" }, "Bans"), h("div", { className: "items" }, team.bans.map((id) => picture("champion", id, "face middle", true))));
  return sorted(match).map((team) => {
    const heads = [["Damage", (all) => thousands(all.physical + all.magic + all.true)], ["Taken", (all) => thousands(all.taken)], ["Healed", (all) => thousands(all.healed)],
      ["To towers", (all) => thousands(all.towers)], ["To objectives", (all) => thousands(all.objectives)], ["Crowd control", (all) => `${all.crowd} s`],
      ["Wards", (all) => `${all.wards} placed, ${all.cleared} cleared`]];
    return [scoreboard(match, team, line, tools), h("div", { className: "panel" },
      h("div", { className: "row apart" }, versus && h("p", null, [count(team.towers, "tower"), count(team.dragons, "dragon"), count(team.grubs, "Voidgrub"), count(team.heralds, "Rift Herald"), count(team.barons, "Baron"), count(team.inhibitors, "inhibitor")].join(" · ")), bans(team)),
      h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, ["Champion", "Kind of damage", ...heads.map(([text]) => text)].map((text) => h("th", { scope: "col" }, text)))),
        h("tbody", null, team.players.map((player) => h("tr", { className: player.me ? "me" : "" }, h("td", null, h("div", { className: "who" }, picture("champion", player.champion, "face middle"), championName(player.champion))),
          h("td", null, kinds(player.totals, most)), heads.map(([, show]) => h("td", null, show(player.totals)))))))), legend())];
  });
}

export const legend = () => h("p", { className: "legend small quiet" }, [["physical", "Physical"], ["magic", "Magic"], ["true", "True"]].map(([look, text]) => h("span", null, h("i", { className: look }), text)));

function kinds(totals, most) {
  const parts = ["physical", "magic", "true"];
  const bar = h("div", { className: "split", role: "img", "aria-label": parts.map((key) => `${key} ${thousands(totals[key])}`).join(", "), title: parts.map((key) => `${key} ${thousands(totals[key])}`).join(", ") }, parts.map((key) => {
    const part = h("i", { className: key });
    part.style.width = `${100 * totals[key] / most}%`;
    return part;
  }));
  bar.style.minWidth = "120px";
  return bar;
}

/* Runes */

let looking = null;

function runes(match) {
  const all = sorted(match).flatMap((team) => team.players.map((player) => ({ ...player, ours: team.id === match.me?.team })));
  const holder = h("div", { className: "stack" });
  const pick = (id) => {
    looking = id;
    const player = all.find((one) => one.id === id) || all.find((one) => one.me) || all[0];
    const focused = document.activeElement?.id;
    holder.replaceChildren(h("div", { className: "pick", role: "group", "aria-label": "Player" }, all.map((one) => h("button", {
      id: `runes-${one.id}`, "aria-pressed": String(one.id === player.id), "aria-label": one.me ? `${championName(one.champion)}, ${app.other?.name || "you"}` : championName(one.champion), title: championName(one.champion), onclick: () => pick(one.id),
    }, picture("champion", one.champion, "face")))),
    h("div", { className: "panel" }, h("h2", null, `${player.me ? `${mineIs()} runes` : `Runes of ${championName(player.champion)}`}`),
      h("p", { className: "row quiet" }, player.spells.map((id) => h("span", { className: "who" }, picture("spell", id, "spell"), name("spell", id)))),
      h("div", { className: "halves" }, [player.runes.slice(0, 4), player.runes.slice(4)].map((part, index) => h("div", { className: "stack" },
        h("h3", { className: "who" }, picture("style", index ? player.style : player.primary, "tiny"), name("style", index ? player.style : player.primary)),
        h("ul", { className: "stack" }, part.map((rune, place) => h("li", { className: "row tight" }, picture("rune", rune.id, index || place ? "rune" : "rune key"),
          h("div", null, h("p", { className: index || place ? "" : "strong" }, name("rune", rune.id)), h("p", { className: "quiet small" }, told(rune)))))))))));
    if (focused) document.getElementById(focused)?.focus();
  };
  pick(looking);
  return holder;
}

/** What League counted for a rune, such as "Total Damage: 1,204". */
function told(rune) {
  const texts = app.catalog.rune?.[rune.id]?.counts || [];
  return texts.map((text) => text.replace(/:@eogvar(\d)@/g, (_, at) => `:${String(rune.counted[at - 1] || 0).padStart(2, "0")}`).replace(/@eogvar(\d)@/g, (_, at) => thousands(rune.counted[at - 1] || 0)).replace(/<[^>]*>/g, "")).filter((text) => !text.includes("@")).join(" · ");
}
