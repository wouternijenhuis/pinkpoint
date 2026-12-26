// What every page uses: elements, requests, names, numbers and small building blocks.

export const main = document.getElementById("main");
export const small = matchMedia("(max-width: 1199px)");

/** Everything that is known right now. `me` is the own account that is shown, or all of them together.
 * `playing` is the one that League opened last. `other` is another player whose profile is open. */
export const app = { catalog: {}, me: null, playing: null, other: null, live: null };

const QUEUES = { 400: "Normal", 420: "Solo/Duo", 430: "Normal", 440: "Flex", 450: "ARAM", 480: "Swiftplay", 490: "Quickplay", 1700: "Arena" };
export const ROLES = { TOP: "Top", JUNGLE: "Jungle", MIDDLE: "Mid", BOTTOM: "Bot", UTILITY: "Support" };
const SVG = ["svg", "path", "line", "circle", "text", "g", "clipPath", "rect", "polyline"];

/** Builds an element. Text always goes in as text, never as HTML. */
export function h(tag, props, ...children) {
  const element = SVG.includes(tag) ? document.createElementNS("http://www.w3.org/2000/svg", tag) : document.createElement(tag);
  for (const [name, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (name === "checked" || name === "value" || name === "disabled") element[name] = value;
    else element.setAttribute(name === "className" ? "class" : name, value === true ? "" : value);
  }
  element.append(...children.flat(Infinity).filter((child) => child !== null && child !== undefined && child !== false && child !== ""));
  return element;
}

export async function api(path, body) {
  const options = body ? { method: "POST", body: JSON.stringify(body) } : {};
  try {
    const answer = await fetch(`/api/${path}`, options);
    return answer.ok ? await answer.json() : null;
  } catch {
    return null;
  }
}

const kept = new Map();

/** Like `api`, for answers that stay the same while the window is open. */
export async function once(path) {
  if (!kept.has(path)) {
    const answer = await api(path);
    if (!answer) return null;
    kept.set(path, answer);
  }
  return kept.get(path);
}

export const known = (path) => kept.get(path);

/** For screen readers only. */
export function say(text) {
  document.getElementById("status").textContent = text;
}

let hiding = 0;

/** Shows a short message at the bottom, for things that take a moment or fail. */
export function tell(text, stays) {
  const box = document.getElementById("message");
  box.textContent = text;
  box.hidden = !text;
  clearTimeout(hiding);
  if (!stays) hiding = setTimeout(() => { box.hidden = true; }, 5000);
}

/* Names and pictures */

export const name = (kind, id) => app.catalog[kind]?.[id]?.name || "";
export const championName = (id) => name("champion", id) || "Unknown champion";
export const queueName = (id) => QUEUES[id] || name("queue", id) || "Other";
export const person = () => app.other || app.me;
/** Whose match a line is, also when all accounts are shown together. */
export const ownerOf = (line) => line.owner || person().puuid;
/** The account that runes and item sets are for. */
export const target = () => app.me?.all ? app.playing : app.me;
export const sideName = (ours) => ours ? (app.other ? "Their team" : "Your team") : (app.other ? "Opponents" : "Enemy team");

/** The number of a champion, from the name that a running game uses. */
export function championId(alias) {
  const wanted = String(alias).toLowerCase();
  const found = Object.entries(app.catalog.champion || {}).find(([, one]) => one.alias?.toLowerCase() === wanted);
  return found ? Number(found[0]) : 0;
}

/** Champions that can be played, by name. The list also has copies for other modes. */
export const champions = () => Object.entries(app.catalog.champion || {})
  .map(([id, one]) => ({ id: Number(id), name: one.name }))
  .filter((one) => one.id > 0 && one.id < 3000)
  .sort((a, b) => a.name.localeCompare(b.name));

/** A picture with its name as tooltip. `spoken` is for pictures without text beside them. */
export function picture(kind, id, look, spoken) {
  const label = kind === "splash" || kind === "ability" ? "" : name(kind, id);
  const blank = () => h("span", { className: `blank ${look}` });
  if (!id || id < 0) return blank();
  return h("img", {
    className: look, src: `/img/${kind}/${id}`, alt: spoken ? label : "", title: label || null, loading: "lazy", decoding: "async",
    onerror: (event) => event.target.replaceWith(blank()),
  });
}

const light = new Map();

/** Splash art is anything from nearly black to nearly white. This evens it out, so text over it stays readable. */
function evenLight(image, champion) {
  if (!light.has(champion)) {
    const canvas = h("canvas", { width: 48, height: 27 });
    const brush = canvas.getContext("2d", { willReadFrequently: true });
    brush.drawImage(image, 0, 0, 48, 27);
    const { data } = brush.getImageData(0, 0, 48, 27);
    let total = 0;
    for (let at = 0; at < data.length; at += 4) total += 0.2126 * data[at] + 0.7152 * data[at + 1] + 0.0722 * data[at + 2];
    const mean = total / (48 * 27 * 255);
    light.set(champion, Math.max(0.6, Math.min(1.7, 0.21 / Math.max(0.01, mean))).toFixed(2));
  }
  image.style.filter = `brightness(${light.get(champion)})`;
}

/** Splash art of a champion. It fades in the first time only, because champion select is drawn again at every pick. */
export function art(champion) {
  if (!(champion > 0)) return null;
  const image = h("img", { className: "art", src: `/img/splash/${champion}`, alt: "", decoding: "async", onerror: (event) => event.target.remove() });
  const show = () => { evenLight(image, champion); image.classList.add("loaded"); };
  if (light.has(champion)) show();
  else image.addEventListener("load", show);
  return image;
}

/** A strip of art that dissolves to the left, where the text stands. */
export const still = (champion) => h("div", { className: "still", "aria-hidden": "true" }, art(champion));

/** Champion art behind the top of a page. */
export function scene(champion, look, ...children) {
  return h("header", { className: `scene ${look || ""}` }, art(champion), h("div", { className: "front" }, h("div", { className: "shade" }, children)));
}

/* Numbers */

export const count = (number, thing) => `${number} ${thing}${number === 1 ? "" : thing.endsWith("ch") ? "es" : "s"}`;
export const thousands = (number) => Math.round(number).toLocaleString("en-GB");
export const short = (number) => Math.abs(number) >= 1000 ? `${(number / 1000).toFixed(1)}k` : `${number}`;
export const clock = (seconds) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;
export const time = (at) => new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
export const perMinute = (game) => (game.cs / Math.max(1, game.length / 60)).toFixed(1);
export const percent = (part, whole) => `${Math.round(100 * part / Math.max(1, whole))}%`;
export const sum = (list, key) => list.reduce((total, one) => total + (one[key] || 0), 0);
export const ratio = (kills, deaths, assists) => deaths ? ((kills + assists) / deaths).toFixed(1) : kills + assists ? "Perfect" : "0.0";
export const kda = (list) => ratio(sum(list, "kills"), sum(list, "deaths"), sum(list, "assists"));
export const kdaText = (value) => value === "Perfect" ? "Perfect KDA" : `${value} KDA`;
export const wins = (list) => list.filter((game) => game.result === "Win").length;
export const losses = (list) => list.filter((game) => game.result === "Loss").length;
export const tone = (result) => ({ Win: "win", Loss: "loss" })[result] || "quiet";
/** The difference between two shares in percentage points. */
export const points = (share) => `${share < 0 ? "−" : "+"}${Math.abs(share * 100).toFixed(1)}`;
export const signed = (number) => `${number < 0 ? "−" : "+"}${Math.abs(number)}`;

/** Riot counts versions from 2010 and calls patches after the year, so 16.24 is patch 26.24. */
export const patchName = (version) => {
  const [year, number] = String(version).split(".");
  return year >= 15 ? `${Number(year) + 10}.${number}` : `${year}.${number}`;
};

/** A moment inside a sentence, such as "yesterday 21:40". */
export const seenText = (at) => `${day(at).replace(/^(Today|Yesterday)$/, (word) => word.toLowerCase())} ${time(at)}`;

/** Under something that League told earlier. */
export const savedLine = (at) => at ? h("p", { className: "quiet small" }, `Saved ${seenText(at)}. Updates when League is open.`) : null;

/** Matches that say something about how well somebody plays. */
export const counted = (games) => games.filter((game) => !game.custom && (game.result === "Win" || game.result === "Loss"));

/** A percentage hides how little it rests on, so a few games are shown as they are. */
export const rate = (won, games, enough = 10) => games >= enough ? percent(won, games) : `${won} of ${games}`;

export function day(at) {
  const date = new Date(at);
  const midnight = new Date();
  midnight.setHours(0, 0, 0, 0);
  const ago = Math.ceil((midnight - date) / 86400000);
  if (ago <= 0) return "Today";
  if (ago === 1) return "Yesterday";
  const year = date.getFullYear() === midnight.getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short", year });
}

export function rankText(rank) {
  if (!rank?.tier) return "Unranked";
  const tier = rank.tier[0] + rank.tier.slice(1).toLowerCase();
  const top = ["MASTER", "GRANDMASTER", "CHALLENGER"].includes(rank.tier);
  return top ? tier : `${tier} ${{ I: 1, II: 2, III: 3, IV: 4 }[rank.division] || ""}`.trim();
}

/** League does not tell the losses of other players, and sends 0 instead. */
export function record({ wins, losses }) {
  if (app.other && !losses) return wins ? count(wins, "win") : "";
  return wins + losses ? `${wins}W ${losses}L · ${percent(wins, wins + losses)} wins` : "No ranked games";
}

/** What somebody usually does: on this champion if there are enough games, else in all of them. With a role, only in that role. */
export function usual(champion, without, role = null, whose = app.me) {
  const lanes = counted(whose?.matches || []).filter((game) => game.id !== without && [400, 420, 430, 440, 480, 490].includes(game.queue) && (role === null || (role && game.role === role)));
  const same = lanes.filter((game) => game.champion === champion);
  const games = (same.length >= 5 ? same : lanes).slice(0, 30);
  if (games.length < 3) return null;
  const minutes = sum(games, "length") / 60;
  const shared = games.filter((game) => game.team_kills > 0);
  const deaths = Math.max(1, sum(games, "deaths"));
  return {
    games: games.length, role, own: same.length >= 5, deaths: sum(games, "deaths") / games.length,
    cs: sum(games, "cs") / minutes, gold: sum(games, "gold") / minutes, damage: sum(games, "damage") / minutes,
    vision: sum(games, "vision") / minutes, kda: (sum(games, "kills") + sum(games, "assists")) / deaths,
    kills: shared.length >= 3 ? (sum(shared, "kills") + sum(shared, "assists")) / sum(shared, "team_kills") : null,
  };
}

/* Building blocks */

export const itemRow = (items) => h("div", { className: "items" }, items.map((id) => picture("item", id, "item", true)));
export const fact = (label, value, more) => h("div", { className: "fact" }, h("dt", null, label), h("dd", null, value), more && h("dd", { className: "quiet small" }, more));

export function meter(part, look) {
  const fill = h("i");
  fill.style.width = `${Math.round(Math.max(0, Math.min(1, part)) * 100)}%`;
  return h("div", { className: `bar ${look || ""}`, "aria-hidden": "true" }, fill);
}

export const panel = (title, ...children) => h("section", { className: "panel" }, title && h("h2", null, title), children);

export function empty(title, text, ...more) {
  return h("div", { className: "empty" }, h("h1", null, title), text && h("p", null, text), more);
}

/** Tabs that also work with the arrow keys. `all` is a list of [value, text]. */
export function tabs(label, all, current, change) {
  // The page is often drawn again, so the focus goes to the new tab.
  const go = (value) => {
    change(value);
    document.getElementById(`tab-${label}-${value}`)?.focus();
  };
  const move = (event) => {
    const at = all.findIndex(([value]) => value === current);
    const to = { ArrowRight: at + 1, ArrowLeft: at - 1, Home: 0, End: all.length - 1 }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    go(all[(to + all.length) % all.length][0]);
  };
  return h("div", { className: "tabs", role: "tablist", "aria-label": label, onkeydown: move }, all.map(([value, text]) => h("button", {
    id: `tab-${label}-${value}`, role: "tab", "aria-selected": String(value === current), tabindex: value === current ? "0" : "-1",
    onclick: () => go(value),
  }, text)));
}

/** What belongs to a tab. */
export const tabPanel = (label, value, ...children) => h("div", { className: "part", role: "tabpanel", "aria-labelledby": `tab-${label}-${value}` }, children);

export function select(id, label, all, current, change) {
  return h("select", { id, "aria-label": label, onchange: (event) => change(event.target.value) },
    all.map(([value, text]) => h("option", { value, selected: String(value) === String(current) }, text)));
}

/** A column of runes, as League shows a rune page. */
export function runeList(primary, secondary, ids) {
  const column = (style, list, first) => h("div", null, h("h3", null, picture("style", style, "tiny"), name("style", style) || "Runes"),
    h("ul", null, list.map((id, index) => h("li", { title: app.catalog.rune?.[id]?.text || null }, picture("rune", id, first && index === 0 ? "rune key" : "rune"),
      h("span", { className: first && index === 0 ? "strong" : "" }, name("rune", id) || "Unknown rune")))));
  const shards = ids.slice(6);
  return h("div", { className: "runes" }, column(primary, ids.slice(0, 4), true), column(secondary, ids.slice(4, 6), false),
    shards.length > 0 && h("div", null, h("h3", null, "Shards"), h("ul", null, shards.map((id) =>
      h("li", null, picture("rune", id, "rune"), h("span", null, name("rune", id) || "Unknown shard"))))));
}

/** Saves runes, and spells if champion select is open. Only after a click. Without League the page waits. */
export async function useSetup(champion, page, account = target()) {
  tell("Saving in League…", true);
  const answer = await api("setup", { account: account?.puuid, champion, page });
  tell(answer?.waiting ? waitsFor(account) : answer?.note || "This was not saved. Open League once and try again");
}

export const waitsFor = (account) => `Saved. It goes into League when ${account.name} opens`;

/** Shown instead of a page that has no matches to work with. */
export function nothingYet(turnOn) {
  const state = app.me?.state;
  if (state === "off") {
    return empty("Your League evenings, in one place",
      "Turn on the companion to see your matches, champions and runes. It reads them from the League client on this PC, without a login.",
      h("button", { className: "button main", onclick: turnOn }, "Turn on League companion"));
  }
  if (app.other) return empty("No matches to show", "League shows no recent matches of this player.");
  if (state === "on" || app.me?.name) return empty("No matches yet", "Play a game and it appears here.");
  return empty("Open League of Legends", "Your matches appear here as soon as the client is open.");
}
