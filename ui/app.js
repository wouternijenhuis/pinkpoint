"use strict";

const main = document.getElementById("main");
const narrow = matchMedia("(max-width: 1199px)");
const QUEUES = { 400: "Normal", 420: "Solo/Duo", 430: "Normal", 440: "Flex", 450: "ARAM", 480: "Swiftplay", 490: "Quickplay", 1700: "Arena" };

let catalog = {};
let me = null;
let other = null;
let shown = "";
let selected = null;
let reading = false;
let filters = { queue: "", champion: "", custom: false };
let order = { by: "games", down: true };
const details = new Map();

/** Builds an element. Text always goes in as text, never as HTML. */
function h(tag, props, ...children) {
  const svg = ["svg", "path", "line", "circle", "text", "g", "clipPath", "rect"].includes(tag);
  const element = svg ? document.createElementNS("http://www.w3.org/2000/svg", tag) : document.createElement(tag);
  for (const [name, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (name === "checked" || name === "value" || name === "disabled") element[name] = value;
    else element.setAttribute(name === "className" ? "class" : name, value === true ? "" : value);
  }
  element.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false));
  return element;
}

async function api(path, body) {
  const options = body ? { method: "POST", body: JSON.stringify(body) } : {};
  try {
    const answer = await fetch(`/api/${path}`, options);
    return answer.ok ? await answer.json() : null;
  } catch {
    return null;
  }
}

function say(text) {
  document.getElementById("status").textContent = text;
}

let hiding = 0;

/** Shows a short message at the bottom, for things that take a moment or fail. */
function tell(text, stays) {
  const box = document.getElementById("message");
  box.textContent = text;
  box.hidden = !text;
  clearTimeout(hiding);
  if (!stays) hiding = setTimeout(() => { box.hidden = true; }, 4000);
}

const name = (kind, id) => catalog[kind]?.[id]?.name || "";
const championName = (id) => name("champion", id) || "Unknown champion";
const queueName = (id) => QUEUES[id] || name("queue", id) || "Other";

/** A picture with its name as tooltip. `spoken` is for pictures without text beside them. */
function picture(kind, id, look, spoken) {
  const label = name(kind, id);
  const blank = () => h("span", { className: `blank ${look}` });
  if (!id || id < 0) return blank();
  return h("img", {
    className: look, src: `/img/${kind}/${id}`, alt: spoken ? label : "", title: label || null, 
    onerror: (event) => event.target.replaceWith(blank()),
  });
}

const count = (number, thing) => `${number} ${thing}${number === 1 ? "" : "s"}`;
const thousands = (number) => number.toLocaleString("en-GB");
const short = (number) => Math.abs(number) >= 1000 ? `${(number / 1000).toFixed(1)}k` : `${number}`;
const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
const time = (at) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
const perMinute = (game) => (game.cs / Math.max(1, game.length / 60)).toFixed(1);
const percent = (part, whole) => `${Math.round(100 * part / Math.max(1, whole))}%`;
const ratio = (kills, deaths, assists) => deaths ? ((kills + assists) / deaths).toFixed(1) : kills + assists ? "Perfect" : "0.0";
const sum = (list, key) => list.reduce((total, one) => total + one[key], 0);
const kda = (list) => ratio(sum(list, "kills"), sum(list, "deaths"), sum(list, "assists"));
const kdaText = (value) => value === "Perfect" ? "Perfect KDA" : `${value} KDA`;
const wins = (list) => list.filter((game) => game.result === "Win").length;
const losses = (list) => list.filter((game) => game.result === "Loss").length;
const tone = (result) => ({ Win: "win", Loss: "loss" })[result] || "quiet";

function day(at) {
  const date = new Date(at);
  const midnight = new Date();
  midnight.setHours(0, 0, 0, 0);
  const ago = Math.ceil((midnight - date) / 86400000);
  if (ago <= 0) return "Today";
  if (ago === 1) return "Yesterday";
  const year = date.getFullYear() === midnight.getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short", year });
}

const person = () => other || me;
const sideName = (ours) => ours ? (other ? "Their team" : "Your team") : (other ? "Opponents" : "Enemy team");

/* Header */

function rankText(rank) {
  if (!rank.tier) return "Unranked";
  const tier = rank.tier[0] + rank.tier.slice(1).toLowerCase();
  const top = ["MASTER", "GRANDMASTER", "CHALLENGER"].includes(rank.tier);
  const division = top ? "" : ` ${{ I: 1, II: 2, III: 3, IV: 4 }[rank.division] || ""}`;
  return `${tier}${division}`;
}

