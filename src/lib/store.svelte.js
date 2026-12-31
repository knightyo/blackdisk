import { Channel, invoke } from "@tauri-apps/api/core";
import { folderOf, inside, last, size } from "./format.js";
import { BIN, OS, SYSTEM } from "./os.js";
import { prepare, prepareChange } from "./rings.js";

const system = matchMedia("(prefers-reduced-motion: reduce)");

class Store {
  view = $state("home");
  drives = $state.raw([]);
  admin = $state(true);
  /** What was scanned: `{ path, label, used }` */
  source = $state.raw(null);
  scanning = $state.raw(null);
  /** The folder on screen, prepared for drawing */
  cur = $state.raw(null);
  /** The next view should sweep in, right after a scan */
  fresh = false;
  ticket = 0;
  basket = $state.raw([]);
  busy = $state(false);
  /** The question on screen: "delete", "empty" or nothing */
  confirming = $state(null);
  /** What is in the Recycle Bin: `{ items, bytes }`, or `closed` when a Mac keeps us out */
  bin = $state.raw({ items: 0, bytes: 0, closed: false });
  toast = $state.raw(null);
  /** Number of a newer version, when there is one */
  update = $state(null);
  menu = $state.raw(null);
  drag = $state.raw(null);
  kind = $state(null);
  /** What is searched for in the biggest files */
  query = $state("");
  /** How many months the biggest files should be untouched, 0 for all of them */
  months = $state(0);
  /** Two scans on the rings: `{ from, to, cur, fresh }` */
  diff = $state.raw(null);
  /** Files with the same content: `{ groups, count, spare }`, and how far looking for them is */
  copies = $state.raw(null);
  comparing = $state.raw(null);
  /** The program that may be uninstalled */
  leaving = $state.raw(null);
  /** Making room: how much is needed, how much of it is free already, and what is in the bin of this drive */
  room = $state.raw({ goal: 0, got: 0, bin: 0 });
  /** Settings of Windows: `{ menu, warning }` */
  options = $state.raw(null);
  /** What the other screens showed, so they are there at once when you come back */
  lists = {};
  /** Open folders in the folder tree */
  opened = [0];
  /** How far each list was scrolled */
  places = new Map();
  /** Goes up whenever sizes change, so lists reload */
  version = $state(0);
  motion = $state(localStorage.motion ? localStorage.motion === "on" : !system.matches);

  total = $derived(this.basket.reduce((sum, b) => sum + b.size, 0));
  /** A file of which every copy is about to go */
  everyCopy = $derived(this.basket.length ? this.copies?.groups.find((g) => g.every((c) => this.binned(c.path)))?.[0].name : undefined);

  async start() {
    this.admin = await invoke("is_admin");
    await Promise.all([this.loadDrives(), this.loadBin(), OS === "windows" && this.loadOptions()]);
    // From a right-click in Explorer, or a warning
    const path = await invoke("opened_with");
    if (path) this.scanPath(path);
    // Without internet there is just no update
    invoke("find_update").then((v) => (this.update = v), () => {});
    // It may have been emptied somewhere else
    addEventListener("focus", () => {
      if (!this.busy) this.loadBin();
      if (this.until) this.checkUninstalls();
    });
  }

  /** The app closes by itself once the installer takes over. */
  async install() {
    if (this.busy || this.scanning) return;
    this.busy = true;
    this.say("Downloading the update…", null, 0);
    const progress = new Channel();
    progress.onmessage = (percent) => this.say(`Downloading the update… ${percent}%`, null, 0);
    try {
      await invoke("install_update", { progress });
    } catch (error) {
      this.say(String(error));
    }
    this.busy = false;
  }

  async loadOptions() {
    const [menu, warning] = await invoke("options");
    this.options = { menu, warning };
  }

  async setOption(warning, on) {
    try {
      await invoke("set_option", { warning, on });
    } catch (error) {
      this.say(String(error));
    }
    this.loadOptions();
  }

