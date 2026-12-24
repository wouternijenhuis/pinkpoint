// Follows the user: home, lobby, champion select, the running game and the match that just ended.

import { app, main, h, api, once, known, picture, name, championName, championId, scene, ROLES, queueName, clock, usual, useSetup, tell, tone, signed, counted, wins, rate, runeList, percent, panel, empty, thousands, itemRow } from "./core.js";
import { homeView } from "./home.js";
import { load } from "./matches.js";
import { matchView } from "./match.js";
import { statistics, enough } from "./tiers.js";

const OVER = ["WaitingForStats", "PreEndOfGame", "EndOfGame"];
let before = "";
let update = null;
let chosen = 0;
let deadline = 0;
/** The newest match from before this game, so it is not taken for the one that just ended. */
let earlier = 0;
let opened = 0;

/** What is going on, for the rail. */
export function moment(live) {
  if (live?.kind === "draft") return "Champion select";
  if (live?.kind === "game") return "In game";
  if (live?.lobby?.ready?.open) return "Match found";
  return "";
}

/** The time that is left there. */
export const left = () => app.live?.kind === "draft" && deadline ? clock(Math.max(0, Math.ceil((deadline - Date.now()) / 1000))) : "";

/** Keeps the time that champion select has left, so it counts down between two answers. */
export function follow(live) {
  if (["draft", "game"].includes(live?.kind)) earlier = app.me?.matches?.[0]?.id || 0;
  const wait = live?.kind === "draft" ? live.board.left : -1;
  const end = wait > 0 ? Date.now() + wait : 0;
  if (!end || Math.abs(end - deadline) > 1500) deadline = end;
}

export const forget = () => { before = ""; update = null; };

export function draw(tools) {
  const live = app.live;
  if (update?.(live)) return;
  update = null;
  const now = JSON.stringify([live?.kind, live?.kind === "draft" ? { ...live, board: { ...live.board, left: 0 } } : kindOf(live) === "over" ? "over" : live, app.me?.state, app.me?.matches?.[0]?.id, app.me?.matches?.[0]?.lp, Object.keys(app.catalog).length]);
  if (now === before && main.querySelector("[data-now]")) return;
  const changed = main.dataset.moment !== kindOf(live);
  main.dataset.moment = kindOf(live);
  before = now;
  const kept = document.activeElement?.id;
  const scroll = main.scrollTop;
  const place = h("div", { "data-now": true, className: changed ? "arrive" : "" });
  place.append(...[view(live, tools)].flat().filter(Boolean));
  main.replaceChildren(place);
  if (!changed) main.scrollTop = scroll;
  if (kept && kept !== "main") document.getElementById(kept)?.focus({ preventScroll: true });
}

function kindOf(live) {
  if (live?.kind === "draft" || live?.kind === "game") return live.kind;
  return OVER.includes(live?.phase) ? "over" : "home";
}

function view(live, tools) {
  const kind = kindOf(live);
  if (kind === "draft") return draft(live);
  if (kind === "game") return game(live);
  if (kind === "over") return over(live, tools);
  return homeView(tools, lobby(live));
}

/* Lobby */

function lobby(live) {
  const group = live?.lobby;
  if (!group) return null;
  const roles = (all) => all.filter(Boolean).map((role) => ROLES[role] || { FILL: "Fill" }[role] || role).join(", ");
  const answer = async (what) => {
    if (!await api("ready", { answer: what })) tell("League did not take the answer");
  };
  const said = { Accepted: "You accepted. Waiting for the others.", Declined: "You declined." }[group.ready?.answer];
  return h("section", { className: "stack", "aria-label": "Lobby" },
    group.ready?.open && h("div", { className: "ready" }, h("div", null, h("h1", null, "Match found"), h("p", { className: "quiet", role: "status" }, said || "Accept in time to play.")),
      !said && h("div", { className: "row" }, h("button", { id: "decline", className: "button large", onclick: () => answer("decline") }, "Decline"),
        h("button", { id: "accept", className: "button main large", onclick: () => answer("accept") }, "Accept match"))),
    panel(`${queueName(group.queue)} lobby${live.phase === "Matchmaking" ? " · looking for a match" : ""}`, h("ul", { className: "members" }, group.members.map((member) => h("li", { className: `seat ${member.me ? "me" : ""}` }, picture("profile", member.icon, "face"),
      h("div", { className: "cut" }, h("p", { className: "strong cut" }, (member.me && app.me?.name) || member.name || (member.bot ? "Bot" : "Player")), h("p", { className: "quiet small cut" }, roles(member.roles) || `Level ${member.level}`)))))));
}