/** League does not tell the losses of other players, and sends 0 instead. */
function record({ wins, losses }) {
  if (other && !losses) return wins ? count(wins, "win") : "";
  return wins + losses ? `${wins}W ${losses}L · ${percent(wins, wins + losses)} wins` : "No ranked games";
}

function drawHeader() {
  const who = document.getElementById("who");
  const shownPerson = person();
  if (!shownPerson?.name) {
    who.replaceChildren(h("h1", null, "Pinkpoint"));
  } else {
    who.replaceChildren(
      ...(other ? [h("button", { className: "button", onclick: goHome }, "Back to me")] : []),
      h("div", { className: "person" },
        h("img", { src: `/img/profile/${shownPerson.icon}`, alt: "", onerror: (event) => event.target.replaceWith(h("span", { className: "blank" })) }),
        h("div", { className: "cut" },
          h("h1", { className: "cut" }, shownPerson.name),
          h("p", { className: "quiet small" }, `#${shownPerson.tag} · Level ${shownPerson.level}`))),
      ...(shownPerson.ranks || []).map((rank) => h("div", { className: "rank" },
        h("p", null, h("span", { className: "quiet" }, `${rank.name} `), h("b", null, rankText(rank)), rank.tier && ` ${rank.lp} LP`),
        h("p", { className: "quiet small" }, record(rank)))));
  }
  const notice = document.getElementById("notice");
  if (me?.state === "off" && me.matches.length) {
    notice.replaceChildren(h("span", null, "The League companion is off, so nothing here updates."),
      h("button", { className: "button main", onclick: turnOn }, "Turn on"));
  } else if (me?.state === "closed" && me.name) {
    notice.replaceChildren(h("span", null, "League is closed. You see the matches saved on this PC."));
  } else {
    notice.replaceChildren();
  }
}

async function turnOn() {
  await api("settings", { name: "companion", value: true });
  await refresh();
}

/* Matches */

function filtered() {
  return (person()?.matches || []).filter((game) =>
    (filters.custom || !game.custom)
    && (!filters.queue || queueName(game.queue) === filters.queue)
    && (!filters.champion || String(game.champion) === filters.champion));
}

function options(all, values, current) {
  return [h("option", { value: "" }, all), ...values.map(([value, text]) =>
    h("option", { value, selected: String(value) === current }, text))];
}

function queueSelect() {
  const games = (person()?.matches || []).filter((game) => filters.custom || !game.custom);
  const names = [...new Set(games.map((game) => queueName(game.queue)))].sort();
  if (filters.queue && !names.includes(filters.queue)) names.push(filters.queue);
  return h("select", { id: "queue", "aria-label": "Queue", onchange: (event) => { filters.queue = event.target.value; draw(); } },
    options("All queues", names.map((one) => [one, one]), filters.queue));
}

function championSelect() {
  const ids = [...new Set((person()?.matches || []).map((game) => game.champion))];
  const list = ids.map((id) => [id, championName(id)]).sort((a, b) => a[1].localeCompare(b[1]));
  return h("select", { id: "champion", "aria-label": "Champion", onchange: (event) => { filters.champion = event.target.value; draw(); } },
    options("All champions", list, filters.champion));
}

function matchRow(game) {
  const remake = game.result === "Remake";
  const change = Number.isInteger(game.lp) ? `${game.lp < 0 ? "−" : "+"}${Math.abs(game.lp)} LP` : null;
  return h("li", {
    className: `match ${{ Win: "won", Loss: "lost" }[game.result] || ""}`, role: "option", id: `match-${game.id}`,
    "aria-selected": String(game.id === selected), tabindex: game.id === selected ? "0" : "-1",
    "aria-label": [game.result, change, championName(game.champion), queueName(game.queue),
      `${count(game.kills, "kill")}, ${count(game.deaths, "death")}, ${count(game.assists, "assist")}`,
      `${perMinute(game)} CS per minute`, `${Math.round(game.length / 60)} minutes`, time(game.at)].filter(Boolean).join(", "),
    onclick: () => choose(game.id, true),
  },
    h("div", null, h("p", { className: `strong ${tone(game.result)}` }, game.result), change && h("p", { className: "small" }, change)),
    picture("champion", game.champion, "champion"),
    h("div", { className: "cut" }, h("p", { className: "cut strong" }, championName(game.champion)), h("p", { className: "quiet small cut" }, queueName(game.queue))),
    h("div", null, h("p", { className: "strong" }, `${game.kills} / ${game.deaths} / ${game.assists}`),
      h("p", { className: "quiet small" }, remake ? "" : kdaText(ratio(game.kills, game.deaths, game.assists)))),
    h("div", null, h("p", null, perMinute(game)), h("p", { className: "quiet small" }, "CS/min")),
    itemRow(game.items),
    h("div", { className: "end" }, h("p", null, clock(game.length)), h("p", { className: "quiet small" }, time(game.at))));
}

