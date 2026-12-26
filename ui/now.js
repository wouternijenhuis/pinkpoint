// Follows the user: home, lobby, champion select, the running game and the match that just ended.

import { app, main, h, api, once, known, picture, name, championName, championId, scene, art, still, ROLES, queueName, clock, usual, useSetup, tell, tone, signed, counted, wins, rate, runeList, percent, panel, empty, thousands, itemRow, select } from "./core.js";
import { homeView } from "./home.js";
import { load } from "./matches.js";
import { matchView } from "./match.js";
import { statistics, enough, bestAgainst } from "./tiers.js";
import { planFor, leavePlan, swap, choosing } from "./plan.js";
import { likelyRoles, pickIdeas, banIdeas, matchup } from "./scout.js";

const OVER = ["WaitingForStats", "PreEndOfGame", "EndOfGame"];
let before = "";
let update = null;
/** Draws the page once more, after a choice on it. */
let again = () => {};
let chosen = 0;
/** The lane opponent, if the user corrected the guess. */
let corrected = 0;
/** The champion select that it belongs to. */
let began = 0;
let deadline = 0;
/** The newest match from before this game, so it is not taken for the one that just ended. */
let earlier = 0;
let opened = 0;

/** What is going on, for the rail. */
export function moment(live) {
  if (live?.kind === "draft") return "Champion select";
  if (live?.kind === "loading") return "Game is loading";
  if (live?.kind === "game") return "In game";
  if (live?.lobby?.ready?.open) return "Match found";
  return "";
}

/** The time that is left there. */
export const left = () => app.live?.kind === "draft" && deadline ? clock(Math.max(0, Math.ceil((deadline - Date.now()) / 1000))) : "";

/** Keeps the time that champion select has left, so it counts down between two answers. */
export function follow(live) {
  if (live?.board && live.board.began !== began) {
    began = live.board.began;
    corrected = 0;
  }
  if (["draft", "loading", "game"].includes(live?.kind)) earlier = app.playing?.matches?.[0]?.id || 0;
  const wait = live?.kind === "draft" ? live.board.left : -1;
  const end = wait > 0 ? Date.now() + wait : 0;
  if (!end || Math.abs(end - deadline) > 1500) deadline = end;
}

export const forget = () => { before = ""; update = null; };

export function draw(tools) {
  again = () => draw(tools);
  const live = app.live;
  if (update?.(live)) return;
  update = null;
  const now = JSON.stringify([live?.kind, live?.kind === "draft" ? { ...live, board: { ...live.board, left: 0 } } : kindOf(live) === "over" ? "over" : live, app.playing?.state, app.me?.puuid, app.me?.matches?.length, app.playing?.matches?.[0]?.id, app.playing?.matches?.[0]?.lp, Boolean(app.playing?.matches?.[0]?.moments), Object.keys(app.catalog).length]);
  if (now === before && main.querySelector("[data-now]")) return;
  const changed = main.dataset.moment !== kindOf(live);
  if (changed) leavePlan();
  else if (choosing()) return;
  main.dataset.moment = kindOf(live);
  before = now;
  const kept = document.activeElement?.id;
  const scroll = main.scrollTop;
  const place = h("div", { "data-now": true, className: changed ? "arrive" : "" });
  place.append(...[view(live, tools)].flat().filter(Boolean));
  swap(main, place);
  if (!changed) main.scrollTop = scroll;
  if (kept && kept !== "main" && document.activeElement?.id !== kept) document.getElementById(kept)?.focus({ preventScroll: true });
}

function kindOf(live) {
  if (["draft", "loading", "game"].includes(live?.kind)) return live.kind;
  return OVER.includes(live?.phase) ? "over" : "home";
}