/* Champion select */

const PHASES = { PLANNING: "Show your pick", BAN_PICK: "Bans and picks", FINALIZATION: "Final preparations", GAME_STARTING: "Game starts" };

function draft(live) {
  const { board } = live;
  const own = board.mine.find((one) => one.me);
  const champion = live.id;
  const role = ROLES[own?.role] ? own.role : null;
  const setups = pagesFor(live, role);
  if (chosen >= setups.length) chosen = 0;
  const time = h("p", { className: "huge", role: "timer" });
  const tick = () => { time.textContent = deadline ? Math.max(0, Math.ceil((deadline - Date.now()) / 1000)) : "–"; };
  tick();
  const timer = setInterval(() => time.isConnected ? tick() : clearInterval(timer), 250);
  const bans = (all, look, label) => h("ul", { className: look, "aria-label": label }, all.length ? all.map((id) => h("li", null, picture("champion", id, "face middle", true))) : h("li", { className: "none quiet small" }, "No bans yet"));
  const ids = [...board.mine, ...board.theirs].map((one) => one.champion || one.planned).filter(Boolean);
  const missing = ids.filter((id) => !known(`champion/${id}`));
  if (missing.length) Promise.all(missing.map((id) => once(`champion/${id}`))).then((all) => { if (all.some(Boolean)) forget(); });
  const use = () => useSetup(champion, setups[chosen]);
  return h("div", { className: "board" },
    h("div", { className: "bans" }, bans(board.bans.mine, "mine", "Bans of your team"), h("div", { className: "row" }, time, h("p", null, h("b", null, PHASES[board.phase] || "Champion select"), h("br"), h("span", { className: "quiet small" }, queueName(board.queue)))), bans(board.bans.theirs, "theirs", "Bans of the enemy team")),
    h("div", { className: "draft" },
      h("div", { className: "stack" }, h("h2", null, "Your team"), h("ul", { className: "seats" }, board.mine.map((one) => seat(one, true))), damage(board.mine, "Your team's damage")),
      h("div", { className: "stack" }, board.has_bench && bench(board), champion ? [
        scene(champion, "low", h("div", { className: "row" }, picture("champion", champion, "face large"), h("div", null, h("h1", null, championName(champion)), h("p", { className: "quiet" }, history(champion, role))))),
        setups.length ? h("fieldset", { className: "stack" }, h("legend", { className: "hidden" }, "Rune page"), setups.map((page, index) => h("label", { className: "choice" },
          h("span", { className: "row apart" }, h("span", { className: "row tight" }, h("input", { type: "radio", name: "page", id: `page-${index}`, checked: index === chosen, onchange: () => { chosen = index; } }), h("b", null, page.title)),
            h("span", { className: "row tight" }, h("span", { className: "quiet small" }, page.from), page.spells.map((id) => picture("spell", id, "spell", true)))),
          h("div", { className: "items brief", "aria-hidden": "true" }, page.runes.map((rune, index) => picture("rune", rune, index ? "rune" : "rune key"))),
          runeList(page.primary, page.secondary, page.runes)))) : h("p", { className: "quiet" }, "Riot recommends no runes here. Make your own under Runes & items.")] : ideas(role)),
      h("div", { className: "stack" }, h("h2", null, "Enemy team"), h("ul", { className: "seats" }, board.theirs.map((one) => seat(one, false))), damage(board.theirs, "Their damage"), champion > 0 && matchups(board.theirs, champion, role))),
    h("div", { className: "act" }, h("p", { className: "grow quiet", role: "status" }, live.note || "Changes your League client only when you press the button."),
      live.link && h("button", { id: "lolalytics", className: "button large", onclick: () => api("lolalytics", {}) }, "Open Lolalytics"),
      h("button", { id: "use", className: "button main large", disabled: !setups.length, onclick: use }, setups[chosen]?.spells.length ? "Use runes and spells" : "Use runes")));
}

