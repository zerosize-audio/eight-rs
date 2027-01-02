// The drawings of the user guide. The sound ones follow the engine in vendor/FSVR/src: the numbers
// here are those of fs1r/cal.h, tonegen/operator.h and tonegen/envelope.h.
"use strict";

const clamp = (v, lo = 0, hi = 1) => Math.min(hi, Math.max(lo, v));
const H = 300, TOP = 34, BASE = 264, LEFT = 20;
// A view that is alone is twice as wide, but not on a phone.
const narrow = matchMedia("(max-width: 600px)");
const alone = () => (narrow.matches ? 400 : 800);
const path = pts => "M" + pts.map(([x, y]) => `${x.toFixed(1)} ${y.toFixed(1)}`).join("L");
const text = (x, y, s, anchor = "start") => `<text x="${x}" y="${y}" text-anchor="${anchor}">${s}</text>`;
const line = (x1, y1, x2, y2, c = "g") => `<path class="${c}" d="M${x1} ${y1}L${x2} ${y2}"/>`;
const wave = pts => `<path class="wave" d="${path(pts)}"/>`;
const number = v => String(v);
const noteName = n => ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"][n % 12] + (Math.floor(n / 12) - 1);
const hertz = hz => (hz >= 1000 ? `${(hz / 1000).toFixed(2)} kHz` : `${hz.toFixed(0)} Hz`);
const seconds = s => (s < 1 ? `${(s * 1000).toFixed(0)} ms` : `${s.toFixed(s < 10 ? 1 : 0)} s`);

// A level of 0 to 99 in steps of 0.75 dB below full, as on a DX7. Below 20 they grow.
const steps = level => (level >= 20 ? 99 - level : Math.round(79 + (20 - level) * 2.4));
const gainOf = level => 10 ** ((-steps(level) * 2 * 0.376287) / 20);

/** The level in dB of each bin of `x`, whose length is a power of two. A sine at full level is 0. */
function spectrum(x) {
  const n = x.length, re = new Float64Array(n), im = new Float64Array(n);
  for (let i = 0, j = 0; i < n; i++) {
    re[j] = (x[i] * (1 - Math.cos((2 * Math.PI * i) / n)) * 2) / n;
    let bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j |= bit;
  }
  for (let len = 2; len <= n; len *= 2) {
    for (let k = 0; k < len / 2; k++) {
      const c = Math.cos((-2 * Math.PI * k) / len), s = Math.sin((-2 * Math.PI * k) / len);
      for (let a = k; a < n; a += len) {
        const b = a + len / 2, r = re[b] * c - im[b] * s, i = re[b] * s + im[b] * c;
        re[b] = re[a] - r; im[b] = im[a] - i;
        re[a] += r; im[a] += i;
      }
    }
  }
  return Array.from({ length: n / 2 }, (_, k) => 10 * Math.log10(re[k] ** 2 + im[k] ** 2 + 1e-12));
}
const levelY = db => BASE - clamp((db + 60) / 60) * (BASE - TOP);
const levels = right => [0, -20, -40].map(db => line(LEFT, levelY(db), right, levelY(db)) + text(right, levelY(db) + 13, `${db} dB`, "end")).join("");

