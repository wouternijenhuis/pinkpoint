// The first page: the evening so far, with the most played champion behind it.

import { app, h, api, picture, championName, scene, rankText, record, wins, losses, counted, count, sum, kda, kdaText, thousands, rate, day, panel, meter, nothingYet, seenText } from "./core.js";
import { recentRow } from "./matches.js";
import { chart } from "./chart.js";
import { people } from "./duos.js";

const TIERS = ["IRON", "BRONZE", "SILVER", "GOLD", "PLATINUM", "EMERALD", "DIAMOND", "MASTER", "GRANDMASTER", "CHALLENGER"];
const DIVISIONS = ["IV", "III", "II", "I"];

/** Ranks on one line, 100 points per division. Master and up have no divisions. */
function points(rank) {
  const tier = TIERS.indexOf(rank?.tier);
  if (tier < 0) return null;
  return tier >= 7 ? 2800 + rank.lp : tier * 400 + Math.max(0, DIVISIONS.indexOf(rank.division)) * 100 + rank.lp;
}

function levelName(value) {
  if (value >= 2800) return `Master ${value - 2800}`;
  const tier = TIERS[Math.max(0, Math.floor(value / 400))];
  return value % 100 ? `${value % 100} LP` : `${tier[0]}${tier.slice(1, 3).toLowerCase()} ${4 - Math.floor((value % 400) / 100)}`;
}

/** The games since the last long break. */
export function session(games) {
  const some = [];
  for (const game of games) {
    const next = some.at(-1);
    if (next && next.at - (game.at + game.length * 1000) > 3 * 3600000) break;
    some.push(game);
  }
  return some.length && Date.now() - some[0].at < 14 * 3600000 ? some : [];
}

export const favourite = (games) => {
  const groups = [...Map.groupBy(games.slice(0, 40), (game) => game.champion)].sort((a, b) => b[1].length - a[1].length);
  return groups[0]?.[0] || 0;
};

export function homeView(tools, lobby) {
  const me = app.me;
  if (!me?.name || (app.playing.state === "off" && !me.matches.length)) return lobby ? h("div", { className: "page plain" }, lobby) : nothingYet(tools.turnOn);
  const games = counted(me.matches);
  const recent = games.slice(0, 20);
  const [solo, flex] = me.ranks || [];
  const main = solo?.tier || !flex?.tier ? solo : flex;
  const second = main === solo ? flex : solo;
  const top = scene(favourite(games), "home",
    h("p", { className: "row" }, !me.all && [picture("profile", me.icon, "face middle"), h("span", null, h("b", null, me.name), h("span", { className: "quiet" }, ` #${me.tag} · Level ${me.level}`))]),
    me.all && h("h1", { className: "giant" }, "All accounts"), me.all && h("ul", { className: "together" }, app.playing.accounts.map((one) => { const rank = one.ranks.find((two) => two.tier); return h("li", { className: "row tight" }, picture("profile", one.icon, "face small-face"), h("b", null, one.name), h("span", { className: "quiet" }, rank ? `${rankText(rank)}, ${rank.lp} LP` : "Unranked")); })),
    main && h("div", null, h("h1", { className: "giant" }, rankText(main), main.tier && h("span", { className: "title" }, `  ${main.lp} LP`)),
      h("p", null, `${main.name} · ${record(main)}`),
      second?.tier && h("p", { className: "quiet" }, `${second.name} · ${rankText(second)} ${second.lp} LP · ${record(second)}`)),
    recent.length > 0 && h("div", { className: "row" },
      h("div", { className: "pins", role: "img", "aria-label": `Last ${recent.length} matches, newest first: ${recent.map((game) => game.result).join(", ")}` },
        recent.map((game) => h("i", { className: game.result === "Win" ? "w" : "l", title: `${game.result}, ${championName(game.champion)}` }))),
      h("p", null, `${wins(recent)}W ${losses(recent)}L`, h("span", { className: "quiet" }, " · newest first"))));
  const note = app.playing.state === "off" ? h("div", { className: "note" }, h("span", { className: "grow" }, "The League companion is off, so nothing here updates."), h("button", { className: "button main", onclick: tools.turnOn }, "Turn on"))
    : app.playing.state === "closed" ? h("div", { className: "note" }, `League is closed. You see what is saved on this PC${me.seen ? `, from ${seenText(me.seen)}` : ""}.`) : null;
  const mastery = h("div", { className: "stack" });
  fillMastery(mastery);
  return h("div", { className: "page" }, top, note, lobby, h("div", { className: "columns" },
    h("div", { className: "stack" }, tonight(session(games)), h("section", { className: "stack" },
      h("div", { className: "row apart" }, h("h2", null, "Recent matches"), h("a", { className: "link", href: "#matches" }, "All matches")),
      me.matches.length ? h("div", { className: "recent" }, me.matches.filter((game) => !game.custom).slice(0, 8).map(recentRow)) : h("p", { className: "quiet" }, "Play a game and it appears here."))),
    h("div", { className: "stack" }, !me.all && climb(me.history || [], solo?.tier ? "Solo" : "Flex"), pool(games), mastery, mates(me.matches, tools))));
}