/** Riot's pages, and the most played one from the user's own statistics. */
function pagesFor(live, role) {
  const pages = live.pages.map((page) => ({ ...page, from: "Riot's advice" }));
  const mine = statistics()?.champions?.[live.id]?.[role];
  const best = mine?.runes?.[0];
  if (best && enough(best.games) && best.runes.length === 9) {
    pages.push({ title: `${name("rune", best.runes[0])}, most played`, keystone: name("rune", best.runes[0]), primary: best.primary, secondary: best.secondary, runes: best.runes,
      spells: mine.spells?.[0]?.ids || [], from: `${percent(best.wins, best.games)} wins in ${thousands(best.games)} games` });
  }
  return pages;
}

function seat(one, ours) {
  const id = one.champion || one.planned;
  const state = one.banning ? "Banning" : one.picking ? "Picking" : one.locked || (one.champion && !one.planned) ? "" : one.planned ? "Plans this pick" : "";
  return h("li", { className: `seat ${one.me ? "me" : ""}` }, picture("champion", id, `face ${one.champion ? "" : "planned"}`),
    h("div", { className: "cut" }, h("p", { className: "strong cut" }, id ? championName(id) : ours ? "No pick yet" : "Not picked"),
      h("p", { className: "quiet small cut" }, [one.me && "You", ROLES[one.role], state].filter(Boolean).join(" · "))), id > 0 && one.spells.some(Boolean) && h("div", { className: "items" }, one.spells.map((spell) => picture("spell", spell, "tiny", true))));
}

/** Goes by the main damage of each champion, so it is only an estimate. */
function damage(team, label) {
  const all = team.map((one) => known(`champion/${one.champion || one.planned}`)?.damage).filter(Boolean);
  if (all.length < 2) return null;
  const physical = all.reduce((total, kind) => total + ({ kPhysical: 1, kMixed: 0.5 }[kind] || 0), 0) / all.length;
  const parts = [["physical", physical], ["magic", 1 - physical]];
  return h("div", { className: "panel" }, h("p", { className: "small" }, h("b", null, label), h("span", { className: "quiet" }, " · Estimate")),
    h("div", { className: "split", "aria-hidden": "true" }, parts.map(([look, part]) => { const bar = h("i", { className: look }); bar.style.width = `${part * 100}%`; return bar; })),
    h("p", { className: "legend small" }, parts.map(([look, part]) => h("span", null, h("i", { className: look }), `${{ physical: "Physical", magic: "Magic" }[look]} ${Math.round(part * 100)}%`))));
}

const own = (test) => counted(app.me?.matches || []).filter(test);

function history(champion, role) {
  const games = own((game) => game.champion === champion);
  return [role && ROLES[role], games.length ? `You won ${rate(wins(games), games.length)} on this champion` : "Your first saved match on this champion"].filter(Boolean).join(" · ");
}

function matchups(theirs, champion, role) {
  const lines = theirs.filter((one) => one.champion > 0).map((one) => {
    const mine = own((game) => game.champion === champion && game.versus === one.champion);
    const all = statistics()?.champions?.[champion]?.[role]?.versus?.find((versus) => versus.id === one.champion);
    return { id: one.champion, mine, all: all && enough(all.games) ? all : null };
  }).filter((one) => one.mine.length || one.all);
  return lines.length > 0 && panel(`${championName(champion)} in lane against`, h("ul", { className: "lines small" }, lines.map((one) => h("li", null, picture("champion", one.id, "tiny"), h("span", { className: "grow" }, championName(one.id)),
    h("span", null, [one.mine.length && `You: ${wins(one.mine)} of ${one.mine.length}`, one.all && `All: ${percent(one.all.wins, one.all.games)}`].filter(Boolean).join(" · "))))));
}