/** One form of the operator without a modulator, as op_sample plays it. */
function operator(form, note, coarse, fine, bandwidth, skirt, count) {
  const SR = 48000, f0 = 440 * 2 ** ((note - 69) / 12);
  const window = (x, one) => {
    const s = Math.sin(Math.PI * x);
    return s <= 0 ? 0 : s ** (one && x > 0.5 ? 2 : 2 * 2 ** skirt);
  };
  const turn = x => x - Math.floor(x), sin = x => Math.sin(2 * Math.PI * x);
  const out = new Float64Array(count);
  if (form === 7) {
    const fc = centre(coarse, fine), periods = Math.min(2, f0 / (3.1 * 2 ** (bandwidth / 8)));
    for (let i = 0; i < count; i++) {
      // The grain of this period, and the end of the one before it.
      const t = (i * f0) / SR, k = Math.floor(t);
      for (const start of [k, k - 1]) {
        const x = (t - start) / periods;
        if (x < 1) out[i] += window(x, true) * sin(((t - start) / f0) * fc);
      }
    }
    return out;
  }
  const one = form === 1 || form === 3 || form === 5;
  let mean = 0;
  for (let i = 0; i < 256; i++) mean += window(i / 256, one) / 256;
  for (let i = 0; i < count; i++) {
    const p = turn((i * f0) / SR);
    if (form === 0) out[i] = sin(p);
    else if (form <= 2) out[i] = 1.04 * (window(p, one) - mean);
    else if (form <= 4) out[i] = 1.04 * window(turn(2 * p), one) * sin(p);
    else out[i] = 1.04 * window(p, one) * sin((bandwidth + 1) * p);
  }
  return out;
}
const centre = (coarse, fine) => 440 * 2 ** ((8 * (coarse * 128 + fine) + 0x28ed - 26861) / 1024);
const FORMS = ["SINE", "ALL 1", "ALL 2", "ODD 1", "ODD 2", "RES 1", "RES 2", "FORMANT"];
const FILTERS = ["LPF 24", "LPF 18", "LPF 12", "HPF", "BPF", "NOTCH"];

