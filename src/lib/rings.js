// The ring chart: turns a view from Rust into placed, colored slices and draws them.
// Nothing runs between changes; a frame is only drawn when something moved.
import { animate } from "motion";
import { join } from "./format.js";

const TAU = Math.PI * 2;
/** Radius of each ring edge; the first one is the hub. */
export const EDGE = [0, 0.35, 0.58, 0.745, 0.86, 0.94, 1];

const rgb = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
export const css = (c, a = 1) => `rgb(${c.map(Math.round).join(" ")} / ${a})`;
const linear = (v) => ((v /= 255) <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
/** Black or white, whichever reads better on the color */
const ink = (c) => (linear(c[0]) * 0.2126 + linear(c[1]) * 0.7152 + linear(c[2]) * 0.0722 > 0.179 ? "#0a0a0b" : "#fff");

/** The activity light for the biggest, then metals: silver, blued steel, brass, iron, aged copper, rose copper, bronze */
const PALETTE = ["#ff7a2f", "#d2d4d8", "#66839f", "#bd9c5a", "#7b7d84", "#6a9a8c", "#c08d7c", "#8c6a4f"].map(rgb);
/** Same curve as --ease in app.css */
export const EASE = [0.22, 1, 0.36, 1];
const INK = [10, 10, 11];
const WHITE = [255, 255, 255];
const GREY = [88, 88, 92];
export const DIM = mix(GREY, INK, 0.3);

/** Colors for two scans next to each other */
export const TONES = { more: PALETTE[0], less: [124, 164, 196], same: [74, 74, 78] };

/** Gives every slice its place on the circle and its path. */
function lay(view) {
  const root = view.slice;
  const map = new Map();
  const place = (n, parent, a, b, depth, path) => {
    n.kids ??= [];
    Object.assign(n, { parent, a, b, depth, path });
    map.set(n.id, n);
    let x = a;
    for (const k of n.kids) {
      const w = (b - a) * (k.size / n.size);
      place(k, n, x, x + w, depth + 1, join(path, k.name));
      x += w;
    }
    n.restAt = x;
    n.restEnd = n.size ? x + (b - a) * (n.rest[1] / n.size) : x;
  };
  place(root, null, 0, 1, 0, view.path);
  return { ...view, root, map };
}

/** The same for two scans, colored by how much each thing changed. */
export function prepareChange(view) {
  const laid = lay(view);
  for (const n of laid.map.values()) {
    const by = (n.now - n.was) / Math.max(1, n.now, n.was);
    // A small change can be seen too, but what is new or gone stands out
    n.color = Math.abs(by) < 0.005 ? TONES.same : mix(TONES.same, by > 0 ? TONES.more : TONES.less, 0.3 + 0.7 * Math.sqrt(Math.abs(by)));
    if (n.depth > 1) n.color = mix(n.color, INK, 0.07 * (n.depth - 1));
  }
  return laid;
}

/** The same for a folder, with a color for each big part of it. */
export function prepare(view) {
  const laid = lay(view);
  const { root } = laid;

  // When one folder holds nearly everything, color what is inside that one
  let heart = root;
  while (heart.kids[0]?.kids.length && heart.kids[0].size / heart.size > 0.9) heart = heart.kids[0];
  const paint = (n, base, level, index) => {
    const c = level ? mix(base, INK, Math.min(0.42, 0.09 * level + (index % 2) * 0.09)) : base;
    n.color = n.dir ? c : mix(c, GREY, 0.28);
    n.kids.forEach((k, i) => paint(k, base, level + 1, i));
  };
  for (let n = heart; n; n = n.parent) {
    n.color = PALETTE[0];
    n.kids.forEach((k, i) => {
      if (n === heart) paint(k, PALETTE[i % PALETTE.length], 0, i);
      else if (k !== heart && !k.color) paint(k, DIM, 0, i);
    });
  }
  return { ...laid, heart };
}

const under = (n, top) => {
  for (; n; n = n.parent) if (n === top) return true;
  return false;
};

export class Rings {
  constructor(canvas) {
    this.canvas = canvas;
    this.g = canvas.getContext("2d");
    this.cur = null;
    this.hover = null;
    this.glow = 0; // how far the hover highlight has faded in
    this.hub = 0; // radius covered by the glass in the middle
    this.light = document.createElement("canvas"); // the light over all rings, drawn once per size
    this.under = document.createElement("canvas"); // what the glass in the middle bends
    this.sweep = 1;
    this.t = 1; // progress of the running transition
    this.from = null;
    this.binned = () => false;
    this.settled = () => {};
    this.moving = null;
  }

  destroy() {
    this.moving?.stop();
    this.fading?.stop();
    cancelAnimationFrame(this.frame);
  }

  resize(side) {
    this.w = this.h = side;
    this.r = side / 2 - 28;
    // Slightly larger than the hole, so the glass bends the inner ring
    this.hub = Math.round(this.r * EDGE[1] + 17);
    this.canvas.width = this.canvas.height = Math.round(side * devicePixelRatio);
    this.shade();
    // At once: a new size empties the canvas, and waiting a frame would flicker
    this.draw();
  }

  /** Shows a prepared view, moving there from the previous one when `move` is set. */
  show(next, move, reveal) {
    const old = this.cur;
    this.moving?.stop();
    this.cur = next;
    this.hover = null;
    this.glow = 0;
    this.sweep = 1;
    this.t = 1;
    this.from = null;
    if (move && reveal) {
      this.sweep = 0;
      this.moving = animate(0, 1, { duration: 0.5, ease: EASE, onUpdate: (v) => ((this.sweep = v), this.redraw()), onComplete: () => this.settled() });
    } else if (move && old && old !== next) {
      const into = old.map.get(next.root.id);
      const outOf = next.map.get(old.root.id);
      this.from = { old, into: into?.depth ? into : null, outOf: outOf?.depth ? outOf : null };
      this.t = 0;
      this.moving = animate(0, 1, {
        duration: 0.4,
        ease: EASE,
        onUpdate: (v) => ((this.t = v), this.redraw()),
        onComplete: () => ((this.t = 1), (this.from = null), this.redraw(), this.settled()),
      });
    }
    this.redraw();
  }

  setHover(hit, move) {
    this.hover = hit ?? this.hover;
    this.fading?.stop();
    const to = hit ? 1 : 0;
    const set = (v) => {
      this.glow = v;
      if (!v) this.hover = null;
      this.redraw();
    };
    if (move) this.fading = animate(this.glow, to, { duration: 0.14, ease: EASE, onUpdate: set });
    else set(to);
  }

  redraw() {
    this.frame ||= requestAnimationFrame(() => {
      this.frame = 0;
      this.draw();
    });
  }

  edge(x) {
    x = Math.max(0, Math.min(6, x));
    const i = Math.min(5, x | 0);
    return this.r * (EDGE[i] + (EDGE[i + 1] - EDGE[i]) * (x - i));
  }

  sector(a0, a1, r0, r1, fill, round) {
    const g = this.g;
    if (r1 - r0 < 0.6) return;
    g.fillStyle = g.strokeStyle = fill;
    g.beginPath();
    if (a1 - a0 > TAU - 0.0001) {
      g.arc(0, 0, r1, 0, TAU);
      g.arc(0, 0, r0, TAU, 0, true);
      g.fill();
      return;
    }
    const len = (a1 - a0) * r0;
    const gap = Math.min(3.5, len * 0.35);
    const c = Math.max(0, Math.min(round, (len - gap) * 0.45, (r1 - r0) / 2 - 0.5));
    const i = r0 + c;
    const o = r1 - c;
    const e = gap / 2 + c;
    g.arc(0, 0, o, a0 + e / o, a1 - e / o);
    g.arc(0, 0, i, Math.max(a0 + e / i, a1 - e / i), Math.min(a0 + e / i, a1 - e / i), true);
    g.closePath();
    g.fill();
    if (c > 0.3) {
      g.lineWidth = 2 * c;
      g.stroke();
    }
  }

  /** Writes a name on its slice: in the middle, or further along where it fits. */
  label([text, a0, a1, r0, r1, fill, alpha]) {
    const g = this.g;
    const r = (r0 + r1) / 2;
    for (const size of [14, 12]) {
      g.font = `500 ${size}px "Geist Variable", "Segoe UI", sans-serif`;
      const w = g.measureText(text).width / 2 + 4;
      const h = size / 2 + 1;
      for (const along of [0.5, 0.35, 0.65, 0.2, 0.8, 0.1, 0.9]) {
        const m = a0 + (a1 - a0) * along;
        const x = Math.cos(m) * r;
        const y = Math.sin(m) * r;
        const fits = [[-w, -h], [w, -h], [-w, h], [w, h], [0, -h], [0, h]].every(([dx, dy]) => {
          const q = Math.hypot(x + dx, y + dy);
          const d = Math.atan2(y + dy, x + dx) - m;
          const turn = Math.atan2(Math.sin(d), Math.cos(d));
          return q > r0 + 2 && q < r1 - 2 && m + turn > a0 + 0.01 && m + turn < a1 - 0.01;
        });
        if (!fits) continue;
        g.globalAlpha = alpha;
        g.fillStyle = fill;
        g.fillText(text, x, y + 1);
        g.globalAlpha = 1;
        return;
      }
    }
  }
  draw() {
    const { g, cur, w, h, t, from } = this;
    if (!w || !cur) return;
    g.setTransform(devicePixelRatio, 0, 0, devicePixelRatio, 0, 0);
    g.clearRect(0, 0, w, h);
    g.translate(w / 2, h / 2);
    g.lineJoin = "round";
    g.textAlign = "center";
    g.textBaseline = "middle";

    // The camera: which part of the circle is spread out, and which ring is the hub.
    // Going in, the old view is the world; going out, the new one is.
    let cam = { a: 0, b: 1, d: 0 };
    const target = from?.into ?? from?.outOf;
    if (target) {
      const k = from.into ? t : 1 - t;
      cam = { a: target.a * k, b: 1 + (target.b - 1) * k, d: target.depth * k };
    }
    const spread = TAU / Math.max(1e-9, cam.b - cam.a);
    const limit = TAU * this.sweep;
    const angle = (x) => Math.min(limit, Math.max(0, (x - cam.a) * spread)) - Math.PI / 2;
    const texts = [];
    const hov = this.hover?.node;
    const rest = this.hover?.rest;

    const walk = (n, map, skip, color, warm) => {
      if (n === skip) return;
      const ring = map.d + n.depth - cam.d;
      if (ring >= 5.98) return;
      const a0 = angle(map.a + map.w * n.a0);
      const a1 = angle(map.a + map.w * n.b0);
      if (a1 - a0 < 0.002) return;
      const start = warm ? (warm.get(n.id)?.color ?? color) : n.color;
      if (ring > 0.02) {
        let c = warm ? mix(start, n.color, t) : n.color;
        let alpha = Math.min(1, ring) * Math.min(1, (6 - ring) * 1.4);
        const r0 = this.edge(ring);
        let r1 = this.edge(ring + 1) - (ring > 4 ? 1 : 2.5);
        if (hov) {
          if (hov === n) {
            c = mix(c, WHITE, 0.24 * this.glow);
            r1 += 3 * this.glow;
          } else if (!under(n, hov) && !under(hov, n)) alpha *= 1 - 0.4 * this.glow;
        }
        if (this.binned(n.path)) {
          c = mix(c, GREY, 0.8);
          alpha *= 0.55;
        }
        this.sector(a0, a1, r0, r1, css(mix(INK, c, alpha)), ring < 2 ? 9 : ring < 3 ? 6 : 3);
        if (ring < 2.5 && t > 0.6 && (a1 - a0) * r0 > 26) texts.push([n.name, a0, a1, Math.max(r0, this.hub), r1, ink(c), alpha]);
      }
      if (ring >= 4.98) return;
      for (const k of n.kids) walk(k, map, skip, start, warm);
      const x = angle(map.a + map.w * n.restAt);
      const y = angle(map.a + map.w * n.restEnd);
      if (y - x > 0.012 && ring > -0.98) {
        const c = rest === n ? [112, 112, 117] : [46, 46, 49];
        this.sector(x, y, this.edge(ring + 1), this.edge(ring + 2) - 3, css(mix(INK, c, Math.min(1, ring + 1))), 3);
      }
    };

    // Slices that stay slide from where they were (after a delete)
    const still = from && !target && from.old.root.id === cur.root.id;
    const settle = (view) => {
      for (const n of view.map.values()) {
        const o = still ? from.old.map.get(n.id) : null;
        n.a0 = o ? o.a + (n.a - o.a) * t : n.a;
        n.b0 = o ? o.b + (n.b - o.b) * t : n.b;
      }
    };
    settle(cur);
    const whole = { a: 0, w: 1, d: 0 };
    if (from?.into) {
      settle(from.old);
      const i = from.into;
      walk(from.old.root, whole, i, null, null);
      walk(cur.root, { a: i.a, w: i.b - i.a, d: i.depth }, null, i.color, from.old.map);
    } else walk(cur.root, whole, null, cur.root.color, from ? from.old.map : null);

    this.shine(g, cam.d % 1);
    this.lens(g);
    texts.forEach((x) => this.label(x));
    this.scale(g);
  }

  /** The measuring scale: one mark for every percent of the open folder. What is hovered lights up its part. */
  scale(g) {
    const r = this.r;
    const n = this.hover?.node;
    const rest = this.hover?.rest;
    const [a, b] = n ? [n.a, n.b] : rest ? [rest.restAt, rest.restEnd] : [2, 2];
    const mark = (i) => {
      const at = (i / 100) * TAU - Math.PI / 2;
      const end = r + (i % 5 ? 12 : 16);
      g.moveTo(Math.cos(at) * (r + 9), Math.sin(at) * (r + 9));
      g.lineTo(Math.cos(at) * end, Math.sin(at) * end);
    };
    const marks = [...Array(100).keys()].filter((i) => i % 25);
    g.lineWidth = 1;
    g.strokeStyle = "rgb(237 237 237 / 0.3)";
    g.beginPath();
    marks.forEach(mark);
    g.stroke();
    if (a < 2) {
      g.strokeStyle = `rgb(237 237 237 / ${0.9 * this.glow})`;
      g.beginPath();
      marks.filter((i) => i / 100 >= a && i / 100 <= b).forEach(mark);
      g.stroke();
      g.lineWidth = 1.5;
      g.beginPath();
      g.arc(0, 0, r + 6, a * TAU - Math.PI / 2, b * TAU - Math.PI / 2);
      g.stroke();
    }
    g.font = '400 11px "Geist Mono Variable", Consolas, monospace';
    g.fillStyle = "#909096";
    [["0", 0, -1], ["25", 1, 0], ["50", 0, 1], ["75", -1, 0]].forEach(([text, x, y]) => g.fillText(text, x * (r + 17), y * (r + 15) + 1));
  }

  /** The light itself never changes, so it is worked out once per size. */
  shade() {
    const r = this.r + 6;
    const n = (this.light.width = this.light.height = Math.round(2 * r * devicePixelRatio));
    const g = this.light.getContext("2d");
    const light = g.createConicGradient(-0.75 * Math.PI, n / 2, n / 2);
    [[0, 0.3], [0.09, 0.06], [0.2, -0.16], [0.36, -0.06], [0.5, 0.18], [0.6, 0.02], [0.76, -0.2], [0.91, 0.04], [1, 0.3]].forEach(([at, v]) =>
      light.addColorStop(at, v > 0 ? `rgb(255 255 255 / ${v})` : `rgb(0 0 0 / ${-v})`),
    );
    g.fillStyle = light;
    g.fillRect(0, 0, n, n);
  }

  /** The rounded edge of the glass in the middle: what is under it is drawn again, pulled outwards more and more. */
  lens(g) {
    const R = this.hub;
    const n = Math.ceil(2 * R * devicePixelRatio);
    const half = n / 2 / devicePixelRatio;
    if (this.under.width !== n) this.under.width = this.under.height = n;
    const u = this.under.getContext("2d");
    u.globalCompositeOperation = "copy";
    const at = Math.round((this.canvas.width - n) / 2);
    u.drawImage(this.canvas, at, at, n, n, 0, 0, n, n);
    // Without gaps, so every step fully covers the one before and leaves no line
    u.globalCompositeOperation = "destination-over";
    u.fillStyle = "#0b0b0c";
    u.fillRect(0, 0, n, n);
    for (let out = R; out > R - 14; out -= 2) {
      const k = 1 - (R - out + 1) / 24;
      const zoom = (out - 1) / (out - 1 - 12 * (1 - Math.sqrt(1 - k * k)));
      g.save();
      g.beginPath();
      g.arc(0, 0, out, 0, TAU);
      g.arc(0, 0, out - 4, TAU, 0, true);
      g.clip();
      g.drawImage(this.under, -half * zoom, -half * zoom, 2 * half * zoom, 2 * half * zoom);
      g.restore();
    }
  }

  /** Light that fans out over turned metal, and a bright rim on every ring. It stays put while the rings move. */
  shine(g, shift) {
    const r = this.r + 6;
    g.globalCompositeOperation = "source-atop";
    g.drawImage(this.light, -r, -r, 2 * r, 2 * r);
    const rim = g.createLinearGradient(-r * 0.7, -r * 0.8, r * 0.6, r * 0.85);
    rim.addColorStop(0, "rgb(255 255 255 / 0.45)");
    rim.addColorStop(0.45, "rgb(255 255 255 / 0.06)");
    rim.addColorStop(1, "rgb(255 255 255 / 0.28)");
    g.strokeStyle = rim;
    g.lineWidth = 1;
    for (let i = 1; i < 7; i++) {
      const at = i + 1 - shift; // the edges move while zooming
      if (at > 6 || at < 1.2) continue;
      g.beginPath();
      g.arc(0, 0, this.edge(at) - (at > 5 ? 1.7 : 3.2), 0, TAU);
      g.stroke();
    }
    // Empty rings, behind everything
    g.globalCompositeOperation = "destination-over";
    g.strokeStyle = "rgb(255 255 255 / 0.028)";
    for (let i = 1; i < 6; i++) {
      g.beginPath();
      g.arc(0, 0, (this.edge(i) + this.edge(i + 1)) / 2, 0, TAU);
      g.lineWidth = this.edge(i + 1) - this.edge(i) - 3;
      g.stroke();
    }
    g.globalCompositeOperation = "source-over";
  }

  /** What is under the pointer: `{ node }`, `{ rest }` or null. */
  hit(x, y) {
    // Shortly before it has settled everything is close enough to its place
    if (!this.cur || this.t < 0.7) return null;
    const dx = x - this.w / 2;
    const dy = y - this.h / 2;
    const r = Math.hypot(dx, dy);
    if (r < this.edge(1) || r > this.r) return null;
    let ring = 1;
    while (r > this.edge(ring + 1)) ring++;
    const p = (((Math.atan2(dy, dx) + Math.PI / 2 + TAU) % TAU) / TAU);
    let n = this.cur.root;
    for (let i = 0; i < ring; i++) {
      const k = n.kids.find((k) => p >= k.a && p < k.b);
      if (!k) return i === ring - 1 && p >= n.restAt && p < n.restEnd ? { rest: n } : null;
      n = k;
    }
    return { node: n };
  }
}