function ideas(role) {
  const games = own((game) => !role || game.role === role);
  const groups = [...Map.groupBy(games, (game) => game.champion)].sort((a, b) => b[1].length - a[1].length).slice(0, 6);
  return [h("h1", null, "Your champion appears here"), h("p", { className: "quiet" }, "Pick or plan one in League to see its runes and spells."),
    groups.length > 0 && panel(role ? `What you play as ${ROLES[role]}` : "What you play most", h("ul", { className: "lines" }, groups.map(([id, list]) => h("li", null, picture("champion", id, "face middle"), h("span", { className: "grow" }, championName(id)), h("span", { className: "quiet" }, `${rate(wins(list), list.length)} won`)))))];
}

function bench(board) {
  const swap = async (champion) => { if (!await api("bench", { champion })) tell("League did not swap. Try again"); };
  return panel(`Bench${board.rerolls ? ` · ${board.rerolls} rerolls left` : ""}`, board.bench.length ? h("div", { className: "pick" }, board.bench.map((id) => h("button", { id: `bench-${id}`, "aria-label": `Swap to ${championName(id)}`, title: championName(id), onclick: () => swap(id) }, picture("champion", id, "face")))) : h("p", { className: "quiet" }, "Nobody is on the bench yet."));
}

/* The running game. Built once, and after that only texts change. */

function game(live) {
  const cells = [];
  const text = (tag, look, read) => { const place = h(tag, { className: look }); cells.push((now) => { const value = String(read(now)); if (place.textContent !== value) place.textContent = value; }); return place; };
  const team = (now, ours) => now.players.filter((one) => one.ours === ours).sort((a, b) => Object.keys(ROLES).indexOf(a.role) - Object.keys(ROLES).indexOf(b.role));
  const me = (now) => now.players.find((one) => one.me);
  const per = (now) => me(now).cs / Math.max(1, now.time / 60);
  const average = usual(championId(me(live.game).alias));
  const lane = ["CLASSIC", "PRACTICETOOL"].includes(live.game.mode);
  const kills = (now) => team(now, true).reduce((total, one) => total + one.kills, 0);
  const left = (now, index) => { const one = now.objectives[index]; if (!one) return ""; const wait = one.at - now.time; return wait > 0 ? clock(wait) : "Is up"; };
  const items = (find) => { const place = h("div", { className: "items" }); let was = ""; cells.push((now) => { const all = find(now)?.items || []; if (was !== String(all)) { was = String(all); place.replaceChildren(...itemRow(all).childNodes); } }); return place; };
  const board = (ours) => h("div", { className: "panel wide" }, h("table", null, h("caption", null, h("b", null, ours ? "Your team" : "Enemy team")),
    h("thead", null, h("tr", null, ["Champion", "Level", "K / D / A", "CS", "Items"].map((head) => h("th", { scope: "col" }, head)))),
    h("tbody", null, team(live.game, ours).map((one, index) => { const find = (now) => team(now, ours)[index]; return h("tr", { className: one.me ? "me" : "" },
      h("td", null, h("div", { className: "who" }, picture("champion", championId(one.alias), "face middle"), h("span", { className: "cut" }, one.champion), h("span", { className: "quiet small" }, ROLES[one.role]))),
      h("td", null, text("span", "", (now) => find(now)?.level ?? "")), h("td", null, text("span", "", (now) => { const who = find(now); return who ? `${who.kills} / ${who.deaths} / ${who.assists}` : ""; })),
      h("td", null, text("span", "", (now) => find(now)?.cs ?? "")), h("td", null, items(find))); }))));
  const big = (label, read, more) => h("div", { className: "fact" }, h("dt", null, label), text("dd", "", read), more);
  const page = h("div", { className: "page plain" },
    h("div", { className: "row apart" }, h("h1", null, `In game as ${me(live.game).champion}`), h("p", { className: "big" }, text("span", "", (now) => clock(now.time)))),
    h("div", { className: "columns" }, h("div", { className: "stack" }, h("section", { className: "panel" }, h("div", { className: "row apart" },
      h("div", null, h("p", { className: "quiet" }, "CS per minute"), h("p", { className: "huge" }, text("span", "", (now) => per(now).toFixed(1)))),
      average && lane && h("div", { className: "stack" }, h("p", null, "Your average ", h("b", null, average.cs.toFixed(1))), text("p", "quiet", (now) => {
        const gap = Math.round((per(now) - average.cs) * now.time / 60);
        return now.time < 180 ? "Compared after 3 minutes" : gap === 0 ? "Exactly on your average" : `${Math.abs(gap)} CS ${gap > 0 ? "ahead of" : "behind"} it`;
      }))),
    h("dl", { className: "facts" }, big("K / D / A", (now) => `${me(now).kills} / ${me(now).deaths} / ${me(now).assists}`), big("Kill participation", (now) => kills(now) ? percent(me(now).kills + me(now).assists, kills(now)) : "–"),
      big("Gold to spend", (now) => thousands(now.gold)), big("Vision score", (now) => Math.round(me(now).vision)), big("Total CS", (now) => me(now).cs))), board(true), board(false)),
    h("div", { className: "stack" }, live.game.objectives.length > 0 && panel("Next objectives", h("dl", { className: "facts" }, live.game.objectives.map((_, index) => h("div", { className: "fact" }, text("dt", "", (now) => now.objectives[index]?.name || ""), text("dd", "", (now) => left(now, index))))), h("p", { className: "quiet small" }, "Counted from the kills that the game announces to everyone.")),
      panel("Your skills", h("dl", { className: "facts" }, ["Q", "W", "E", "R"].map((key) => h("div", { className: "row tight" }, picture("ability", championId(me(live.game).alias) * 10 + "QWER".indexOf(key) + 1, "ability"), big(key, (now) => now.skills[key]))))),
      advice(championId(me(live.game).alias), me(live.game).role),
      live.link && h("button", { className: "button", onclick: () => api("lolalytics", {}) }, "Open matchup on Lolalytics"))));
  const shape = (now) => JSON.stringify([now.players.map((one) => [one.alias, one.ours, one.me]), now.objectives.length]);
  const built = shape(live.game);
  const fill = (now) => cells.forEach((cell) => cell(now));
  fill(live.game);
  update = (next) => {
    if (next?.kind !== "game" || shape(next.game) !== built || !page.isConnected) return false;
    fill(next.game);
    return true;
  };
  return page;
}