// Each: its sliders as [name, lowest, highest, at first, text], its views, and what they show.
const TOYS = {
  fm: {
    sliders: [["COARSE", 0, 15, 1, number], ["FINE", 0, 99, 0, number], ["OUT LVL", 0, 99, 82, number], ["FB", 0, 7, 0, number]],
    views: ["The sine you hear, bent by the other", "Its overtones"],
    draw([coarse, fine, level, feedback]) {
      const PERIOD = 256, n = 8192, INDEX = 3.369;
      const ratio = (coarse || 0.5) * (1 + fine / 100), gain = gainOf(level);
      const back = feedback ? 0.53 * 2 ** (feedback - 7) : 0;
      const out = new Float64Array(n);
      let last = 0, before = 0;
      for (let i = 0; i < n; i++) {
        const t = i / PERIOD;
        const m = gain * Math.sin(2 * Math.PI * (t * ratio + INDEX * back * (last + before) / 2));
        before = last; last = m;
        out[i] = Math.sin(2 * Math.PI * (t + INDEX * m));
      }
      const mid = (TOP + BASE) / 2, pts = [];
      for (let i = 0; i <= 2 * PERIOD; i++) pts.push([LEFT + (360 * i) / (2 * PERIOD), mid - 95 * out[i + 2048]]);
      const db = spectrum(out), bins = n / PERIOD, top = [];
      for (let k = 8; k <= 16.5 * bins; k++) top.push([LEFT + (360 * k) / (16.5 * bins), levelY(db[k])]);
      let names = "";
      for (const k of [1, 4, 8, 12, 16]) names += text(LEFT + (360 * k) / 16.5, H - 14, k, "middle");
      return [
        line(LEFT, mid, 380, mid) + wave(pts) + text(LEFT, H - 14, "two periods"),
        levels(380) + `<path class="area" d="${path([[top[0][0], BASE], ...top, [380, BASE]])}Z"/>` + wave(top) + names,
      ];
    },
  },
  form: {
    sliders: [["SPECTRAL FORM", 0, 7, 7, v => FORMS[v]], ["NOTE", 36, 84, 48, noteName], ["COARSE", 14, 20, 17, number], ["FINE", 0, 127, 20, number],
      ["BW / RES", 0, 99, 40, number], ["SKIRT", 0, 7, 0, number]],
    views: ["Its wave, 20 ms of it", "Its overtones"],
    draw([form, note, coarse, fine, bandwidth, skirt]) {
      const out = operator(form, note, coarse, fine, bandwidth, skirt, 8192);
      const mid = (TOP + BASE) / 2, pts = [];
      let peak = 0.05;
      for (const v of out) peak = Math.max(peak, Math.abs(v));
      for (let i = 0; i <= 960; i++) pts.push([LEFT + (360 * i) / 960, mid - (95 * out[i + 4096]) / peak]);
      const db = spectrum(out), x = hz => LEFT + (360 * Math.log(hz / 50)) / Math.log(320), top = [];
      const loudest = Math.max(...db);
      for (let k = 9; k <= 2730; k++) top.push([x((k * 48000) / 8192), levelY(db[k] - loudest)]);
      const marks = [[100, "100"], [1000, "1 kHz"], [10000, "10 kHz"]].map(([hz, name]) => line(x(hz), TOP, x(hz), BASE) + text(x(hz), H - 14, name, "middle")).join("");
      const at = x(clamp(centre(coarse, fine), 50, 16000));
      const peakLine = form === 7 ? line(at, TOP, at, BASE, "thin") + text(at > 250 ? at - 6 : at + 6, TOP + 10, hertz(centre(coarse, fine)), at > 250 ? "end" : "start") : "";
      return [
        line(LEFT, mid, 380, mid) + wave(pts),
        marks + `<path class="area" d="${path([[top[0][0], BASE], ...top, [380, BASE]])}Z"/>` + wave(top) + peakLine,
      ];
    },
  },
  envelope: {
    sliders: [["ATK T1", 0, 99, 30, number], ["DEC T2", 0, 99, 42, number], ["DEC T3", 0, 99, 50, number], ["REL T4", 0, 99, 44, number],
      ["LVL L2", 0, 99, 84, number], ["SUS L3", 0, 99, 66, number]],
    views: ["Loudness over time"],
    draw([t1, t2, t3, t4, l2, l3]) {
      const FLOOR = -96, RISE = 0.0625, OVER = 3.9;
      const dbOf = level => { const a = steps(level) >> 1; return a >= 63 ? FLOOR : -1.5 * a; };
      const traverse = time => { const q = ((99 - time) * 0xa4) >> 8; return 2 ** (26 - (q >> 2)) / (4 + (q & 3)) / 48000; };
      const pts = [[0, FLOOR]], turns = [];
      let t = 0, now = FLOOR;
      const go = (level, time) => {
        const target = dbOf(level), secs = traverse(time);
        if (target > now) {
          now = Math.max(now, Math.min(target, -54.5));
          const tau = secs * RISE, from = now, took = tau * Math.log((OVER - from) / (OVER - target));
          for (let i = 0; i <= 40; i++) pts.push([t + (took * i) / 40, OVER - (OVER - from) * Math.exp(-(took * i) / 40 / tau)]);
          t += took;
        } else {
          t += ((now - target) / 96) * secs;
          pts.push([t, target]);
        }
        now = target;
        turns.push([t, now]);
      };
      go(99, t1); go(l2, t2); go(l3, t3);
      const up = t * 1.35 + 0.02;
      pts.push([up, now]);
      t = up;
      go(0, t4);
      const right = alone() - 20, end = t * 1.04, x = s => LEFT + ((right - LEFT) * s) / end, y = db => BASE - ((db - FLOOR) / -FLOOR) * (BASE - TOP - 14);
      const dots = turns.map(([s, db], i) => `<circle class="dot" cx="${x(s).toFixed(1)}" cy="${y(db).toFixed(1)}" r="4"/>` + (i < 3 ? text(x(s) + 7, y(db) - 7, `L${i + 1}`) : "")).join("");
      const shown = pts.map(([s, db]) => [x(s), y(db)]);
      return [line(LEFT, BASE, right, BASE) + line(x(up), TOP, x(up), BASE, "thin") + text(x(up) + 6, TOP + 8, "key up")
        + `<path class="area" d="${path(shown)}Z"/>` + wave(shown) + dots + text(LEFT, H - 14, "key down") + text(right, H - 14, seconds(end), "end")];
    },
  },
  sequence: {
    sliders: [["MODE", 0, 1, 1, v => ["ONE-SHOT", "LOOP"][v]], ["SPEED %", 100, 5000, 1000, number], ["START", 0, 511, 0, number],
      ["LOOP ST", 0, 511, 160, number], ["LOOP EN", 0, 511, 320, number], ["KEY HELD", 0, 1600, 1100, v => `${v}`]],
    views: ["Which of the 512 steps you hear"],
    draw([mode, speed, start, from, to, held]) {
      const right = alone() - 20, LAST = 511, SPAN = 2000, lo = Math.min(from, to), hi = Math.max(from, to);
      let dir = to >= from ? 1 : -1, at = dir > 0 ? start : LAST - start, run = true;
      const x = t => LEFT + ((right - LEFT) * t) / SPAN, y = s => BASE - (s / LAST) * (BASE - TOP), pts = [[x(0), y(at)]];
      const rate = speed / 1000;
      for (let n = 1; n <= SPAN * rate; n++) {
        const t = n / rate;
        if (run) {
          at += dir;
          if (mode) {
            if (at >= hi) { at = hi; dir = -1; } else if (at <= lo) { at = lo; dir = 1; }
          } else if (t < held) {
            if (dir > 0 && at > hi) { at = lo; run = lo !== hi; } else if (dir < 0 && at < lo) { at = hi; run = lo !== hi; }
          } else if (at >= LAST || at <= 0) { at = clamp(at, 0, LAST); run = false; }
        }
        pts.push([x(t), y(at)]);
      }
      return [`<path class="area" d="M${LEFT} ${y(hi).toFixed(1)}H${right}V${y(lo).toFixed(1)}H${LEFT}Z"/>` + line(LEFT, BASE, right, BASE)
        + line(x(held), TOP, x(held), BASE, "thin") + text(x(held) + 6, TOP + 8, "key up") + wave(pts)
        + text(LEFT, H - 14, "key down") + text(right, H - 14, "time", "end")];
    },
  },
  filter: {
    sliders: [["TYPE", 0, 5, 0, v => FILTERS[v]], ["CUTOFF", 0, 127, 76, number], ["RESO", 0, 116, 70, number]],
    views: ["What the filter lets through"],
    draw([type, cutoff, reso]) {
      const right = alone() - 20, fc = 20 * 1000 ** (cutoff / 127), q = 0.707 + (Math.max(reso - 16, 0) / 100) ** 2 * 8.5;
      const y = db => BASE - clamp((db + 36) / 52) * (BASE - TOP), pts = [];
      for (let i = 0; i <= 380; i++) {
        const r = (20 * 1000 ** (i / 380)) / fc, r2 = r * r, d = Math.hypot(1 - r2, r / q);
        const gain = [1 / d / Math.sqrt(1 + r2), 1 / d / Math.sqrt(1 + 0.7 * r), 1 / d, r2 / d, r / Math.max(q, 0.9) / d, Math.abs(1 - r2) / d][type];
        pts.push([LEFT + ((right - LEFT) * i) / 380, y(20 * Math.log10(Math.max(gain, 1e-4)))]);
      }
      const marks = [[20, "20 Hz"], [200, "200"], [2000, "2 kHz"], [20000, "20 kHz"]].map(([hz, name], i) => {
        const x = LEFT + ((right - LEFT) * i) / 3;
        return line(x, TOP, x, BASE) + text(x, H - 14, name, ["start", "middle", "middle", "end"][i]);
      }).join("");
      return [marks + line(LEFT, y(0), right, y(0)) + text(right, y(0) - 6, "0 dB", "end")
        + `<path class="area" d="${path([[LEFT, BASE], ...pts, [right, BASE]])}Z"/>` + wave(pts)];
    },
  },
};