function itemRow(items) {
  return h("div", { className: "items" }, items.map((id) => picture("item", id, "item", true)));
}

function drawMatches() {
  const games = filtered();
  if (!person()?.matches?.length) return void main.replaceChildren(nothingYet());
  if (!games.some((game) => game.id === selected)) {
    selected = games[0]?.id ?? null;
    reading = false;
  }
  const groups = [];
  for (const game of games) {
    const label = day(game.at);
    if (groups.at(-1)?.label !== label) groups.push({ label, games: [] });
    groups.at(-1).games.push(game);
  }
  const rows = games.length
    ? h("div", { className: "rows", role: "listbox", "aria-label": "Matches", onkeydown: listKeys }, groups.map((group, index) => {
      const counted = group.games.filter((game) => game.result !== "Remake");
      return h("div", { role: "group", "aria-labelledby": `day-${index}` },
        h("div", { className: "day", role: "presentation" }, h("h2", { id: `day-${index}`, role: "presentation" }, group.label),
          counted.length > 0 && h("p", { className: "quiet small" }, `${wins(counted)}W ${losses(counted)}L · ${kdaText(kda(counted))}`)),
        h("ul", { role: "presentation" }, group.games.map(matchRow)));
    }))
    : h("div", { className: "empty" }, h("h2", null, "No matches with these filters"),
      h("button", { className: "button", onclick: () => { filters = { queue: "", champion: "", custom: filters.custom }; draw(); } }, "Clear filters"));
  const hasCustom = person().matches.some((game) => game.custom);
  main.replaceChildren(h("div", { id: "matches", className: reading ? "reading" : "" },
    h("section", { className: "list", "aria-label": "Match list" },
      h("div", { className: "filters" }, queueSelect(), championSelect(),
        hasCustom && h("label", { className: "tick" }, h("input", {
          type: "checkbox", id: "custom", checked: filters.custom,
          onchange: (event) => { filters.custom = event.target.checked; draw(); },
        }), "Custom games"),
        h("p", { className: "count quiet small" }, games.length === 1 ? "1 match" : `${games.length} matches`)),
      rows),
    h("section", { className: "detail", "aria-label": "Match details", tabindex: "-1" })));
  drawDetail();
}

function nothingYet() {
  if (me?.state === "off") {
    return h("div", { className: "empty" }, h("h2", null, "See your matches here"),
      h("p", null, "Turn on the League companion. It reads your matches from the League client on this PC, without a login."),
      h("button", { className: "button main", onclick: turnOn }, "Turn on League companion"));
  }
  if (other) return h("div", { className: "empty" }, h("h2", null, "No matches to show"), h("p", null, "League shows no recent matches of this player."));
  if (me?.state === "on") return h("div", { className: "empty" }, h("h2", null, "No matches yet"), h("p", null, "Play a game and it appears here."));
  return h("div", { className: "empty" }, h("h2", null, "Open League of Legends"),
    h("p", null, "Your matches appear here as soon as the client is open."));
}

function choose(id, open) {
  selected = id;
  for (const row of main.querySelectorAll(".match")) {
    const current = row.id === `match-${id}`;
    row.setAttribute("aria-selected", String(current));
    row.tabIndex = current ? 0 : -1;
    if (current) {
      row.focus({ preventScroll: true });
      row.scrollIntoView({ block: "nearest" });
    }
  }
  if (open && narrow.matches) setReading(true);
  drawDetail();
  if (reading) main.querySelector(".back")?.focus();
}

/** On a small window the details cover the list. */
function setReading(on) {
  reading = on;
  document.getElementById("matches")?.classList.toggle("reading", on);
  updateCover();
}

function updateCover() {
  const list = main.querySelector(".list");
  if (list) list.inert = reading && narrow.matches;
}

function closeDetail() {
  setReading(false);
  document.getElementById(`match-${selected}`)?.focus();
}

function listKeys(event) {
  const games = filtered();
  const at = games.findIndex((game) => game.id === selected);
  const to = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: games.length - 1, PageDown: at + 8, PageUp: at - 8 }[event.key];
  if (event.key === "Enter" || event.key === " ") choose(selected, true);
  else if (to !== undefined) choose(games[Math.max(0, Math.min(games.length - 1, to))].id, false);
  else return;
  event.preventDefault();
}

