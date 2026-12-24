// One kind of chart: tracks above each other that share a time ruler and a cursor.

import { app, h, say, sideName, clock } from "./core.js";

const [LEFT, RIGHT, GAP, TITLE, RULER] = [52, 12, 12, 20, 24];
let charts = 0;

/** Round steps that give about three lines between the ends. */
function steps(low, high) {
  const rough = (high - low) / 3 || 1;
  const size = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((one) => one * size).find((one) => one >= rough);
  const all = [];
  for (let value = Math.ceil(low / step) * step; value <= high + step / 1000; value += step) all.push(value);
  return all;
}

const path = (points) => points.map(([x, y], index) => `${index ? "L" : "M"}${x.toFixed(1)} ${y.toFixed(1)}`).join("");

/**
 * tracks: [{ title, height, lines: [{ look, values }], split, show(value), marks: [{ at, ours, look }] }]
 * A track has lines or marks. `split` paints above and below zero in two colours.
 * ticks: [[at, text]], read(at): text or elements for the cursor, table: [heads, rows].
 */
export function chart({ last, tracks, ticks, read, story, table, start = last, moved }) {
  const number = ++charts;
  const readout = h("div", { className: "readout" });
  const box = h("div", { className: "chart" });
  const height = tracks.reduce((total, track) => total + track.height + TITLE + GAP, RULER);
  let at = start;
  let draw = () => {};

  const point = (to, spoken) => {
    at = Math.max(0, Math.min(last, to));
    draw();
    const text = read(at);
    readout.replaceChildren(...[text].flat(Infinity).filter(Boolean));
    if (spoken) say(readout.innerText.replaceAll("\n", ", "));
    moved?.(at);
  };

  const paint = (wide) => {
    const x = (value) => LEFT + (wide - LEFT - RIGHT) * (last ? value / last : 0.5);
    const dots = [];
    let top = 0;
    const drawn = tracks.map((track, index) => {
      const [from, to] = [top + TITLE, top + TITLE + track.height];
      top = to + GAP;
      const parts = [h("text", { className: "title", x: LEFT, y: from - 7 }, track.title)];
      if (track.marks) {
        const middle = (from + to) / 2;
        parts.push(h("line", { className: "grid", x1: LEFT, x2: wide - RIGHT, y1: middle, y2: middle }));
        for (const mark of track.marks) {
          const [cx, cy] = [x(mark.at), mark.ours ? middle - 8 : middle + 8];
          const look = `mark ${mark.ours ? "ours" : "theirs"} ${mark.look || ""}`;
          parts.push(mark.ours ? h("circle", { className: look, cx, cy, r: 4 }) : h("path", { className: look, d: `M${cx} ${cy - 5}l5 5l-5 5l-5 -5Z` }));
        }
        return parts;
      }
      const all = track.lines.flatMap((line) => line.values).concat(track.split ? [0] : []);
      const [least, most] = [Math.min(...all), Math.max(...all)];
      const room = (most - least || Math.abs(most) || 1) * 0.06;
      const [low, high] = [track.floor ?? least - room, most + room];
      const y = (value) => to - track.height * (value - low) / (high - low || 1);
      for (const value of steps(low, high)) {
        parts.push(h("line", { className: value === 0 && track.split ? "zero" : "grid", x1: LEFT, x2: wide - RIGHT, y1: y(value), y2: y(value) }),
          h("text", { x: LEFT - 8, y: y(value) + 4, "text-anchor": "end" }, track.show(value)));
      }
      for (const line of track.lines) {
        const shape = path(line.values.map((value, step) => [x(step), y(value)]));
        if (track.split) {
          const area = `${shape}L${x(line.values.length - 1)} ${y(0)}L${x(0)} ${y(0)}Z`;
          for (const [side, start, size] of [["ahead", from, y(0) - from], ["behind", y(0), to - y(0)]]) {
            parts.push(h("clipPath", { id: `${side}-${number}-${index}` }, h("rect", { x: 0, y: start, width: wide, height: Math.max(0, size) })),
              h("path", { className: side, d: area, "clip-path": `url(#${side}-${number}-${index})` }));
          }
        }
        parts.push(h("path", { className: `curve ${line.look}`, d: shape }));
        const dot = h("circle", { className: `dot ${line.look}`, r: 4 });
        dots.push(() => {
          const value = line.values[Math.min(at, line.values.length - 1)];
          dot.setAttribute("cx", x(at));
          dot.setAttribute("cy", y(value));
        });
        parts.push(dot);
      }
      return parts;
    });
    const cross = h("line", { className: "cross", y1: TITLE - 4, y2: height - RULER });
    const svg = h("svg", {
      viewBox: `0 0 ${wide} ${height}`, height, role: "img", tabindex: "0",
      "aria-label": `${story} Use the left and right arrow keys to read each point.`,
      onpointermove: (event) => {
        const to = Math.round((event.clientX - svg.getBoundingClientRect().left - LEFT) / (wide - LEFT - RIGHT) * last);
        if (to !== at) point(to);
      },
      onkeydown: (event) => {
        const to = { ArrowLeft: at - 1, ArrowRight: at + 1, Home: 0, End: last }[event.key];
        if (to === undefined) return;
        event.preventDefault();
        point(to, true);
      },
    }, drawn, ticks.map(([value, text]) => h("text", { x: x(value), y: height - 6, "text-anchor": value === 0 ? "start" : value === last ? "end" : "middle" }, text)), cross);
    draw = () => {
      cross.setAttribute("x1", x(at));
      cross.setAttribute("x2", x(at));
      for (const place of dots) place();
    };
    draw();
    const focused = box.contains(document.activeElement);
    box.replaceChildren(svg);
    if (focused) svg.focus();
  };

  paint(800);
  point(at);
  let before = 0;
  new ResizeObserver(([entry]) => {
    const wide = Math.round(entry.contentRect.width);
    if (wide > 0 && wide !== before) paint(before = wide);
  }).observe(box);
  const [heads, rows] = table;
  return h("figure", null, readout, box, h("details", null, h("summary", null, "Show as table"),
    h("div", { className: "wide" }, h("table", null, h("thead", null, h("tr", null, heads.map((head) => h("th", { scope: "col" }, head)))),
      h("tbody", null, rows.map((row) => h("tr", null, row.map((cell) => h("td", null, cell)))))))));
}

