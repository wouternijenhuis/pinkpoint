// The user's own accounts: which one is shown, the button for it, and removing one.

import { app, h, api, tell, picture, rankText, count, panel, seenText } from "./core.js";

/** An account number, "all", or `null` for the account that League opened last. */
let choice = null;
let opened = "";
/** Looks in a row without League. One can be a hiccup, after two the next login counts as new. */
let closed = 0;

/** What to show, after League told which account it is on. The window follows a login. */
export async function view(playing) {
  closed = playing.state === "on" ? 0 : closed + 1;
  if (closed > 1) opened = "";
  if (playing.state === "on" && playing.puuid !== opened) {
    opened = playing.puuid;
    choice = null;
  }
  if (!choice || choice === playing.puuid) return playing;
  const wanted = choice;
  const answer = await api(`accounts/${wanted}`);
  if (answer) return wanted === "all" ? { ...answer, name: "All accounts", ranks: [], history: [], goals: [], waiting: [] } : answer;
  if (choice === wanted) choice = null;
  return playing;
}

export const follow = () => { const other = choice !== null; choice = null; return other; };
export const isOwn = (puuid) => Boolean(app.playing?.accounts?.some((one) => one.puuid === puuid));
export const accountOf = (puuid) => app.playing?.accounts?.find((one) => one.puuid === puuid);
const isOpen = (one) => app.playing?.state === "on" && one.puuid === app.playing.puuid;
const seen = (one) => isOpen(one) ? "Open in League" : one.seen ? `Last seen ${seenText(one.seen)}` : "Saved on this PC";
const best = (one) => one.ranks?.find((rank) => rank.tier);

const layers = () => h("span", { className: "face middle layers", "aria-hidden": "true" }, h("svg", { viewBox: "0 0 24 24" }, h("path", { d: "M12 4l8 4-8 4-8-4zM4 12l8 4 8-4M4 16l8 4 8-4" })));

/** At the top of the rail. Nothing without a saved account. */
export function button() {
  if (!app.playing?.accounts?.length) return null;
  const all = app.me.all;
  return h("button", { id: "account", popovertarget: "accounts", "aria-label": `Account: ${app.me.name}. Choose another`, title: app.me.name, onclick: fill },
    all ? layers() : picture("profile", app.me.icon, "face middle"), h("span", { className: "cut" }, all ? "All" : app.me.name));
}

let pick = () => {};
export const onPick = (action) => { pick = action; };

export function choose(id) {
  choice = id;
  location.hash = "#matches";
  return pick();
}

/** Says so when changes that waited are in League. Cancelled ones are taken off first. */
export function tellSent(before, now) {
  if (before?.puuid !== now.puuid || now.state !== "on") return;
  const gone = (before.waiting || []).filter((one) => !cancelled.has(one.at) && !now.waiting?.some((two) => two.id === one.id));
  if (gone.length) tell(gone.length === 1 ? "Your saved change is in League now" : `${gone.length} saved changes are in League now`);
}

const cancelled = new Set();

/** What waits for League, with why it is not there yet. */
export function waiting(account, done) {
  const all = account?.waiting || [];
  if (!all.length) return null;
  const change = async (one, again) => {
    cancelled.add(one.at);
    if (!await api(`waiting/${account.puuid}`, { id: one.id, again })) return tell("This did not work. Try again");
    if (again) cancelled.delete(one.at);
    done();
  };
  return panel("Waiting for League", h("p", { className: "quiet" }, `These go into League when ${account.name} opens, outside champion select and games.`),
    h("ul", { className: "lines" }, all.map((one) => {
      const text = one.kind === "runes" ? `Runes: ${one.name}, ${one.page.keystone}` : one.kind === "remove" ? `Delete ${one.set.title || "an item set"}` : `Item set: ${one.set.title}`;
      return h("li", null, picture("champion", one.champion || one.set?.champion, "face middle"), h("div", { className: "grow" }, h("p", null, text), one.problem && h("p", { className: "care small" }, one.problem)),
        one.problem && h("button", { className: "button", "aria-label": `Try again: ${text}`, onclick: () => change(one, true) }, "Try again"),
        h("button", { className: "button", "aria-label": `Cancel: ${text}`, onclick: () => change(one, false) }, "Cancel"));
    })));
}

/** The list opens from the button, over the page. */
function fill() {
  const place = document.getElementById("accounts");
  const line = (id, face, name, tag, more, current) => h("button", { className: "account", "aria-current": current ? "true" : null, autofocus: current, onclick: () => { place.hidePopover(); choice = id; pick(); } },
    face, h("span", { className: "cut" }, h("b", null, name), tag && h("span", { className: "quiet" }, ` #${tag}`), h("br"), h("span", { className: "quiet small" }, more)));
  const all = app.playing.accounts;
  place.replaceChildren(h("h2", null, "Accounts"), h("div", null,
    all.length > 1 && line("all", layers(), "All accounts", "", `${count(all.reduce((sum, one) => sum + one.matches, 0), "match")} together`, app.me.all),
    all.map((one) => line(one.puuid, picture("profile", one.icon, "face middle"), one.name, one.tag,
      [best(one) ? rankText(best(one)) : "Unranked", count(one.matches, "match"), seen(one), one.waiting && `${count(one.waiting, "change")} waiting`].filter(Boolean).join(" · "), one.puuid === app.me.puuid))),
  h("p", { className: "quiet small" }, "To add an account, log in to League with it while Pinkpoint runs."));
}

/** Under Settings. An open account would be back right away, so that one stays. */
export function manage(done) {
  const all = app.playing?.accounts || [];
  if (!all.length) return null;
  const remove = async (event, one) => {
    const { target } = event;
    if (!target.dataset.sure) {
      target.dataset.sure = 1;
      target.textContent = "Click again to remove";
      return;
    }
    if (!await api(`accounts/${one.puuid}/remove`, {})) return tell("This account was not removed. Log out of it in League first");
    if (choice === one.puuid) choice = null;
    tell(`${one.name} is removed from this PC`);
    done();
  };
  return panel("Accounts", h("p", { className: "quiet" }, "Every account you log in to with Pinkpoint running is saved here, on this PC only."),
    h("ul", { className: "lines people" }, all.map((one) => h("li", null, picture("profile", one.icon, "face middle"),
      h("div", { className: "grow cut" }, h("b", null, one.name), h("span", { className: "quiet" }, ` #${one.tag}`), h("p", { className: "quiet small" }, `${count(one.matches, "match")} · ${seen(one)}`)),
      isOpen(one) ? h("span", { className: "quiet small" }, "Log out to remove it") : h("button", { id: `remove-${one.puuid}`, className: "button", "aria-label": `Remove ${one.name} and everything saved about it`, onclick: (event) => remove(event, one) }, "Remove")))));
}
