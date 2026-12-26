// Champion select: who plays which role, and what to pick or ban. Uses only champions, the user's own
// matches and totals over many games. Never looks at who the other players are.

import { app, ROLES, counted, known, wins, percent, thousands, championName } from "./core.js";
import { statistics, enough, rows } from "./tiers.js";

const ORDER = Object.keys(ROLES);
const SMITE = 11;

/** Where champions are usually played, by League's internal names. Own counts soon weigh more than this. */
const USUAL = {
  TOP: "Aatrox Ambessa Camille Chogath Darius DrMundo Fiora Gangplank Garen Gnar Gwen Illaoi Irelia Jax Jayce KSante Kayle Kennen Kled Malphite Mordekaiser Nasus Olaf Ornn Quinn Renekton Riven Rumble Sett Shen Singed Sion TahmKench Teemo Trundle Tryndamere Urgot Volibear Warwick Yorick",
  JUNGLE: "Amumu Belveth Briar Diana Ekko Elise Evelynn Fiddlesticks Gragas Graves Hecarim Ivern JarvanIV Karthus Kayn Khazix Kindred LeeSin Lillia MasterYi MonkeyKing Naafiri Nidalee Nocturne Nunu Rammus RekSai Rengar Sejuani Shaco Shyvana Skarner Taliyah Udyr Vi Viego XinZhao Zaahen Zac Zyra",
  MIDDLE: "Ahri Akali Akshan Anivia Annie AurelionSol Aurora Azir Cassiopeia Corki Fizz Galio Heimerdinger Hwei Kassadin Katarina Leblanc Lissandra Lux Malzahar Mel Orianna Pantheon Qiyana Ryze Swain Sylas Syndra Talon TwistedFate Veigar Velkoz Vex Viktor Vladimir Xerath Yasuo Yone Zed Ziggs Zoe",
  BOTTOM: "Aphelios Ashe Caitlyn Draven Ezreal Jhin Jinx Kaisa Kalista KogMaw Lucian MissFortune Nilah Samira Sivir Smolder Tristana Twitch Varus Vayne Xayah Yunara Zeri",
  UTILITY: "Alistar Bard Blitzcrank Brand Braum Janna Karma Leona Lulu Maokai Milio Morgana Nami Nautilus Neeko Poppy Pyke Rakan Rell Renata Senna Seraphine Sona Soraka Taric Thresh Yuumi Zilean",
};
/** Second roles, for champions that are often somewhere else. */
const ALSO = {
  TOP: "Akali Aurora Cassiopeia Heimerdinger Naafiri Pantheon Poppy Ryze Swain Sylas Vayne Vladimir Yasuo Yone Zac Zaahen",
  JUNGLE: "Ambessa Brand Gwen Jax Maokai Morgana Pantheon Poppy Qiyana Sylas Talon Teemo Trundle Volibear Warwick Zed",
  MIDDLE: "Diana Ekko Gragas Irelia Jayce Karma Kayle Kennen Naafiri Neeko Rumble Smolder Taliyah Tristana",
  BOTTOM: "Brand Senna Seraphine Swain Yasuo Ziggs",
  UTILITY: "Amumu Fiddlesticks Hwei Lux Mel Pantheon Shaco Swain TahmKench Velkoz Xerath Zyra",
};
const words = (lists) => Object.fromEntries(Object.entries(lists).map(([role, names]) => [role, new Set(names.toLowerCase().split(" "))]));
const [FIRST, SECOND] = [words(USUAL), words(ALSO)];

/** Where each class of champion is played, for champions that are not in the lists yet. */
const CLASSES = {
  marksman: { BOTTOM: 8, MIDDLE: 1, TOP: 1 },
  support: { UTILITY: 9, MIDDLE: 1 },
  mage: { MIDDLE: 6, UTILITY: 3, BOTTOM: 1 },
  assassin: { MIDDLE: 6, JUNGLE: 4 },
  fighter: { TOP: 5, JUNGLE: 4, MIDDLE: 1 },
  tank: { TOP: 4, JUNGLE: 3, UTILITY: 3 },
};

const own = (role) => counted(app.playing?.matches || []).filter((game) => game.role === role);
const facing = (all, id) => all?.versus?.find((one) => one.id === id && enough(one.games));