function view(live, tools) {
  const kind = kindOf(live);
  if (kind === "draft") return draft(live);
  if (kind === "loading") return loading(live);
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
      h("div", { className: "cut" }, h("p", { className: "strong cut" }, (member.me && app.playing?.name) || member.name || (member.bot ? "Bot" : "Player")), h("p", { className: "quiet small cut" }, roles(member.roles) || `Level ${member.level}`)))))));
}

/* Champion select */

const PHASES = { PLANNING: "Show your pick", BAN_PICK: "Bans and picks", FINALIZATION: "Final preparations", GAME_STARTING: "Game starts" };

function draft(live) {
  const { board } = live;
  const own = board.mine.find((one) => one.me);
  const champion = live.id;
  const role = ROLES[own?.role] ? own.role : null;
  // A bench means ARAM, where nobody has a role.
  const place = role || (board.has_bench ? "ARAM" : null);
  const { roles, rival } = lane(board, role);
  const setups = pagesFor(live, place, rival);
  if (chosen >= setups.length) chosen = 0;
  const time = h("p", { className: "huge", role: "timer" });
  const tick = () => { time.textContent = deadline ? Math.max(0, Math.ceil((deadline - Date.now()) / 1000)) : "–"; };
  tick();
  const timer = setInterval(() => time.isConnected ? tick() : clearInterval(timer), 250);
  const bans = (all, look, label) => h("ul", { className: look, "aria-label": label }, all.length ? all.map((id) => h("li", null, picture("champion", id, "face middle", true))) : h("li", { className: "none quiet small" }, "No bans yet"));
  const picks = role && !own.locked ? pickIdeas(role, rival, free(board, true), allies(board), Boolean(board.pickable)) : [];
  const banning = role && own.can_ban ? banIdeas(role, champion, free(board, false)) : [];
  learn([...board.mine, ...board.theirs].map((one) => one.champion || one.planned).concat(picks.map((one) => one.id)));
  const use = () => useSetup(champion, setups[chosen], app.playing);
  return h("div", { className: "board" },
    h("div", { className: "bans" }, bans(board.bans.mine, "mine", "Bans of your team"), h("div", { className: "row" }, time, h("p", null, h("b", null, PHASES[board.phase] || "Champion select"), h("br"), h("span", { className: "quiet small" }, queueName(board.queue)))), bans(board.bans.theirs, "theirs", "Bans of the enemy team")),
    h("div", { className: "draft" },
      h("div", { className: "stack" }, h("h2", null, "Your team"), h("ul", { className: "seats" }, board.mine.map((one) => seat(one, true))), damage(board.mine, "Your team's damage")),
      h("div", { className: "stack" }, board.has_bench && bench(board), champion ? [
        scene(champion, "low", h("div", null, h("div", null, h("h1", null, championName(champion)), h("p", { className: "quiet" }, history(champion, role))))),
        suggestions(picks, banning, role),
        setups.length ? h("fieldset", { className: "stack" }, h("legend", { className: "hidden" }, "Rune page"), setups.map((page, index) => h("label", { className: "choice" },
          h("span", { className: "row apart" }, h("span", { className: "row tight" }, h("input", { type: "radio", name: "page", id: `page-${index}`, checked: index === chosen, onchange: () => { chosen = index; } }), h("b", null, page.title)),
            h("span", { className: "row tight" }, h("span", { className: "quiet small" }, page.from), page.spells.map((id) => picture("spell", id, "spell", true)))),
          h("div", { className: "items brief", "aria-hidden": "true" }, page.runes.map((rune, index) => picture("rune", rune, index ? "rune" : "rune key"))),
          runeList(page.primary, page.secondary, page.runes)))) : h("p", { className: "quiet" }, "Riot recommends no runes here. Make your own under Runes & items."),
        planFor(champion, opponents(board, rival), place, rival)] : ideas(role, suggestions(picks, banning, role), picks.length > 0)),
      h("div", { className: "stack" }, h("h2", null, "Enemy team"), h("ul", { className: "seats" }, board.theirs.map((one) => seat(one, false, roles.get(one.champion)))), opponent(board, champion, role, roles, rival), damage(board.theirs, "Their damage"))),
    h("div", { className: "act" }, h("p", { className: "grow quiet", role: "status" }, live.note || "Changes your League client only when you press the button."),
      live.link && h("button", { id: "lolalytics", className: "button large", onclick: () => api("lolalytics", rival ? { champion, enemy: rival } : {}) }, "Open Lolalytics"),
      h("button", { id: "use", className: "button main large", disabled: !setups.length, onclick: use }, setups[chosen]?.spells.length ? "Use runes and spells" : "Use runes")));
}