/* Details */

async function drawDetail() {
  const place = main.querySelector(".detail");
  const line = person()?.matches?.find((game) => game.id === selected);
  updateCover();
  if (!place) return;
  if (!line) return void place.replaceChildren();
  const key = `${line.id}/${person().puuid}`;
  if (details.get(key) === undefined) {
    place.replaceChildren(...detailTop(line, null), h("p", { className: "quiet" }, "Loading the match…"));
    place.setAttribute("aria-busy", "true");
    const answer = await api(`match/${key}`);
    if (answer) details.set(key, answer);
    if (!place.isConnected || key !== `${selected}/${person()?.puuid}`) return;
    place.removeAttribute("aria-busy");
  }
  const match = details.get(key);
  const back = document.activeElement?.classList.contains("back");
  place.replaceChildren(...detailTop(line, match), ...(match ? detailRest(match, line) : [
    h("div", null, h("h2", null, "The full match is not available"),
      h("p", { className: "quiet" }, person().state === "on" || person().state === "other"
        ? "League did not send it. Try again in a moment." : "Open League to see runes, all players and the gold graph."),
      (person().state === "on" || person().state === "other") && h("button", { className: "button", onclick: drawDetail }, "Try again"))]));
  place.scrollTop = 0;
  if (back) place.querySelector(".back")?.focus();
}

function detailTop(line, match) {
  const team = match?.teams.find((one) => one.id === match.me?.team);
  const number = (label, value) => h("div", null, h("dt", null, label), h("dd", null, value));
  return [
    h("button", { className: "button back", onclick: closeDetail }, "Back to matches"),
    h("header", { className: "title" }, picture("champion", line.champion, "champion"),
      h("div", null, h("h1", null, championName(line.champion)),
        h("p", null, h("span", { className: `strong ${tone(line.result)}` }, line.result),
          h("span", { className: "quiet" }, ` · ${queueName(line.queue)} · ${clock(line.length)} · ${day(line.at)} ${time(line.at)}`))),
      itemRow(line.items)),
    h("dl", { className: "numbers" },
      number(kdaText(ratio(line.kills, line.deaths, line.assists)), `${line.kills} / ${line.deaths} / ${line.assists}`),
      team && number("Took part in kills", percent(line.kills + line.assists, team.kills)),
      number(team ? `Damage · ${percent(line.damage, sum(team.players, "damage"))} of team` : "Damage", thousands(line.damage)),
      number(`CS · ${perMinute(line)} per min`, line.cs),
      number("Gold", thousands(line.gold)),
      number("Vision score", line.vision)),
  ];
}

function detailRest(match, line) {
  const versus = match.teams.length === 2;
  const most = Math.max(1, ...match.teams.flatMap((team) => team.players.map((player) => player.damage)));
  const mine = match.me?.team;
  const teams = [...match.teams].sort((a, b) => (b.id === mine) - (a.id === mine));
  return [
    versus && match.lead.length > 1 && goldSection(match),
    match.me?.runes?.length > 0 && h("section", null, h("h2", null, "Runes"), runes(match.me.primary, match.me.style, match.me.runes)),
    h("section", { className: "stacks" }, teams.map((team) => teamTable(team, team.id === mine, versus, most, line))),
  ].filter(Boolean);
}

function runes(primary, secondary, ids) {
  const column = (style, list, first) => h("div", null, h("h3", null, name("style", style) || "Runes"),
    h("ul", null, list.map((id, index) => h("li", null, picture("rune", id, first && index === 0 ? "rune key" : "rune"),
      h("span", { className: first && index === 0 ? "strong" : "" }, name("rune", id) || "Unknown rune")))));
  const shards = ids.slice(6);
  return h("div", { className: "runes" }, column(primary, ids.slice(0, 4), true), column(secondary, ids.slice(4, 6), false),
    shards.length > 0 && h("div", null, h("h3", null, "Shards"), h("ul", null, shards.map((id) =>
      h("li", null, picture("rune", id, "rune"), h("span", null, name("rune", id) || "Unknown shard"))))));
}