function toy(root, spec) {
  const at = spec.sliders.map(s => s[3]);
  const width = () => (spec.views.length === 1 ? alone() : 400);
  root.innerHTML = `<div class="views">${spec.views.map(name => `<div class="view"><svg viewBox="0 0 ${width()} ${H}" role="img" aria-label="${name}">${text(LEFT, 20, name)}<g></g></svg></div>`).join("")}</div>
    <div class="read" style="--n:${at.length}">${spec.sliders.map(([name, lo, hi, v]) => `<label><span>${name}</span><output></output><input type="range" min="${lo}" max="${hi}" value="${v}" aria-label="${name}"></label>`).join("")}</div>`;
  const pictures = root.querySelectorAll("g"), outputs = root.querySelectorAll("output"), inputs = root.querySelectorAll("input");
  const show = () => {
    at.forEach((v, k) => {
      const said = spec.sliders[k][4](v);
      outputs[k].textContent = said;
      inputs[k].setAttribute("aria-valuetext", said);
    });
    spec.draw(at).forEach((svg, k) => { pictures[k].innerHTML = svg; });
  };
  inputs.forEach((input, k) => input.addEventListener("input", () => { at[k] = +input.value; show(); }));
  narrow.addEventListener("change", () => {
    for (const svg of root.querySelectorAll("svg")) svg.setAttribute("viewBox", `0 0 ${width()} ${H}`);
    show();
  });
  show();
}
for (const root of document.querySelectorAll(".toy")) toy(root, TOYS[root.dataset.toy]);

