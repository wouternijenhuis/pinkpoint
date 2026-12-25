// What a match says about how somebody played. Everything here is counted from the match itself and the
// user's own other matches, after the game. It names moments, not causes, and gives no score.

import { ROLES, championName, clock, count, counted, thousands } from "./core.js";

const RIFT = [400, 420, 430, 440, 480, 490];
/** Matches with lanes, where CS, gold and vision can be compared. */
export const laned = (games) => counted(games).filter((game) => RIFT.includes(game.queue));

const minutes = (game) => Math.max(1, game.length / 60);
const known = (value) => typeof value === "number";
const gap = (mine, theirs) => known(mine) && known(theirs) ? mine - theirs : null;

/** Supports leave the minions to others, and without a known role nobody can say. */
const farms = ({ role }) => Boolean(role) && role !== "UTILITY";

/** Every number that is followed over time. `less` means that a lower one is better. */
export const MEASURES = {
  cs: { name: "CS per minute", of: (game) => !farms(game) ? null : game.cs / minutes(game), show: (value) => value.toFixed(1), close: 0.3 },
  cs10: { name: "CS at 10 minutes", of: (game) => !farms(game) ? null : game.moments?.cs10 ?? null, show: (value) => Math.round(value), close: 3 },
  csgap: { name: "CS against your opponent at 10 min", of: (game) => !farms(game) ? null : gap(game.moments?.cs10, game.moments?.foe_cs10), show: (value) => plus(Math.round(value)), close: 3 },
  goldgap: { name: "Gold against your opponent at 15 min", of: (game) => gap(game.moments?.gold15, game.moments?.foe_gold15), show: (value) => plus(Math.round(value)), close: 150 },
  deaths: { name: "Deaths", of: (game) => game.deaths, show: (value) => Number.isInteger(value) ? value : value.toFixed(1), less: true, close: 0.5 },
  kills: { name: "Kill participation", of: (game) => game.team_kills > 0 ? 100 * (game.kills + game.assists) / game.team_kills : null, show: (value) => `${Math.round(value)}%`, close: 3 },
  vision: { name: "Vision per minute", of: (game) => game.vision / minutes(game), show: (value) => value.toFixed(2), close: 0.08 },
};
const plus = (value) => value === 0 ? "even" : `${value > 0 ? "+" : "−"}${thousands(Math.abs(value))}`;

/** The average of the matches that have this number, or `null` if there are too few. */
export function average(what, games, enough = 3) {
  const all = games.map(MEASURES[what].of).filter(known);
  return all.length >= enough ? all.reduce((total, one) => total + one, 0) / all.length : null;
}

/* Goals */

export const GOALS = {
  cs: { first: 7, step: 0.1, most: 15 }, cs10: { first: 70, step: 1, most: 150 }, deaths: { first: 5, step: 1, most: 20 },
  kills: { first: 50, step: 1, most: 100 }, vision: { first: 1, step: 0.05, most: 5 },
};
export const goalText = (goal) => `${MEASURES[goal.what].name}: ${goal.what === "deaths" ? "at most" : "at least"} ${goal.to}${goal.what === "kills" ? "%" : ""}${goal.role ? ` as ${ROLES[goal.role]}` : ""}`;

/** Whether a match reached a goal, or `null` if the goal is not about this match. */
export function reached(goal, game) {
  if (!laned([game]).length || (goal.role && goal.role !== game.role)) return null;
  const value = MEASURES[goal.what].of(game);
  if (!known(value)) return null;
  // Compared as it is shown, so 6.96 counts for a goal of 7.0.
  const digits = goal.what === "vision" ? 100 : goal.what === "cs" ? 10 : 1;
  const shown = Math.round(value * digits) / digits;
  return MEASURES[goal.what].less ? shown <= goal.to : shown >= goal.to;
}

/* One match */

const WEIGHT = { Baron: 5, "Elder Dragon": 5, Inhibitor: 4, "Rift Herald": 2, Tower: 2, Voidgrub: 0 };
const weight = (what) => WEIGHT[what] ?? 3;
const called = (what) => ({ Baron: "Baron", Inhibitor: "an inhibitor", Tower: "a tower", "Rift Herald": "Rift Herald", "Elder Dragon": "the Elder Dragon", Dragon: "a dragon" })[what] || `the ${what}`;
const SOON = 60;

/** The three minutes in which the difference in one line grew most, in the direction of `sign`. */
function turn(mine, theirs, until, sign) {
  let best = null;
  for (let to = 3; to <= until; to++) {
    const change = sign * ((mine[to] - theirs[to]) - (mine[to - 3] - theirs[to - 3]));
    if (change > (best?.change || 0)) best = { change, from: to - 3, to };
  }
  return best;
}