function tonight(games) {
  if (!games.length) return null;
  const minutes = Math.round(sum(games, "length") / 60);
  const change = games.filter((game) => Number.isInteger(game.lp));
  const best = [...games].sort((a, b) => (b.kills + b.assists) / Math.max(1, b.deaths) - (a.kills + a.assists) / Math.max(1, a.deaths))[0];
  const lp = sum(change, "lp");
  return panel(new Date(games[0].at).getHours() >= 17 ? "Tonight" : "This session", h("dl", { className: "facts" },
    h("div", { className: "fact" }, h("dt", null, "Matches"), h("dd", null, `${wins(games)}W ${losses(games)}L`), h("dd", { className: "quiet small" }, minutes >= 60 ? `${Math.floor(minutes / 60)} h ${minutes % 60} min in game` : `${minutes} min in game`)),
    change.length > 0 && h("div", { className: "fact" }, h("dt", null, "LP"), h("dd", null, `${lp < 0 ? "−" : "+"}${Math.abs(lp)}`), h("dd", { className: "quiet small" }, count(change.length, "ranked match"))),
    h("div", { className: "fact" }, h("dt", null, "KDA"), h("dd", null, kda(games)), h("dd", { className: "quiet small" }, ["kills", "deaths", "assists"].map((key) => (sum(games, key) / games.length).toFixed(1)).join(" / "))),
    h("div", { className: "fact" }, h("dt", null, "Best match"), h("dd", null, `${best.kills} / ${best.deaths} / ${best.assists}`), h("dd", { className: "quiet small" }, championName(best.champion)))));
}

function climb(history, queue) {
  const line = history.map((one) => ({ at: one.at, rank: one.ranks?.find((rank) => rank.name === queue) })).map((one) => ({ ...one, value: points(one.rank) })).filter((one) => one.value !== null)
    .filter((one, index, all) => index === 0 || one.value !== all[index - 1].value).slice(-60);
  if (line.length < 2) return panel("LP over time", h("p", { className: "quiet" }, "League does not keep your past LP. Pinkpoint writes it down from now on, and your line appears after your next ranked match."));
  const last = line.length - 1;
  const text = (one) => `${rankText(one.rank)}, ${one.rank.lp} LP`;
  return panel(`LP over time, ${queue}`, chart({
    last, tracks: [{ title: "", height: 120, show: levelName, lines: [{ look: "you", values: line.map((one) => one.value) }] }],
    ticks: [[0, day(line[0].at)], [last, day(line[last].at)]], read: (at) => [h("b", null, text(line[at])), h("span", { className: "quiet" }, day(line[at].at))],
    story: `Rank over time, from ${text(line[0])} to ${text(line[last])}.`, table: [["Day", "Rank"], line.map((one) => [day(one.at), text(one)])],
  }));
}

function pool(games) {
  const groups = [...Map.groupBy(games, (game) => game.champion)].sort((a, b) => b[1].length - a[1].length).slice(0, 5);
  if (!groups.length) return null;
  return panel("Champion pool", h("ul", { className: "lines" }, groups.map(([id, list]) => h("li", null, picture("champion", id, "face middle"),
    h("div", { className: "grow" }, h("div", { className: "row apart tight" }, h("a", { className: "link", href: `#champions/${id}` }, championName(id)), h("span", null, `${rate(wins(list), list.length)} won`)),
      meter(wins(list) / list.length, "won"), h("p", { className: "quiet small" }, `${count(list.length, "match")} · ${kdaText(kda(list))}`))))));
}

let mastery = { of: "", all: null };

async function fillMastery(place) {
  if (!app.me?.puuid) return;
  // It changes with every game and with another account.
  const of = `${app.me.puuid}/${app.me.matches[0]?.id}`;
  const all = mastery.of === of ? mastery.all : await api(`mastery/${app.me.puuid}`);
  if (all) mastery = { of, all };
  if (!all?.length || !of.startsWith(`${app.me.puuid}/`)) return;
  place.replaceChildren(panel("Mastery", h("ul", { className: "lines" }, all.slice(0, 5).map((one) => h("li", null, picture("champion", one.champion, "face middle"),
    h("a", { className: "link grow", href: `#champions/${one.champion}` }, championName(one.champion)), h("span", { className: "quiet" }, `Level ${one.level}`), h("b", null, thousands(one.points)))))));
}

/** People from the user's own team in more than one saved match. */
function mates(matches, tools) {
  const often = people(matches).slice(0, 5);
  if (!often.length) return null;
  return panel("Played with", h("ul", { className: "lines" }, often.map((one) => h("li", null, h("button", { className: "link grow", onclick: () => tools.openPlayer(one.puuid) }, one.name),
    h("span", { className: "quiet" }, `${one.won}W ${one.games - one.won}L`)))), h("p", null, h("a", { className: "link", href: "#tiers/duos" }, "Compare them")));
}
