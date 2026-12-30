import { files, percent, size } from "../src/lib/format.js";
import { Rings, prepare } from "../src/lib/rings.js";
import { CAPACITY, EASY, drive, find, nodes, view } from "./drive.js";

const $ = (q, el = document) => el.querySelector(q);
/* Windows can turn animations off. The page follows that, until the visitor asks for them here. */
const reduced = matchMedia("(prefers-reduced-motion: reduce)");
let calm = false;
function motion() {
  calm = reduced.matches && localStorage.motion !== "on";
  document.documentElement.classList.toggle("calm", calm);
}
motion();
reduced.addEventListener("change", motion);

/* On Linux and Mac, their own button comes first */
const system = /Android|iPhone|iPad/.test(navigator.userAgent) ? "" : navigator.userAgent.match(/Linux|Mac/)?.[0];
if (system) {
  const [windows, other] = document.querySelectorAll(".actions .btn");
  windows.classList.remove("main");
  other.classList.add("main");
  other.textContent = `Download for ${system}`;
  windows.before(other);
}

/* The live rings, drawn by the same code as in the app */
const canvas = $(".disk canvas");
const hub = $(".hub");
const rings = new Rings(canvas);
const inBin = new Set(EASY.map((n) => view(n).path));
let top = null; // the open folder
let over = null; // what is under the mouse
let pinned = null; // what a chapter points at
let said = null; // what a chapter writes in the middle
let marked = false; // the easy things are greyed out
let gone = new Set(); // and then taken away
let mouse = null;
let timers = [];

rings.binned = (path) => marked && inBin.has(path);

function middle() {
  const root = rings.cur.root;
  const whole = top === drive;
  let text;
  if (over?.node) text = [size(over.node.size), over.node.name, `${percent(over.node.size / root.size)} of this ${whole ? "drive" : "folder"}`];
  else if (over?.rest) text = [size(over.rest.rest[1]), `${over.rest.rest[0]} small items`, `in ${over.rest.name}`];
  else if (said) text = said;
  else if (whole) text = [size(root.size), "Local disk (C:)", `on a ${size(CAPACITY)} drive`];
  else text = [size(root.size), top.name, files(top.files)];
  [".big", ".name", ".note"].forEach((q, i) => ($(q, hub).textContent = text[i]));
  hub.classList.toggle("deep", !whole && !over && !said);
  hub.disabled = whole;
  hub.setAttribute("aria-label", whole ? `Local disk (C:), ${size(root.size)}` : "Go up one folder");
}
function light() {
  const hit = over ?? pinned;
  if (hit?.node === rings.hover?.node && hit?.rest === rings.hover?.rest && rings.glow === 1) return;
  rings.setHover(hit, !calm);
}
function show(node, first) {
  top = node;
  over = pinned = null;
  rings.show(prepare(view(node, gone)), !calm, first);
  canvas.style.cursor = "";
  middle();
}
function point() {
  const hit = mouse && rings.hit(...mouse);
  if (hit?.node === over?.node && hit?.rest === over?.rest) return;
  over = hit;
  canvas.style.cursor = hit?.node?.dir ? "pointer" : "";
  light();
  middle();
}
rings.settled = point;

canvas.addEventListener("pointermove", (e) => {
  if (e.pointerType === "touch") return;
  mouse = [e.offsetX, e.offsetY];
  point();
});
canvas.addEventListener("pointerleave", () => {
  mouse = null;
  point();
});
/** The visitor takes over from the chapter */
function take(node) {
  stop();
  said = null;
  $(".stage").classList.add("used");
  show(node);
}
canvas.addEventListener("click", (e) => {
  const node = rings.hit(e.offsetX, e.offsetY)?.node;
  if (node?.dir) take(nodes[node.id]);
});
hub.addEventListener("click", () => take(top.up ?? drive));