function teamTable(team, ours, versus, most, line) {
  const label = versus || ours ? sideName(ours) : "Other players";
  const result = line.result === "Remake" ? "Remake" : team.win ? "Win" : "Loss";
  const head = (text, look) => h("th", { scope: "col", className: look }, text);
  return h("table", { className: "team" },
    h("caption", null, h("span", { className: "strong" }, label), versus && h("span", { className: `strong ${tone(result)}` }, ` · ${result}`),
      h("span", { className: "quiet" }, `${count(team.kills, "kill")} · ${short(team.gold)} gold`
        + (versus ? ` · ${count(team.towers, "tower")} · ${count(team.dragons, "dragon")} · ${count(team.barons, "Baron")}` : ""))),
    h("thead", null, h("tr", null, head("Player"), head("K / D / A"), head("Damage"), head("Gold"), head("CS"), head("Vision"), head("Items", "wide"))),
    h("tbody", null, team.players.map((player) => {
      const label = player.name || championName(player.champion);
      return h("tr", { className: player.me ? "me" : "" },
        h("td", null, h("div", { className: "player" }, picture("champion", player.champion, "champion", Boolean(player.name)),
          player.puuid && player.name && !player.me
            ? h("button", { className: "link", title: `Open ${player.name}#${player.tag}`, onclick: () => openPlayer(player.puuid) }, label)
            : h("span", { className: "cut you" }, label))),
        h("td", null, `${player.kills} / ${player.deaths} / ${player.assists}`),
        h("td", null, thousands(player.damage), meter(player.damage / most)),
        h("td", null, short(player.gold)),
        h("td", null, player.cs),
        h("td", null, player.vision),
        h("td", { className: "wide" }, itemRow(player.items)));
    })));
}

function meter(part) {
  const fill = h("i");
  fill.style.width = `${Math.round(part * 100)}%`;
  return h("div", { className: "bar", "aria-hidden": "true" }, fill);
}

function goldSection(match) {
  const events = match.events.filter((event) => event.what !== "Voidgrub");
  const last = match.lead.length - 1;
  const best = Math.max(...match.lead);
  const worst = Math.min(...match.lead);
  const story = `Gold difference per minute. Best ${lead(best)}, worst ${lead(worst)}, at the end ${lead(match.lead[last])}.`;
  return h("section", null, h("h2", null, "Gold difference"),
    h("p", { className: "quiet small" }, `Above the line, ${sideName(true).toLowerCase()} was ahead. Dots mark dragons, Barons and Rift Heralds: blue above for that team, orange below for the other.`),
    goldChart(match, events, story),
    h("details", null, h("summary", null, "Times of dragons, Barons and towers"),
      h("ol", { className: "events" }, match.events.map((event) => h("li", null, h("time", null, clock(event.at)), h("span", null, event.what),
        h("span", { className: event.mine ? "win" : "loss" }, sideName(event.mine)))))),
    h("details", null, h("summary", null, "Gold difference as a table"),
      h("ol", { className: "events" }, match.lead.map((value, minute) => h("li", null, h("time", null, `${minute} min`), h("span", null, lead(value)))))));
}

function lead(value) {
  return value === 0 ? "even" : `${short(Math.abs(value))} ${value > 0 ? "ahead" : "behind"}`;
}