  async loadBin() {
    const [items, bytes, closed] = await invoke("bin_content");
    this.bin = { items, bytes, closed };
  }

  openBin() {
    invoke("open_bin");
  }

  async askEmpty() {
    await this.loadBin();
    if (this.bin.items) this.confirming = "empty";
  }

  async emptyBin() {
    this.confirming = null;
    this.busy = true;
    this.say(`Emptying the ${BIN}…`, null, 0);
    try {
      const freed = await invoke("empty_bin");
      const { room } = this;
      this.room = { ...room, got: room.got + Math.min(freed, room.bin), bin: 0 };
      if (this.cur) await this.reload([]);
      this.say(`${size(freed)} freed`);
    } catch (error) {
      this.say(String(error));
    }
    this.loadBin();
    this.loadDrives();
    this.busy = false;
  }

  async loadDrives() {
    this.drives = (await invoke("drives")).map((d) => ({ ...d, name: OS === "mac" ? d.label : `${d.label || "Local disk"} (${OS === "windows" ? d.root.slice(0, 2) : d.root})` }));
  }

  setMotion(on) {
    this.motion = on;
    localStorage.motion = on ? "on" : "off";
  }

  go(view) {
    this.menu = null;
    if (view === "home") this.loadDrives();
    if (view === "home" || this.cur) this.view = view;
  }

  async pickFolder() {
    const path = await invoke("pick_folder");
    if (path) this.scanPath(path);
  }

  /** A folder, or a drive when it is one */
  scanPath(path) {
    const d = this.drives.find((d) => d.root.toLowerCase() === path.toLowerCase());
    this.scan(d ? { path: d.root, label: d.name, used: d.total - d.free } : { path, label: last(path), used: 0 });
  }

  async scan(source) {
    if (this.scanning || this.busy) return;
    this.source = source;
    this.basket = [];
    this.cur = null;
    this.kind = null;
    this.query = "";
    this.months = 0;
    this.diff = null;
    this.room = { goal: 0, got: 0, bin: 0 };
    this.copies = null;
    this.opened = [0];
    this.places.clear();
    this.toast = null;
    this.menu = null;
    this.ticket++;
    this.view = "disc";
    this.scanning = { files: 0, bytes: 0 };
    const progress = new Channel();
    progress.onmessage = ([files, bytes]) => {
      if (this.scanning) this.scanning = { files, bytes };
    };
    try {
      const done = await invoke("scan", { root: source.path, progress });
      // Linux asks for the password during the scan
      invoke("is_admin").then((admin) => (this.admin = admin));
      if (!done) {
        this.scanning = null;
        return this.go("home");
      }
      this.fresh = true;
      this.changed();
      await this.open(0);
      this.scanning = null;
    } catch (error) {
      this.scanning = null;
      this.go("home");
      this.say(String(error));
    }
  }

  /** Sizes are different now, so nothing remembered is right anymore */
  changed() {
    this.lists = {};
    this.version++;
  }

  cancel() {
    invoke("cancel_scan");
  }

  async open(id, stay = false) {
    const ticket = ++this.ticket;
    const view = await invoke("view", { id });
    if (ticket !== this.ticket) return;
    this.cur = prepare(view);
    if (!stay) this.view = "disc";
  }

  up() {
    if (this.view === "compare") {
      const way = this.diff?.cur.trail;
      if (way?.length > 1) this.openDiff(way[way.length - 2][0]);
      return;
    }
    const trail = this.cur?.trail;
    if (trail?.length > 1) this.open(trail[trail.length - 2][0]);
  }

  /** Puts two scans next to each other on the rings */
  compare(from, to) {
    return this.openDiff(0, { from, to, fresh: true });
  }

  async openDiff(id, pair = { from: this.diff.from, to: this.diff.to, fresh: false }) {
    const ticket = (this.diffTicket = (this.diffTicket ?? 0) + 1);
    try {
      const view = await invoke("compare", { from: pair.from, to: pair.to, id });
      if (ticket === this.diffTicket) this.diff = { ...pair, cur: prepareChange(view) };
    } catch (error) {
      this.say(String(error));
    }
  }