/** How likely a champion plays each role, before looking at the rest of the team. */
function habits(id) {
  const alias = app.catalog.champion?.[id]?.alias?.toLowerCase();
  const listed = ORDER.map((role) => (FIRST[role].has(alias) ? 3 : 0) + (SECOND[role].has(alias) ? 1 : 0));
  const weight = listed.reduce((total, one) => total + one, 0);
  const roles = (known(`champion/${id}`)?.roles || []).map((one) => CLASSES[one]).filter(Boolean);
  const counts = ORDER.map((role) => (statistics()?.champions?.[id]?.[role]?.games || 0) + counted(app.playing?.matches || []).filter((game) => game.versus === id && game.role === role).length);
  const all = counts.reduce((total, one) => total + one, 0);
  return ORDER.map((role, index) => {
    // The first class of a champion is the main one.
    const [first, second] = roles.map((one) => (one[role] || 0) / 10);
    const classes = roles.length ? (second === undefined ? first : first * 0.7 + second * 0.3) : 0.2;
    const guess = weight ? listed[index] / weight : classes;
    // The guess counts as 20 games. The small extra keeps unusual picks possible.
    return (counts[index] + guess * 20) / (all + 20) + 0.01;
  });
}

/** The likely role of each enemy, or none if it is unclear. `fixed` is the one in the user's role, if the user said so. */
export function likelyRoles(enemies, role, fixed) {
  const chances = enemies.map((one) => {
    // Only one enemy is in the user's role, and the user knows best who that is.
    const told = fixed && one.role === role ? -1 : ORDER.indexOf(one.role);
    const sure = fixed && role ? (one.champion === fixed ? ORDER.indexOf(role) : -1) : -1;
    const at = sure >= 0 ? sure : told;
    if (at >= 0) return ORDER.map((_, index) => Number(index === at));
    const usual = habits(one.champion);
    if (one.spells?.includes(SMITE)) return usual.map((chance, index) => index === 1 ? 1 : chance / 100);
    return usual;
  });
  const total = enemies.map(() => ORDER.map(() => 0));
  let sum = 0;
  // Every way to divide the roles, because two champions rarely share one.
  const divide = (index, chance, taken) => {
    if (index === enemies.length) {
      sum += chance;
      taken.forEach((place, enemy) => { total[enemy][place] += chance; });
      return;
    }
    chances[index].forEach((part, place) => { if (part && !taken.includes(place)) divide(index + 1, chance * part, [...taken, place]); });
  };
  if (enemies.length <= ORDER.length) divide(0, 1, []);
  return new Map(enemies.map((one, index) => {
    const best = total[index].indexOf(Math.max(...total[index]));
    return [one.champion, sum && total[index][best] / sum >= 0.5 ? ORDER[best] : null];
  }));
}

const steady = (won, games, weight, middle = 0.5) => (won + middle * weight) / (games + weight);
const best = (list, most) => list.sort((a, b) => b.score - a.score || a.id - b.id).slice(0, most);

/** One idea would look like an order, so there are several or none. */
const several = (ideas) => ideas.length > 1 ? ideas : [];