/** Text under the minutes of a match. */
export function minuteTicks(last) {
  const every = last > 30 ? 10 : last > 12 ? 5 : 2;
  return Array.from({ length: Math.floor(last / every) + 1 }, (_, index) => [index * every, index ? `${index * every} min` : "0"]);
}

/* The map. A drawing of our own, so no artwork of Riot is copied. */

const SIDE = 14900;
const flat = (list) => list.map(([x, y]) => `${x},${SIDE - y}`).join(" ");
const LANES = [
  [[1300, 1300], [1100, 11800], [3000, 13700], [13500, 13600]],
  [[1300, 1300], [13600, 13600]],
  [[1300, 1300], [11800, 1200], [13700, 3000], [13600, 13500]],
];

/** Kills on the map. Returns the element and a function that lights up the kills of one minute. */
export function killMap(kills) {
  const marks = kills.filter((kill) => kill.x || kill.y).map((kill) => {
    const [cx, cy] = [kill.x, SIDE - kill.y];
    const look = `mark ${kill.ours ? "ours" : "theirs"}${kill.me ? " you" : ""}`;
    const shape = kill.ours ? h("circle", { className: look, cx, cy, r: 260 }) : h("path", { className: look, d: `M${cx} ${cy - 330}l330 330l-330 330l-330 -330Z` });
    return { kill, shape };
  });
  const map = h("svg", { className: "map", viewBox: `0 0 ${SIDE} ${SIDE}`, role: "img", "aria-label": `Where ${kills.length} kills happened. The times are in the table under the chart.` },
    h("rect", { className: "land", width: SIDE, height: SIDE, rx: 700 }),
    h("polyline", { className: "river", points: flat([[1900, 13000], [5000, 10400], [7450, 7450], [9900, 4400], [13000, 1900]]) }),
    LANES.map((lane) => h("polyline", { className: "lane", points: flat(lane) })),
    h("path", { className: "base", d: `M0 ${SIDE - 4300}A4300 4300 0 0 1 4300 ${SIDE}H700A700 700 0 0 1 0 ${SIDE - 700}Z` }),
    h("path", { className: "base", d: `M${SIDE} 4300A4300 4300 0 0 1 ${SIDE - 4300} 0H${SIDE - 700}A700 700 0 0 1 ${SIDE} 700Z` }),
    h("circle", { className: "pit", cx: 5000, cy: SIDE - 10470, r: 700 }), h("circle", { className: "pit", cx: 9870, cy: SIDE - 4410, r: 700 }),
    marks.map(({ shape }) => shape));
  const light = (minute) => {
    for (const { kill, shape } of marks) shape.classList.toggle("now", Math.floor(kill.at / 60) === minute);
  };
  return [h("div", null, map, h("p", { className: "key small" },
    h("span", { className: "ours" }, `● Kills of ${sideName(true).toLowerCase()}`), h("span", { className: "theirs" }, `◆ Kills of ${sideName(false).toLowerCase()}`),
    h("span", { className: "quiet" }, `Pink edge: ${app.other ? app.other.name : "you"} took part`))), light];
}

export const when = (seconds) => h("time", null, clock(seconds));