function goldChart(match, events, story) {
  const [width, height, left, right] = [800, 200, 44, 8];
  const [top, bottom] = [16, 164];
  const values = match.lead;
  const last = values.length - 1;
  const step = [1000, 2000, 5000, 10000, 20000].find((one) => Math.max(...values.map(Math.abs)) <= one * 2) || 50000;
  const high = Math.max(step, Math.ceil(Math.max(...values) / step) * step);
  const low = Math.min(-step, Math.floor(Math.min(...values) / step) * step);
  const box = h("div", { className: "chart" });

  const paint = (wide) => {
    const x = (minute) => left + (wide - left - right) * Math.min(1, minute / last);
    const y = (value) => top + (bottom - top) * (high - value) / (high - low);
    const line = values.map((value, minute) => `${minute ? "L" : "M"}${x(minute).toFixed(1)} ${y(value).toFixed(1)}`).join("");
    const area = `${line}L${x(last)} ${y(0)}L${x(0)} ${y(0)}Z`;
    const levels = [];
    for (let value = low; value <= high; value += step) levels.push(value);
    const every = last > 30 ? 10 : 5;
    const minutes = Array.from({ length: Math.floor(last / every) + 1 }, (_, index) => index * every);
    const cross = h("line", { className: "cross", y1: top, y2: bottom, visibility: "hidden" });
    const dot = h("circle", { className: "dot", r: 5, visibility: "hidden" });
    const tip = h("div", { className: "tip", hidden: true });
    const major = events.filter((event) => !["Tower", "Inhibitor"].includes(event.what));

    let minute = last;
    const point = (to) => {
      minute = Math.max(0, Math.min(last, to));
      const near = events.filter((event) => Math.floor(event.at / 60) === minute);
      for (const [part, props] of [[cross, { x1: x(minute), x2: x(minute) }], [dot, { cx: x(minute), cy: y(values[minute]) }]]) {
        for (const [key, value] of Object.entries(props)) part.setAttribute(key, value);
        part.setAttribute("visibility", "visible");
      }
      tip.replaceChildren(h("b", null, lead(values[minute])), h("span", { className: "quiet" }, `${minute} min`),
        ...near.map((event) => h("div", null, `${event.what} · ${sideName(event.mine).toLowerCase()}`)));
      tip.hidden = false;
      const room = x(minute) > wide / 2;
      tip.style.left = room ? "auto" : `${x(minute) + 12}px`;
      tip.style.right = room ? `${wide - x(minute) + 12}px` : "auto";
    };
    const clear = () => {
      tip.hidden = true;
      cross.setAttribute("visibility", "hidden");
      dot.setAttribute("visibility", "hidden");
    };
    const svg = h("svg", {
      viewBox: `0 0 ${wide} ${height}`, role: "img", tabindex: "0", "aria-label": `${story} Use the left and right arrow keys to read each minute.`,
      onpointermove: (event) => point(Math.round((event.clientX - svg.getBoundingClientRect().left - left) / (wide - left - right) * last)),
      onpointerleave: clear, onblur: clear,
      onkeydown: (event) => {
        const change = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
        if (!change) return;
        event.preventDefault();
        point(tip.hidden ? minute : minute + change);
        say(tip.innerText.replaceAll("\n", ", "));
      },
    },
      h("clipPath", { id: "above" }, h("rect", { x: 0, y: 0, width: wide, height: y(0) })),
      h("clipPath", { id: "below" }, h("rect", { x: 0, y: y(0), width: wide, height: height - y(0) })),
      levels.map((value) => [
        h("line", { className: value ? "grid" : "zero", x1: left, x2: wide - right, y1: y(value), y2: y(value) }),
        h("text", { x: left - 8, y: y(value) + 4, "text-anchor": "end" }, value ? `${value > 0 ? "+" : "−"}${Math.abs(value) / 1000}k` : "0"),
      ]),
      minutes.map((at) => h("text", { x: x(at), y: height - 6, "text-anchor": at ? "middle" : "start" }, at ? `${at} min` : "0")),
      h("path", { className: "ahead", d: area, "clip-path": "url(#above)" }),
      h("path", { className: "behind", d: area, "clip-path": "url(#below)" }),
      h("path", { className: "curve", d: line }), cross,
      major.map((event) => h("circle", { className: `mark ${event.mine ? "ours" : "theirs"}`, r: 5, cx: x(event.at / 60), cy: event.mine ? top - 6 : bottom + 8 })),
      dot);
    box.replaceChildren(svg, tip);
  };
  paint(width);
  let before = width;
  new ResizeObserver(([entry]) => {
    const wide = Math.round(entry.contentRect.width);
    if (wide > 0 && wide !== before) paint(before = wide);
  }).observe(box);
  return box;
}

/* Another player */

/** Goes up with every page and player, so a late answer cannot replace a newer choice. */
let asked = 0;

async function openPlayer(puuid) {
  tell("Loading the player…", true);
  const mine = ++asked;
  const answer = await api(`profile/${encodeURIComponent(puuid)}`);
  if (mine !== asked) return tell("");
  if (!answer) return tell("League does not show this player");
  tell("");
  other = answer;
  clearView();
  say(`Profile of ${answer.name}`);
}

function goHome() {
  asked++;
  other = null;
  clearView();
}

function clearView() {
  selected = null;
  reading = false;
  filters = { queue: "", champion: "", custom: false };
  if (location.hash !== "#matches") location.hash = "#matches";
  draw();
  main.focus();
}

/* Champions */

const COLUMNS = [
  ["name", "Champion"], ["games", "Games"], ["rate", "Win rate"], ["kda", "KDA"], ["cs", "CS/min"], ["damage", "Damage/min"],
];