/** Champions for this role: the user's own best ones, and a few that do well for everybody. Those only with `others`, once it is known what the user can pick. */
export function pickIdeas(role, rival, isFree, team, others) {
  const games = own(role);
  const groups = Map.groupBy(games, (game) => game.champion);
  const table = new Map(rows(role).map((one) => [one.id, one]));
  const physical = team.map((id) => known(`champion/${id}`)?.damage).filter(Boolean);
  const share = physical.filter((kind) => kind === "kPhysical").length / physical.length;
  const lacks = physical.length < 2 ? null : share >= 0.75 ? "kMagic" : share === 0 && !physical.includes("kMixed") ? "kPhysical" : null;
  const idea = (id) => {
    const mine = groups.get(id) || [];
    const all = enough(table.get(id)?.games || 0) ? table.get(id) : null;
    const against = rival ? mine.filter((game) => game.versus === rival) : [];
    const matchup = rival ? facing(statistics()?.champions?.[id]?.[role], rival) : null;
    const usual = steady(wins(mine), mine.length, 10);
    const score = usual - 0.5 + Math.min(mine.length, 20) / 500 + (all ? all.score - 0.5 : 0)
      + (against.length ? steady(wins(against), against.length, 6, usual) - usual : 0) + (matchup ? steady(matchup.wins, matchup.games, 100, all?.win) - (all?.win ?? 0.5) : 0);
    return { id, score, mine, all, matchup, reasons: [
      mine.length > 0 && `You won ${wins(mine)} of ${mine.length} as ${ROLES[role]}`,
      against.length > 0 && `You won ${wins(against)} of ${against.length} against ${championName(rival)}`,
      matchup && `Wins ${percent(matchup.wins, matchup.games)} against ${championName(rival)} in ${thousands(matchup.games)} games`,
      !matchup && all && `Everybody wins ${percent(all.wins, all.games)} of ${thousands(all.games)} games`,
      lacks && known(`champion/${id}`)?.damage === lacks && `Adds ${lacks === "kMagic" ? "magic" : "physical"} damage to your team`,
    ].filter(Boolean) };
  };
  const usable = (id) => isFree(id) && id !== rival;
  const mine = best([...groups.keys()].filter(usable).map(idea), Infinity);
  const good = mine.filter((one) => one.mine.length >= 2 && one.score > -0.05).slice(0, 3);
  // With too few of those, the rest of what the user plays gives a choice.
  const played = good.length > 1 ? good : [...good, ...mine.filter((one) => !good.includes(one))].slice(0, 3);
  const fresh = !others ? [] : best([...table.keys()].filter((id) => usable(id) && !played.some((one) => one.id === id)).map(idea)
    .filter((one) => one.all && one.all.games >= 200 && one.all.score >= 0.505 && (!one.matchup || one.matchup.wins / one.matchup.games >= 0.5)), 2);
  return several([...played, ...fresh.map((one) => ({ ...one, reasons: [...one.reasons, one.mine.length === 0 && "New for you in this role"].filter(Boolean) }))]);
}

/** What to ban: champions that beat the user, that beat the user's champion, or that win a lot in this role. */
export function banIdeas(role, champion, isFree) {
  const games = own(role);
  const most = [...Map.groupBy(games, (game) => game.champion)].filter(([id]) => isFree(id)).sort((a, b) => b[1].length - a[1].length)[0]?.[0];
  const mine = champion || most;
  const ideas = new Map();
  const add = (id, score, reason) => {
    if (!(id > 0) || id === mine || !isFree(id)) return;
    const one = ideas.get(id) || { id, score: 0, reasons: [] };
    one.score += score;
    one.reasons.push(reason);
    ideas.set(id, one);
  };
  const lostTo = [...Map.groupBy(games, (game) => game.versus)].map(([id, list]) => [id, list.length - wins(list), list.length]).filter(([, lost, all]) => lost > all / 2);
  const tell = ([id, lost, all]) => add(id, steady(lost, all, 6) - 0.5, `You lost ${lost} of ${all} against it as ${ROLES[role]}`);
  lostTo.filter(([, lost]) => lost > 1).forEach(tell);
  for (const one of statistics()?.champions?.[mine]?.[role]?.versus || []) {
    const lost = one.games - one.wins;
    if (enough(one.games) && steady(lost, one.games, 100) >= 0.51) add(one.id, (steady(lost, one.games, 100) - 0.5) * 1.5, `Beats ${championName(mine)} in ${percent(lost, one.games)} of ${thousands(one.games)} games`);
  }
  for (const one of rows(role)) {
    if (enough(one.games) && one.score >= 0.51 && one.pick >= 0.01) add(one.id, one.score - 0.5, `Wins ${percent(one.wins, one.games)} of ${thousands(one.games)} games as ${ROLES[role]}`);
  }
  const strong = best([...ideas.values()], 4);
  if (strong.length > 1) return strong;
  // One lost game says little, so it only fills up the choice.
  const before = new Set(ideas.keys());
  lostTo.filter(([, lost]) => lost === 1).forEach(tell);
  return several([...strong, ...best([...ideas.values()].filter((one) => !before.has(one.id)), 3)]);
}

/** What is known about a matchup: the user's own matches, and everybody's. */
export function matchup(champion, rival, role) {
  const games = own(role).filter((game) => game.versus === rival);
  const same = games.filter((game) => game.champion === champion);
  return { games, same, all: facing(statistics()?.champions?.[champion]?.[role], rival) };
}