// The algorithms, laid out as on the OPS page: carriers at the bottom, on the line to the output.
for (const svg of document.querySelectorAll("svg[data-alg]")) {
  const carriers = svg.dataset.carriers, edges = svg.dataset.edges.split(" ").filter(Boolean);
  const depth = Array(9).fill(0);
  for (let i = 0; i < 8; i++) for (const [a, b] of edges) if (a !== b) depth[a] = Math.max(depth[a], depth[b] + 1);
  const deepest = Math.max(...depth, 1), rows = Array.from({ length: deepest + 1 }, () => []);
  for (let op = 1; op <= 8; op++) rows[depth[op]].push(op);
  const place = {};
  rows.forEach((ops, d) => ops.forEach((op, i) => { place[op] = [(200 * (i + 0.5)) / ops.length, 196 - (d * 172) / deepest]; }));
  let out = '<path class="out" d="M8 220H192"/>';
  for (const [a, b] of edges) {
    const [x, y] = place[a], [u, v] = place[b];
    out += a === b ? `<path d="M${x + 4} ${y - 10}c4 -16 20 -8 7 4"/>` : `<path d="M${x} ${y}L${u} ${v}"/>`;
  }
  for (const op of carriers) out += `<path class="out" d="M${place[op][0]} ${place[op][1]}V220"/>`;
  for (let op = 1; op <= 8; op++) out += `<circle class="${carriers.includes(op) ? "out" : ""}" cx="${place[op][0]}" cy="${place[op][1]}" r="11"/><text x="${place[op][0]}" y="${place[op][1] + 5}">${op}</text>`;
  svg.innerHTML = out;
}

// A number on the drawing and its line in the legend light up together.
for (const a of document.querySelectorAll(".front a")) {
  const own = document.querySelector(a.getAttribute("href"));
  for (const el of [a, own]) {
    el.addEventListener("pointerenter", () => [a, own].forEach(x => x.classList.add("hot")));
    el.addEventListener("pointerleave", () => [a, own].forEach(x => x.classList.remove("hot")));
  }
}

// The index follows the page.
const links = new Map([...document.querySelectorAll(".index a")].map(a => [a.getAttribute("href").slice(1), a]));
const parts = [...links.keys()].map(id => document.getElementById(id));
let here = null;
const follow = () => {
  const end = innerHeight + scrollY >= document.documentElement.scrollHeight - 4;
  const now = end ? parts.at(-1) : parts.findLast(p => p.getBoundingClientRect().top < 160);
  const a = now ? links.get(now.id) : null;
  if (a === here) return;
  here?.classList.remove("here");
  here = a;
  if (!a) return;
  a.classList.add("here");
  const list = a.parentElement;
  if (list.scrollWidth > list.clientWidth) list.scrollLeft = a.offsetLeft - 20;
};
addEventListener("scroll", follow, { passive: true });
follow();