const box = $(".disk");
new ResizeObserver(() => {
  const side = Math.floor(Math.min(box.clientWidth, box.clientHeight));
  canvas.style.width = canvas.style.height = `${side}px`;
  rings.resize(side);
  box.style.setProperty("--hub", `${2 * rings.hub}px`);
}).observe(box);
Promise.all(["500 14px 'Geist Variable'", "11px 'Geist Mono Variable'"].map((f) => document.fonts.load(f))).then(() => rings.redraw());

/* What the rings show while the text passes by */
const stop = () => {
  timers.forEach(clearTimeout);
  timers = [];
};
const later = (ms, run) => timers.push(setTimeout(run, calm ? 0 : ms));
const sum = size(EASY.reduce((s, n) => s + n.size, 0));
const chapters = {
  drive: () => show(drive),
  inside() {
    const game = find("Starfall Odyssey");
    if (top === drive) show(game.up);
    later(700, () => show(game));
  },
  grew() {
    show(find("alex"));
    later(550, () => {
      const node = find("Holiday 2026");
      pinned = { node: rings.cur.map.get(node.id) };
      said = ["+21.4\u00a0GB", node.name, "in one week"];
      light();
      middle();
    });
  },
  free() {
    const home = find("alex");
    show(home);
    later(800, () => {
      marked = true;
      said = [sum, "Easy to free", `${EASY.length} folders`];
      rings.redraw();
      middle();
    });
    later(2300, () => {
      gone = new Set(EASY);
      said = [sum, "In the Recycle Bin", "You can still undo"];
      show(home);
    });
  },
};
let open = null;
function chapter(name) {
  if (name === open) return;
  open = name;
  stop();
  said = null;
  marked = false;
  gone = new Set();
  document.querySelectorAll(".chapter").forEach((c) => c.classList.toggle("now", c.dataset.chapter === name));
  chapters[name]();
}
$(".play").addEventListener("click", () => {
  localStorage.motion = "on";
  motion();
  show(drive, true);
});
show(drive, true);
open = "drive";
// A chapter counts once it reaches the middle; on small screens the rings cover the upper part
const line = matchMedia("(max-width: 900px)").matches ? "-80% 0px -20% 0px" : "-50% 0px -50% 0px";
const watch = new IntersectionObserver((list) => list.forEach((e) => e.isIntersecting && chapter(e.target.dataset.chapter)), { rootMargin: line });
document.querySelectorAll(".chapter").forEach((c) => watch.observe(c));

/* Screens */
const tabs = [...document.querySelectorAll(".tabs button")];
function pick(tab) {
  for (const t of tabs) {
    t.setAttribute("aria-selected", t === tab);
    t.tabIndex = t === tab ? 0 : -1;
  }
  document.querySelectorAll(".screen img").forEach((i) => {
    i.classList.toggle("on", i.dataset.for === tab.id);
    i.ariaHidden = i.dataset.for !== tab.id;
  });
  $(".screen").setAttribute("aria-labelledby", tab.id);
  $(".under").textContent = tab.dataset.note;
}
tabs.forEach((t, i) => {
  t.addEventListener("click", () => pick(t));
  t.addEventListener("keydown", (e) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    const next = tabs[(i + step + tabs.length) % tabs.length];
    pick(next);
    next.focus();
  });
});
pick(tabs[0]);

/* The race, in real time */
const lanes = [...document.querySelectorAll(".lane")];
let race = 0;
function run() {
  cancelAnimationFrame(race);
  const start = performance.now();
  const step = (now) => {
    let busy = false;
    for (const lane of lanes) {
      const total = +lane.dataset.time;
      const t = Math.min(total, Math.max(0, (now - start) / 1000));
      $("i", lane).textContent = t.toFixed(1);
      $(".lit", lane).style.clipPath = `inset(0 ${100 - (t / total) * 100}% 0 0)`;
      busy ||= t < total;
    }
    if (busy) race = requestAnimationFrame(step);
  };
  race = requestAnimationFrame(step);
}
$(".again").addEventListener("click", run);
new IntersectionObserver((list, me) => list[0].isIntersecting && (me.disconnect(), run()), { threshold: 0.6 }).observe($(".race"));