/** Riot's pages, and the most played one from the user's own statistics. */
function pagesFor(live, role, rival) {
  const pages = live.pages.map((page) => ({ ...page, from: "Riot's advice" }));
  const mine = statistics()?.champions?.[live.id]?.[role];
  const best = mine?.runes?.[0];
  if (best && enough(best.games) && best.runes.length === 9) {
    pages.push({ title: `${name("rune", best.runes[0])}, most played`, keystone: name("rune", best.runes[0]), primary: best.primary, secondary: best.secondary, runes: best.runes,
      spells: mine.spells?.[0]?.ids || [], from: `${percent(best.wins, best.games)} wins in ${thousands(best.games)} games` });
  }
  const special = bestAgainst(live.id, role, rival);
  const winning = special?.runes[0];
  if (winning?.runes.length === 9 && !winning.everybody) {
    pages.push({ title: `${name("rune", winning.runes[0])}, best against ${championName(rival)}`, keystone: name("rune", winning.runes[0]), primary: winning.primary, secondary: winning.secondary, runes: winning.runes,
      spells: special.spells[0]?.ids || [], from: `${rate(winning.wins, winning.games)} won in this matchup` });
  }
  return pages;
}

function seat(one, ours, likely) {
  const id = one.champion || one.planned;
  const state = one.banning ? "Banning" : one.picking ? "Picking" : one.locked || (one.champion && !one.planned) ? "" : one.planned ? "Plans this pick" : "";
  return h("li", { className: `seat ${one.me ? "me" : ""} ${one.champion ? "" : "planned"}` }, id > 0 && still(id),
    h("div", { className: "cut" }, h("p", { className: "strong cut" }, id ? championName(id) : ours ? "No pick yet" : "Not picked"),
      h("p", { className: "quiet small cut" }, [one.me && "You", !(corrected && likely) && ROLES[one.role] || (likely && (one.champion === corrected ? ROLES[likely] : `Probably ${ROLES[likely]}`)), state].filter(Boolean).join(" · "))), id > 0 && one.spells.some(Boolean) && h("div", { className: "items" }, one.spells.map((spell) => picture("spell", spell, "tiny", true))));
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

const own = (test) => counted(app.playing?.matches || []).filter(test);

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

/** The likely role of each enemy, and who the user meets in lane. */
function lane(board, role) {
  const theirs = board.theirs.filter((one) => one.champion > 0);
  if (!theirs.some((one) => one.champion === corrected)) corrected = 0;
  const roles = role ? likelyRoles(theirs, role, corrected) : new Map();
  return { roles, rival: theirs.find((one) => roles.get(one.champion) === role)?.champion || 0 };
}

const opponents = (board, rival) => board.theirs.map((one) => one.champion).filter((id) => id > 0).sort((a, b) => (b === rival) - (a === rival));
const allies = (board) => board.mine.filter((one) => !one.me).map((one) => one.champion || one.planned).filter((id) => id > 0);

/** Whether a champion can still be picked or banned. What a teammate plans is left alone. */
function free(board, pick) {
  const gone = new Set([...board.bans.mine, ...board.bans.theirs, ...board.theirs.map((one) => one.champion), ...allies(board)]);
  const can = pick && board.pickable ? new Set(board.pickable) : null;
  return (id) => !gone.has(id) && (!can || can.has(id));
}

/** Loads classes and damage of champions, and draws again once they are there. */
function learn(ids) {
  const missing = [...new Set(ids)].filter((id) => id > 0 && !known(`champion/${id}`));
  if (missing.length) Promise.all(missing.map((id) => once(`champion/${id}`))).then((all) => { if (all.some(Boolean)) forget(); });
}

function suggestions(picks, bans, role) {
  const list = (title, all) => all.length > 0 && panel(title, h("ul", { className: "lines ideas" }, all.map((one) => h("li", null, picture("champion", one.id, "face middle"),
    h("div", { className: "grow" }, h("p", { className: "strong" }, championName(one.id)), one.reasons.map((reason) => h("p", { className: "quiet small" }, reason)))))));
  const parts = [list(`Ban ideas for ${ROLES[role]}`, bans), list(`Pick ideas for ${ROLES[role]}`, picks)].filter(Boolean);
  return parts.length > 0 && h("div", { className: parts.length > 1 ? "halves" : "stack" }, parts);
}

/** Who the user meets in lane, with a way to correct the guess, and how that went before. */
function opponent(board, champion, role, roles, rival) {
  const theirs = board.theirs.filter((one) => one.champion > 0);
  if (!role || !theirs.length) return champion > 0 && matchups(board.theirs, champion, role);
  const sure = corrected || theirs.some((one) => one.role);
  const none = corrected ? "Guess it again" : rival ? null : "Not clear yet";
  const choose = select("rival", "Your lane opponent", [...(none ? [["0", none]] : []), ...theirs.map((one) => [one.champion, championName(one.champion)])], rival, (value) => { corrected = Number(value); forget(); again(); });
  return panel("Your lane opponent", choose, rival > 0 && !sure && h("p", { className: "quiet small" }, "A guess from where these champions are usually played. Change it if it is wrong."), rival > 0 && champion > 0 && record(champion, rival, role));
}

function record(champion, rival, role) {
  const { games, same, all } = matchup(champion, rival, role);
  const line = (label, value) => h("div", { className: "row apart" }, h("dt", { className: "quiet" }, label), h("dd", { className: "strong" }, value));
  if (!games.length && !all) return h("p", { className: "quiet small" }, `You have no saved matches against ${championName(rival)} as ${ROLES[role]}.`);
  return h("dl", { className: "stack small" }, same.length > 0 && line(`You on ${championName(champion)}`, `${rate(wins(same), same.length)} won`), games.length > same.length && line(`You as ${ROLES[role]}`, `${rate(wins(games), games.length)} won`),
    all && line(`Everybody on ${championName(champion)}`, `${percent(all.wins, all.games)} of ${thousands(all.games)}`));
}

/* Between champion select and the game */

function loading(live) {
  const { board, id: champion } = live;
  const role = ROLES[board.mine.find((one) => one.me)?.role] ? board.mine.find((one) => one.me).role : null;
  const { roles, rival } = lane(board, role);
  const place = role || (board.has_bench ? "ARAM" : null);
  learn([...board.mine, ...board.theirs].map((one) => one.champion));
  const theirs = [...board.theirs].filter((one) => one.champion > 0);
  return h("div", { className: "page" }, scene(champion, "part-of", h("div", null, h("p", { className: "quiet" }, "The game is loading"), h("h1", null, rival ? `${championName(champion)} against ${championName(rival)}` : championName(champion))), h("p", null, history(champion, role))),
    h("div", { className: "columns" }, h("div", { className: "stack" }, planFor(champion, opponents(board, rival), place, rival)),
      h("div", { className: "stack" }, opponent(board, champion, role, roles, rival), advice(champion, place), live.link && h("button", { id: "lolalytics", className: "button", onclick: () => api("lolalytics", rival ? { champion, enemy: rival } : {}) }, "Open Lolalytics"), theirs.length > 0 && panel("Enemy team", h("ul", { className: "seats" }, theirs.map((one) => seat(one, false, roles.get(one.champion)))), damage(board.theirs, "Their damage")))));
}

function ideas(role, advised, hasPicks) {
  const games = own((game) => !role || game.role === role);
  const groups = [...Map.groupBy(games, (game) => game.champion)].sort((a, b) => b[1].length - a[1].length).slice(0, 6);
  return [h("h1", null, "Your champion appears here"), h("p", { className: "quiet" }, "Pick or plan one in League to see its runes and spells."),
    advised,
    !hasPicks && groups.length > 0 && panel(role ? `What you play as ${ROLES[role]}` : "What you play most", h("ul", { className: "lines" }, groups.map(([id, list]) => h("li", null, picture("champion", id, "face middle"), h("span", { className: "grow" }, championName(id)), h("span", { className: "quiet" }, `${rate(wins(list), list.length)} won`)))))];
}

function bench(board) {
  const swap = async (champion) => { if (!await api("bench", { champion })) tell("League did not swap. Try again"); };
  // Win rates only for the usual ARAM. Other modes on this map are not counted.
  const told = (id) => {
    const one = board.queue === 450 && statistics()?.champions?.[id]?.ARAM;
    return one && enough(one.games) ? `${percent(one.wins, one.games)}` : null;
  };
  const some = board.bench.some(told);
  return panel(`Bench${board.rerolls ? ` · ${board.rerolls} rerolls left` : ""}`, board.bench.length ? [h("div", { className: "pick" }, board.bench.map((id) => h("button", { id: `bench-${id}`, "aria-label": `Swap to ${championName(id)}${told(id) ? `, wins ${told(id)}` : ""}`, title: championName(id), onclick: () => swap(id) }, picture("champion", id, "face"), some && h("span", { className: "small" }, told(id) || "–")))), some && h("p", { className: "quiet small" }, `How often each champion wins in ARAM, ${statistics().shared ? "from the file you opened" : "from your count"}.`)] : h("p", { className: "quiet" }, "Nobody is on the bench yet."));
}

/* The running game. Built once, and after that only texts change. */

const ARROWS = { ahead: "▲", behind: "▼", even: "" };

function game(live) {
  const cells = [];
  /** An element that is filled again only when its value changes. `show` makes the content of it. */
  const text = (tag, look, read, show = (value) => [String(value)]) => {
    const place = h(tag, { className: look });
    let was = null;
    cells.push((now) => { const value = read(now); const key = String(value); if (key !== was) { was = key; place.replaceChildren(...show(value)); } });
    return place;
  };
  const order = Object.keys(ROLES);
  const team = (now, ours) => now.players.filter((one) => one.ours === ours).sort((a, b) => order.indexOf(a.role) - order.indexOf(b.role));
  const me = (now) => now.players.find((one) => one.me);
  const per = (now) => me(now).cs / Math.max(1, now.time / 60);
  const kills = (now, ours) => team(now, ours).reduce((total, one) => total + one.kills, 0);
  const slashed = (parts) => parts.flatMap((part, index) => index ? [h("i", null, "/"), String(part)] : [String(part)]);
  const score = (one) => one ? [one.kills, one.deaths, one.assists] : [];
  const champion = championId(me(live.game).alias);
  const standard = ["CLASSIC", "PRACTICETOOL", "SWIFTPLAY"].includes(live.game.mode);
  const lanes = [true, false].every((ours) => { const all = team(live.game, ours); return all.length === 5 && all.every((one, index) => one.role === order[index]); });

  const player = (ours, first) => (one, index) => {
    const find = (now) => team(now, ours)[index];
    return h("li", { className: `player ${one.me ? "you" : ""}` }, still(championId(one.alias)), h("div", { className: "who-plays" },
      h("h3", { className: "cut" }, one.champion, one.me && h("span", { className: "mine" }, " You"), h("span", { className: "hidden" }, `${ROLES[one.role] ? `, ${ROLES[one.role]}` : ""}, ${first}`)),
      h("p", { className: "score" }, h("span", { className: "hidden" }, "K / D / A "), text("span", "", (now) => score(find(now)), slashed)),
      h("p", { className: "more" }, text("span", "count", (now) => `${find(now)?.cs ?? 0} CS`), text("span", "", (now) => `Level ${find(now)?.level ?? 1}`)),
      text("div", "items", (now) => find(now)?.items || [], (ids) => [...itemRow(ids).childNodes])));
  };
  const strip = (ours, label) => {
    const all = team(live.game, ours);
    return all.length > 0 && [h("div", { className: "team" }, h("h2", null, label), h("p", null, text("b", "", (now) => kills(now, ours)), " kills")), h("ol", { className: "strip" }, all.map(player(ours, label.toLowerCase())))];
  };
  const own = (label, look, read, show) => h("div", null, h("dt", null, label), text("dd", look, read, show));
  const wait = (now, index) => Math.ceil((now.objectives[index]?.at ?? 0) - now.time);
  const skills = h("section", { className: "shade stack" }, h("h2", null, "Your skills"), h("ul", { className: "levels" }, ["Q", "W", "E", "R"].map((key, index) => h("li", null, picture("ability", champion * 10 + index + 1, ""), h("span", null, key), text("b", "", (now) => now.skills[key])))),
    advice(champion, live.game.mode === "ARAM" ? "ARAM" : me(live.game).role), live.link && h("button", { id: "lolalytics", className: "button solid", onclick: () => api("lolalytics", {}) }, "Open matchup on Lolalytics"));

  const page = h("div", { className: "live" }, h("div", { className: "film", "aria-hidden": "true" }, art(champion)),
    h("section", { className: "stage", "aria-label": "Your numbers" }, h("div", { className: "pace" },
      h("header", { className: "shade" }, h("h1", null, `In game as ${me(live.game).champion}`), text("time", "", (now) => clock(now.time))),
      standard ? pace(live, champion, text, cells, per, me) : h("div", null, h("p", { className: "label" }, "Kill participation"), text("p", "number long", (now) => kills(now, true) ? percent(me(now).kills + me(now).assists, kills(now, true)) : "–")),
      h("dl", { className: "tally shade" }, own("K / D / A", "lead", (now) => score(me(now)), slashed),
        standard ? own("Kill participation", "", (now) => kills(now, true) ? percent(me(now).kills + me(now).assists, kills(now, true)) : "–") : own("CS per minute", "", (now) => per(now).toFixed(1)),
        own("Gold to spend", "", (now) => thousands(now.gold)), own("Vision score", "", (now) => Math.round(me(now).vision)), own("Total CS", "", (now) => me(now).cs))),
    h("div", { className: "aside" }, live.game.objectives.length > 0 && h("section", { className: "shade" }, h("h2", null, "Next objectives"),
      h("dl", { className: "next" }, live.game.objectives.map((_, index) => h("div", null, h("dt", null, text("span", "", (now) => now.objectives[index]?.name || ""), text("small", "", (now) => wait(now, index) > 0 ? "until it appears" : "")), text("dd", "", (now) => wait(now, index) > 0 ? clock(wait(now, index)) : "Is up")))),
      h("p", { className: "small" }, "Counted from the kills that the game announces to everyone.")), skills)),
    h("section", { className: "cast", "aria-label": "Both teams" }, strip(true, "Your team"), h("span"), h("ol", { className: "lanes", "aria-hidden": "true" }, lanes && order.map((role) => h("li", null, ROLES[role]))), strip(false, "Enemy team")));
  page.style.setProperty("--count", Math.min(5, Math.max(...[true, false].map((ours) => team(live.game, ours).length))));
  page.style.setProperty("--rows", [true, false].reduce((rows, ours) => rows + Math.ceil(team(live.game, ours).length / 5), 0));
  const shape = (now) => JSON.stringify([now.players.map((one) => [one.alias, one.ours, one.me, one.role]), now.objectives.length, Object.keys(app.catalog).length, app.playing?.matches?.[0]?.id]);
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

/** The large number, and a bar that compares it with the user's own average. */
function pace(live, champion, text, cells, per, me) {
  const average = usual(champion, undefined, null, app.playing);
  const number = h("p", { className: "number" });
  cells.push((now) => { const value = per(now).toFixed(1); if (number.textContent !== value) { number.textContent = value; number.classList.toggle("long", value.length > 3); } });
  if (!average) return h("div", null, h("p", { className: "label" }, "CS per minute"), number, h("p", { className: "shade" }, "Your average appears here after three saved matches on Summoner's Rift."));
  const most = Math.max(10, Math.ceil(average.cs + 2));
  const gap = (now) => Math.round((per(now) - average.cs) * now.time / 60);
  const state = (now) => now.time < 180 || gap(now) === 0 ? "even" : gap(now) > 0 ? "ahead" : "behind";
  const bar = h("div", { className: "against shade" }, h("p", { className: "average" }, "Average ", h("b", null, average.cs.toFixed(1))), h("div", { className: "track", "aria-hidden": "true" }, ["base", "extra", "tick"].map((part) => h("span", { className: part }))),
    text("p", "verdict", (now) => [state(now), now.time < 180 ? "" : gap(now)], ([how, by]) => by === "" ? ["The comparison starts at 3:00"] : by === 0 ? ["Exactly on your average"]
      : [h("strong", { className: how === "ahead" ? "win" : "loss" }, h("span", { className: "arrow", "aria-hidden": "true" }, ARROWS[how]), `${Math.abs(by)} CS ${how}`), how === "ahead" ? " of your average" : " your average"]));
  const part = (value) => `${Math.min(100, value / most * 100)}%`;
  bar.style.setProperty("--average", part(average.cs));
  cells.push((now) => { bar.style.setProperty("--now", part(per(now))); bar.classList.toggle("behind", per(now) < average.cs); bar.classList.toggle("early", now.time < 180); });
  return h("div", null, h("p", { className: "label" }, "CS per minute"), number, bar);
}

function advice(champion, role) {
  const all = statistics()?.champions?.[champion]?.[role];
  const skills = all?.skills?.[0];
  return skills && enough(skills.games) && h("div", null, h("p", { className: "strong" }, `Start ${[...skills.start].join(", ")}. Then max ${[...skills.max].join(", ")}`), h("p", { className: "small" }, `Most played, ${percent(skills.wins, skills.games)} wins in ${thousands(skills.games)} games`));
}

/* After the game */

function over(live, tools) {
  const line = app.playing?.matches?.[0];
  const fresh = line && line.id !== earlier && Date.now() - (line.at + line.length * 1000) < 20 * 60000;
  if (!fresh) {
    return empty("Game over", "League is still counting. Your match opens here by itself.");
  }
  const start = opened === line.id ? undefined : "overview";
  opened = line.id;
  const place = h("div", { className: "stack" }, h("p", { className: "quiet" }, "Loading the match…"));
  load(line.id, app.playing.puuid).then((match) => { place.replaceChildren(match ? matchView(match, line, tools, start) : h("a", { className: "link", href: "#matches" }, "Open it under Matches")); });
  return h("div", { className: "page" }, scene(line.champion, "home", h("p", null, h("span", { className: `giant ${tone(line.result)}` }, line.result === "Win" ? "Win" : line.result)),
    h("p", { className: "big" }, `${championName(line.champion)} · ${line.kills} / ${line.deaths} / ${line.assists}`), Number.isInteger(line.lp) && h("p", { className: "big" }, `${signed(line.lp)} LP`)), place);
}