function championRows() {
  const groups = Map.groupBy(filtered().filter((game) => game.result !== "Remake"), (game) => game.champion);
  const rows = [...groups].map(([id, games]) => {
    const minutes = Math.max(1, sum(games, "length") / 60);
    const deaths = sum(games, "deaths");
    return {
      id, name: championName(id), games: games.length, won: wins(games), rate: wins(games) / games.length,
      kda: deaths ? (sum(games, "kills") + sum(games, "assists")) / deaths : Infinity, kdaShown: kda(games),
      average: ["kills", "deaths", "assists"].map((key) => (sum(games, key) / games.length).toFixed(1)).join(" / "),
      cs: sum(games, "cs") / minutes, damage: sum(games, "damage") / minutes,
    };
  });
  const way = order.down ? -1 : 1;
  return rows.sort((a, b) => order.by === "name" ? way * a.name.localeCompare(b.name)
    : way * (a[order.by] === b[order.by] ? 0 : a[order.by] - b[order.by]) || b.games - a.games);
}

function drawChampions() {
  if (!person()?.matches?.length) return void main.replaceChildren(nothingYet());
  filters.champion = "";
  const rows = championRows();
  const total = sum(rows, "games");
  main.replaceChildren(h("div", { className: "page" }, h("div", { className: "narrow" },
    h("div", { className: "toolbar" }, h("div", null, h("h1", null, "Champions"),
      h("p", { className: "quiet small" }, `From ${total} ${total === 1 ? "match" : "matches"}${other ? "" : " saved on this PC"}. Remakes do not count.`)), queueSelect()),
    h("table", { className: "champions" },
      h("thead", null, h("tr", null, COLUMNS.map(([key, text]) => h("th", {
        scope: "col", "aria-sort": order.by === key ? (order.down ? "descending" : "ascending") : null,
      }, h("button", {
        id: `sort-${key}`,
        onclick: () => { order = { by: key, down: order.by === key ? !order.down : key !== "name" }; draw(); },
      }, text, order.by === key && (order.down ? " ↓" : " ↑")))))),
      h("tbody", null, rows.map((row) => h("tr", null,
        h("td", null, h("div", { className: "player" }, picture("champion", row.id, "champion"),
          h("button", { className: "link strong", title: `Show matches with ${row.name}`, onclick: () => { filters.champion = String(row.id); location.hash = "#matches"; } }, row.name))),
        h("td", null, row.games),
        h("td", null, h("p", { className: "strong" }, percent(row.won, row.games)), h("p", { className: "quiet small" }, `${row.won}W ${row.games - row.won}L`)),
        h("td", null, h("p", { className: "strong" }, row.kdaShown), h("p", { className: "quiet small" }, row.average)),
        h("td", null, row.cs.toFixed(1)),
        h("td", null, thousands(Math.round(row.damage))))))))));
}

/* Live */

let liveBefore = "";

async function drawLive() {
  const live = await api("live");
  if (page() !== "live") return;
  const now = JSON.stringify([live, me?.state]);
  if (now === liveBefore) return;
  liveBefore = now;
  const kept = document.activeElement?.id;
  const lookup = live?.link && h("button", { className: "button", id: "lolalytics", onclick: () => api("lolalytics", {}) }, "Open matchup on Lolalytics");
  let content;
  if (live?.kind === "runes") {
    content = h("div", { className: "page" },
      h("div", { className: "toolbar" }, h("div", { className: "title" }, picture("champion", live.id, "champion"),
        h("div", null, h("h1", null, `Runes for ${live.champion}`), h("p", { className: "quiet" }, "Recommended by Riot for your role"))), lookup),
      h("p", { className: "note", role: "status" }, live.note || ""),
      h("div", { className: "pages" }, live.pages.map((rune, index) => h("article", { className: "card" }, h("h2", null, rune.title),
        runes(rune.primary, rune.secondary, rune.runes),
        h("button", {
          className: "button main", id: `use-${index}`, "aria-label": `Use ${rune.title}`,
          onclick: () => api("runes", { index, champion: live.id, title: rune.title }),
        }, "Use these runes")))));
  } else if (live?.kind === "game") {
    content = h("div", { className: "page" }, h("div", { className: "narrow" }, h("h1", null, "In game"),
      h("ul", { className: "lines" }, live.lines.map((text) => h("li", null, text))), lookup));
  } else if (me?.state === "off") {
    content = h("div", { className: "empty" }, h("h2", null, "The League companion is off"),
      h("p", null, "Turn it on to see runes in champion select and your numbers during a game."),
      h("button", { className: "button main", onclick: turnOn }, "Turn on League companion"));
  } else {
    content = h("div", { className: "empty" }, h("h2", null, live?.kind === "waiting" ? live.text : "No game right now"),
      h("p", null, "Runes show here in champion select, and your numbers during a game."));
  }
  main.replaceChildren(content);
  if (kept) document.getElementById(kept)?.focus();
}

/* Settings */

let settingsBefore = "";