  /** Keeps going while other screens are open */
  async findCopies() {
    if (this.comparing || this.busy) return;
    this.comparing = { todo: 0, read: 0, found: 0 };
    const progress = new Channel();
    progress.onmessage = (step) => this.comparing && (this.comparing = step);
    const { source } = this;
    try {
      const done = await invoke("find_copies", { progress });
      const copies = await invoke("copies");
      if (source === this.source) this.copies = copies;
      if (done && !["copies", "room"].includes(this.view)) this.say(copies?.count ? `${size(copies.spare)} in duplicates found` : "No duplicates found");
    } catch (error) {
      if (source === this.source) this.say(String(error));
    }
    this.comparing = null;
  }

  askUninstall(program) {
    this.leaving = program;
    this.confirming = "uninstall";
  }

  async uninstall() {
    const { key, name } = this.leaving;
    this.confirming = null;
    try {
      await invoke("uninstall", { key });
      this.say(`The uninstaller of ${name} is starting`);
      this.until = Date.now() + 30 * 60_000;
      this.checkUninstalls();
    } catch (error) {
      this.say(String(error));
    }
  }

  /** Waits for uninstallers to finish, and moves what they leave behind to the bin. */
  async checkUninstalls() {
    clearTimeout(this.waiter);
    let waiting = 1;
    if (this.cur && !this.busy && !this.scanning) {
      this.busy = true;
      try {
        const step = await invoke("uninstalls");
        waiting = step.waiting;
        if (step.done.length) await this.cleanUp(step);
      } catch (error) {
        this.say(String(error));
      }
      this.busy = false;
    }
    if (!waiting) this.until = 0;
    // After half an hour only when someone comes back to this window
    else if (Date.now() < this.until) this.waiter = setTimeout(() => this.checkUninstalls(), 3000);
  }

  async cleanUp({ done, gone, freed, left }) {
    const name = done.join(" and ");
    const result = left.length ? await invoke("recycle", { ids: left.map((l) => l.id) }) : { freed: 0, done: [], failed: [] };
    const away = [...gone.map((path) => ({ path })), ...left.filter((l) => result.done.includes(l.id))];
    this.basket = this.basket.filter((b) => !away.some((a) => inside(b.path, a.path)));
    this.room = { ...this.room, got: this.room.got + freed };
    await this.reload(away);
    this.loadBin();
    const [stuck] = result.failed;
    const trouble = stuck ? `. ${stuck[0]} ${stuck[1]}` : "";
    if (result.done.length) this.say(`${name} is gone. ${size(result.freed)} it left behind moved to the ${BIN}${trouble}`, { label: "Undo", run: () => this.undo() }, 15000);
    else this.say(`${name} is gone${freed ? `, ${size(freed)} freed` : ""}${trouble}`);
  }

  binned(path) {
    return this.basket.some((b) => inside(path, b.path));
  }

  add(items) {
    let next = this.basket;
    for (const it of items) {
      if (it.locked) {
        this.say(`${it.name} belongs to ${SYSTEM} and stays protected`);
        continue;
      }
      if (it.id === 0 || next.some((b) => inside(it.path, b.path))) continue;
      // A folder replaces anything inside it that was already there
      next = [...next.filter((b) => !inside(b.path, it.path)), { id: it.id, name: it.name, size: it.size, path: it.path }];
    }
    this.basket = next;
  }

  drop(path) {
    this.basket = this.basket.filter((b) => !inside(path, b.path));
  }

  toggle(item) {
    if (this.binned(item.path)) this.drop(item.path);
    else this.add([item]);
  }