/**
 * The moments of a match that stand out: `{ good, cost }`, each at most four, the clearest first.
 * One is `{ title, text, at }`, with `at` in seconds. `null` if the match has no lanes to look at.
 */
export function review(match, line, usually) {
  if (match.map !== 11 || match.teams.length !== 2 || !laned([line]).length || line.custom) return null;
  const all = match.teams.flatMap((team) => team.players.map((player) => ({ ...player, team: team.id })));
  const me = all.find((player) => player.me);
  if (!me) return null;
  const foe = me.role ? all.find((player) => player.team !== me.team && player.role === me.role) : null;
  const team = match.teams.find((one) => one.id === me.team);
  const good = [];
  const cost = [];
  const add = (fine, size, title, text, at) => (fine ? good : cost).push({ size, title, text, at });
  const long = match.length / 60;
  const mine = match.series?.[me.id];
  const theirs = foe && match.series?.[foe.id];
  const last = Math.min(Math.floor(long), (mine?.gold.length || 0) - 1);

  if (mine && theirs && last >= 10) {
    const against = championName(foe.champion);
    const cs = mine.cs[10] - theirs.cs[10];
    if (farms(me) && Math.abs(cs) >= 10) add(cs > 0, Math.abs(cs) / 10, `${Math.abs(cs)} CS ${cs > 0 ? "ahead of" : "behind"} ${against} at 10 min`, `${mine.cs[10]} against ${theirs.cs[10]}.`, 600);
    const at = Math.min(15, last);
    const gold = mine.gold[at] - theirs.gold[at];
    if (Math.abs(gold) >= 500) {
      const most = turn(mine.gold, theirs.gold, at, Math.sign(gold));
      add(gold > 0, Math.abs(gold) / 500, `${thousands(Math.abs(gold))} gold ${gold > 0 ? "ahead of" : "behind"} ${against} at ${at} min`,
        most && `The gap grew most between ${most.from} and ${most.to} min, by ${thousands(most.change)}.`, (most ? most.to : at) * 60);
    }
  }

  const deaths = match.kills.filter((kill) => kill.victim === me.id).map((kill) => kill.at).sort((a, b) => a - b);
  const early = deaths.filter((at) => at < 600);
  if (match.series && last >= 10) {
    if (early.length >= 2) add(false, early.length, `${early.length} deaths before 10 min`, `At ${early.map(clock).join(", ")}.`, early[0]);
    else if (!deaths.some((at) => at < 900) && last >= 15) add(true, 1.5, "No death before 15 min", deaths.length ? `Your first one was at ${clock(deaths[0])}.` : "You never died.", null);
  }
  if (usually && line.deaths >= 5 && line.deaths >= usually.deaths * 1.4) add(false, line.deaths / Math.max(1, usually.deaths), `${line.deaths} deaths`, `You usually have ${usually.deaths.toFixed(1)}.`, deaths.at(-1));
  else if (long >= 20 && line.deaths <= 2 && (!usually || line.deaths < usually.deaths) && deaths.some((at) => at < 900)) add(true, 2, `Only ${count(line.deaths, "death")} in ${Math.round(long)} min`, usually && `You usually have ${usually.deaths.toFixed(1)}.`, null);

  // What was taken within a minute of a death or a kill. Two things can also just happen together, so it only says when.
  const near = (events, moments) => events.filter((event) => weight(event.what) > 0)
    .map((event) => ({ ...event, before: moments.filter((at) => at <= event.at && event.at - at <= SOON).at(-1) }))
    .filter((event) => event.before !== undefined)
    .sort((a, b) => weight(b.what) - weight(a.what) || a.at - b.at);
  const lost = near(match.events.filter((event) => !event.mine), deaths);
  if (lost.length) {
    const others = new Set(lost.map((event) => event.before)).size - 1;
    add(false, weight(lost[0].what) / 1.5, `The enemy took ${called(lost[0].what)} ${lost[0].at - lost[0].before} s after your death`, `You died at ${clock(lost[0].before)}.${others > 0 ? ` They also took something within a minute of ${count(others, "other death")}.` : ""}`, lost[0].before);
  }
  const helped = match.kills.filter((kill) => kill.killer === me.id || kill.assists.includes(me.id)).map((kill) => kill.at);
  const won = near(match.events.filter((event) => event.mine), helped);
  if (won.length) add(true, weight(won[0].what) / 2, `Your team took ${called(won[0].what)} ${won[0].at - won[0].before} s after your kill or assist`, `The kill was at ${clock(won[0].before)}.`, won[0].before);

  const monsters = match.events.filter((event) => event.mine && !["Tower", "Inhibitor", "Voidgrub"].includes(event.what));
  const part = monsters.filter((event) => event.who?.includes(me.id));
  if (monsters.length >= 3 && part.length / monsters.length >= 0.7) add(true, 1.4, `You helped with ${part.length} of ${monsters.length} big monsters`, "Dragons, Rift Herald and Baron.", part[0].at);
  else if (monsters.length >= 3 && part.length <= 1 && me.role && me.role !== "TOP") add(false, 1.1, `You helped with ${part.length} of ${monsters.length} big monsters`, "Dragons, Rift Herald and Baron.", monsters.find((event) => !part.includes(event)).at);

  if (team.kills >= 10) {
    const share = (line.kills + line.assists) / team.kills;
    const before = usually?.kills;
    const text = `${line.kills + line.assists} of ${count(team.kills, "team kill")}.${before ? ` You usually have ${Math.round(100 * before)}%.` : ""}`;
    if (share >= 0.6 && (!before || share >= before)) add(true, share * 2, `Part of ${Math.round(100 * share)}% of the kills`, text, null);
    else if (share <= 0.35 && (!before || share < before)) add(false, 1.3, `Part of ${Math.round(100 * share)}% of the kills`, text, null);
  }
  if (usually && long >= 15) {
    const cs = line.cs / minutes(line);
    if (farms(me) && usually.cs >= 3 && Math.abs(cs - usually.cs) >= usually.cs * 0.12) add(cs > usually.cs, Math.abs(cs - usually.cs), `${cs.toFixed(1)} CS per minute`, `You usually have ${usually.cs.toFixed(1)}.`, null);
    const vision = line.vision / minutes(line);
    if (usually.vision > 0 && Math.abs(vision - usually.vision) >= usually.vision * 0.3) add(vision > usually.vision, 1.2, `Vision score ${line.vision}`, `${vision.toFixed(2)} per minute. You usually have ${usually.vision.toFixed(2)}.`, null);
  }
  const wards = me.totals?.control;
  if (long >= 20 && wards === 0) add(false, 1, "No control wards", "You bought none in this match.", null);
  else if (long >= 20 && wards >= (me.role === "UTILITY" ? 6 : 4)) add(true, 1, `${wards} control wards`, "They also take away the enemy's vision.", null);

  if (line.result === "Loss" && match.lead.length) {
    const top = Math.max(...match.lead);
    if (top >= 3000) add(false, 1.6, `Your team was ${thousands(top)} gold ahead`, `That was at ${match.lead.indexOf(top)} min, before the game turned.`, match.lead.indexOf(top) * 60);
  }
  const best = (list) => list.sort((a, b) => b.size - a.size).slice(0, 4).map(({ title, text, at }) => ({ title, text: text || "", at: at ?? null }));
  return { good: best(good), cost: best(cost) };
}