async function drawSettings(known) {
  const settings = known || await api("settings");
  if (page() !== "settings") return;
  settingsBefore = JSON.stringify(settings);
  if (!settings) {
    return void main.replaceChildren(h("div", { className: "empty" }, h("h2", null, "The settings did not load"),
      h("button", { className: "button", onclick: () => drawSettings() }, "Try again")));
  }
  const kept = document.activeElement?.id;
  const change = async (what, value) => {
    const answer = await api("settings", { name: what, value });
    if (answer) say("Saved");
    else tell("This did not save. Try again");
    await drawSettings(answer);
    if (what === "companion") await refresh();
  };
  const toggle = (id, label, text) => h("label", { className: "setting" },
    h("span", null, h("span", { className: "strong" }, label), h("br"), h("span", { className: "quiet small" }, text)),
    h("input", { type: "checkbox", role: "switch", id, checked: settings[id], onchange: (event) => change(id, event.target.checked) }));
  const choice = (id, legend, all, swatch) => h("fieldset", null, h("legend", null, legend),
    h("div", { className: "choices" }, all.map((value) => h("label", { className: "choice" },
      h("input", { type: "radio", name: id, id: `${id}-${value}`, value, checked: settings[id] === value, onchange: () => change(id, value) }),
      swatch && h("span", { className: `swatch ${value.toLowerCase()}` }), value))));
  main.replaceChildren(h("div", { className: "page" }, h("div", { className: "settings" },
    h("h1", null, "Settings"),
    h("div", null,
      toggle("companion", "League companion", "Matches, runes and in-game numbers, read from League on this PC"),
      toggle("enabled", "Pinkpoint cursor", "Also with Ctrl+Alt+P"),
      toggle("autostart", "Start with Windows", "Pinkpoint waits in the tray")),
    choice("colour", "Cursor colour", settings.colours, true),
    choice("shape", "Cursor in games", settings.shapes, false),
    h("p", { className: "quiet small" }, `Pinkpoint ${settings.version}. Not made or endorsed by Riot Games.`))));
  if (kept) document.getElementById(kept)?.focus();
}

/* Everything together */

/** The tray menu and the hotkey change settings too. */
async function followSettings() {
  const settings = await api("settings");
  if (settings && JSON.stringify(settings) !== settingsBefore) drawSettings(settings);
}

function page() {
  const wanted = location.hash.slice(1);
  return ["matches", "champions", "live", "settings"].includes(wanted) ? wanted : "matches";
}

function draw() {
  const kept = document.activeElement?.id;
  const scroll = main.querySelector(".rows, .page")?.scrollTop;
  const same = shown === page();
  shown = page();
  drawHeader();
  for (const link of document.querySelectorAll("nav a")) {
    if (link.hash === `#${shown}`) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  liveBefore = "";
  ({ matches: drawMatches, champions: drawChampions, live: drawLive, settings: () => drawSettings() })[shown]();
  if (same) {
    const list = main.querySelector(".rows, .page");
    if (list && scroll) list.scrollTop = scroll;
    if (kept) document.getElementById(kept)?.focus({ preventScroll: true });
  }
}

let profileBefore = "";
let refreshed = 0;

async function refresh() {
  const mine = ++refreshed;
  const answer = await api("profile");
  if (!answer || mine !== refreshed) return;
  const now = JSON.stringify(answer);
  const nameless = !Object.keys(catalog).length;
  if (now === profileBefore && !nameless) return;
  const switched = me && me.state !== answer.state;
  profileBefore = now;
  me = answer;
  if (switched || nameless) {
    catalog = await api("catalog") || catalog;
    if (mine !== refreshed) return void (profileBefore = "");
  }
  if (page() === "matches" || page() === "champions") {
    if (!other) draw();
  } else {
    drawHeader();
  }
}

addEventListener("hashchange", () => { asked++; draw(); });
narrow.addEventListener("change", updateCover);
addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  if (reading && narrow.matches && page() === "matches") closeDetail();
  else if (other) goHome();
});

(async () => {
  main.replaceChildren(h("div", { className: "empty", "aria-busy": "true" }, h("p", null, "Loading your matches…")));
  await refresh();
  draw();
  setInterval(() => {
    if (document.hidden) return;
    if (page() === "live") drawLive();
    if (page() === "settings") followSettings();
  }, 1000);
  // Looks more often while there is no League, so opening it shows up quickly.
  let passed = 0;
  setInterval(() => {
    passed += 2;
    if (document.hidden || (me?.state === "on" && Object.keys(catalog).length && passed < 10)) return;
    passed = 0;
    refresh();
  }, 2000);
})();