  async recycle() {
    const items = this.basket;
    this.confirming = null;
    this.busy = true;
    this.say(`Moving to the ${BIN}…`, null, 0);
    try {
      const { freed, done, failed } = await invoke("recycle", { ids: items.map((i) => i.id) });
      this.basket = items.filter((i) => !done.includes(i.id));
      const gone = items.filter((i) => done.includes(i.id));
      await this.reload(gone);
      const [name, why] = failed[0] ?? [];
      const trouble = failed.length ? `${name} ${why}${failed.length > 1 ? `, and ${failed.length - 1} more stayed` : ""}` : "";
      if (done.length) this.say(`${size(freed)} moved to the ${BIN}${trouble ? `. ${trouble}` : ""}`, { label: "Undo", run: () => this.undo() });
      else this.say(trouble);
    } catch (error) {
      this.say(String(error));
    }
    this.loadBin();
    this.busy = false;
  }

  async undo() {
    if (this.busy) return;
    this.busy = true;
    try {
      const failed = await invoke("undo");
      await this.reload([]);
      this.say(failed.length ? `${failed[0][0]} ${failed[0][1]}` : "Everything is back where it was");
    } catch (error) {
      this.say(String(error));
    }
    this.loadBin();
    this.busy = false;
  }

  /** Shows the same folder again, or the nearest one that still exists. */
  async reload(gone) {
    this.changed();
    let path = this.cur.path;
    let level = this.cur.trail.length - 1;
    while (level > 0 && gone.some((g) => inside(path, g.path))) {
      level--;
      path = folderOf(path);
    }
    await this.open(this.cur.trail[level][0], true);
  }

  say(text, action = null, time = action ? 8000 : 4500) {
    clearTimeout(this.timer);
    this.toast = { text: text.replace(/\.$/, ""), action };
    if (time) this.timer = setTimeout(() => (this.toast = null), time);
  }

  reveal(id) {
    invoke("reveal", { id }).catch((e) => this.say(String(e)));
  }

  async asAdmin() {
    try {
      await invoke("restart_as_admin");
    } catch (error) {
      return this.say(String(error));
    }
    if (OS !== "linux") return;
    this.admin = await invoke("is_admin");
    if (this.view !== "home" && this.source) this.scan(this.source);
    else this.say("Press Scan, you'll be asked for your password");
  }
}

export const store = new Store();

/** Remembers how far a list is scrolled, for when its screen comes back. */
export const keep = (name) => (node) => {
  node.scrollTop = store.places.get(name) ?? 0;
  const note = () => store.places.set(name, node.scrollTop);
  node.addEventListener("scroll", note, { passive: true });
  return () => node.removeEventListener("scroll", note);
};

/** Lets an element be dragged into the basket and right-clicked. */
export const grab = (get) => (node) => {
  let from = null;
  const down = (e) => {
    store.dragged = false;
    if (e.button || e.target.closest("[data-nodrag]")) return;
    const item = get();
    if (item?.id) from = { item, x: e.clientX, y: e.clientY };
    if (from) {
      addEventListener("pointermove", move);
      addEventListener("pointerup", up);
      addEventListener("pointercancel", up);
    }
  };
  const over = (e) => {
    const r = document.getElementById("tray").getBoundingClientRect();
    return e.clientY > r.top - 24 && e.clientX > r.left && e.clientX < r.right;
  };
  const move = (e) => {
    // Let go outside the window
    if (!e.buttons) return up({ type: "gone" });
    if (!store.dragged && Math.hypot(e.clientX - from.x, e.clientY - from.y) < 7) return;
    store.dragged = true;
    store.drag = { item: from.item, x: e.clientX, y: e.clientY, over: over(e) };
  };
  const up = (e) => {
    if (store.drag && e.type === "pointerup" && over(e)) store.add([from.item]);
    from = null;
    store.drag = null;
    // The click that comes with letting go is skipped, later ones are not
    setTimeout(() => (store.dragged = false));
    removeEventListener("pointermove", move);
    removeEventListener("pointerup", up);
    removeEventListener("pointercancel", up);
  };
  const menu = (e) => {
    const item = get();
    if (item?.id) store.menu = { item, x: e.clientX, y: e.clientY };
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("contextmenu", menu);
  return () => {
    if (from) up({ type: "gone" });
  };
};