/* Many matches */

/** What often comes back, as `{ good, text, part, of }`. Needs at least five matches that can show it. */
export function patterns(games) {
  const found = [];
  const look = (good, text, fits, test, often = 0.5) => {
    const some = games.filter(fits);
    const hits = some.filter(test).length;
    if (some.length >= 5 && hits / some.length >= often) found.push({ good, text, part: hits, of: some.length });
  };
  const csgap = MEASURES.csgap.of;
  const goldgap = MEASURES.goldgap.of;
  const timed = (game) => Array.isArray(game.moments?.deaths) && game.length >= 900;
  look(true, "Ahead in CS at 10 min, by 10 or more", (game) => known(csgap(game)), (game) => csgap(game) >= 10);
  look(false, "Behind in CS at 10 min, by 10 or more", (game) => known(csgap(game)), (game) => csgap(game) <= -10);
  look(true, "Ahead in gold at 15 min, by 500 or more", (game) => known(goldgap(game)), (game) => goldgap(game) >= 500);
  look(false, "Behind in gold at 15 min, by 500 or more", (game) => known(goldgap(game)), (game) => goldgap(game) <= -500);
  look(true, "No death before 10 min", timed, (game) => !game.moments.deaths.some((at) => at < 600), 0.6);
  look(false, "Two or more deaths before 10 min", timed, (game) => game.moments.deaths.filter((at) => at < 600).length >= 2, 0.3);
  look(false, "No control wards in a match of 20 min or more", (game) => known(game.control) && game.length >= 1200, (game) => game.control === 0, 0.4);
  look(true, "Part of at least 60% of the team's kills", (game) => game.team_kills >= 10, (game) => MEASURES.kills.of(game) >= 60);
  return found.sort((a, b) => b.part / b.of - a.part / a.of);
}