function advice(champion, role) {
  const all = statistics()?.champions?.[champion]?.[role];
  const skills = all?.skills?.[0];
  return skills && enough(skills.games) && panel("Most played skill order", h("p", null, h("b", null, `Start ${[...skills.start].join(", ")}. Then max ${[...skills.max].join(", ")}`)), h("p", { className: "quiet small" }, `${percent(skills.wins, skills.games)} wins in ${thousands(skills.games)} games`));
}

/* After the game */

function over(live, tools) {
  const line = app.me?.matches?.[0];
  const fresh = line && line.id !== earlier && Date.now() - (line.at + line.length * 1000) < 20 * 60000;
  if (!fresh) {
    return empty("Game over", "League is still counting. Your match opens here by itself.");
  }
  const start = opened === line.id ? undefined : "overview";
  opened = line.id;
  const place = h("div", { className: "stack" }, h("p", { className: "quiet" }, "Loading the match…"));
  load(line.id, app.me.puuid).then((match) => { place.replaceChildren(match ? matchView(match, line, tools, start) : h("a", { className: "link", href: "#matches" }, "Open it under Matches")); });
  return h("div", { className: "page" }, scene(line.champion, "", h("p", null, h("span", { className: `huge ${tone(line.result)}` }, line.result === "Win" ? "Win" : line.result)),
    h("p", { className: "big" }, `${championName(line.champion)} · ${line.kills} / ${line.deaths} / ${line.assists}`), Number.isInteger(line.lp) && h("p", { className: "big" }, `${signed(line.lp)} LP`)), place);
}
