// An invented drive, the same one as in the pictures
const G = 2 ** 30, M = 2 ** 20, nodes = []; let seed = 11;
const rnd = () => ((seed = (seed * 48271) % 2147483647) / 2147483647);
const add = (name, dir, size = 0, files = dir ? 0 : 1) => { const n = { id: nodes.length, name, dir, size, files, kids: [], up: null }; nodes.push(n); return n; };
const F = (name, gb) => add(name, false, Math.round(gb * G));
const D = (name, ...kids) => { const n = add(name, true); for (const k of kids.flat()) { k.up = n; n.kids.push(k); } return n; };
// Many files sharing a size, a few big and the rest small
const many = (n, gb, name, fall = 0.75) => { const w = Array.from({ length: n }, (_, i) => fall ** i * (0.75 + rnd() * 0.5) + 0.004); const sum = w.reduce((a, b) => a + b, 0); return w.map((x, i) => F(typeof name === "function" ? name(i) : name[i % name.length].replace("#", String(i + 1).padStart(2, "0")), (gb * x) / sum)); };
const drive = add("C:", true);
const game = (name, gb, parts) => D(name, D("data", many(parts, gb * 0.72, (i) => `world_${String(i).padStart(2, "0")}.pak`, 0.86)), D("audio", many(9, gb * 0.13, ["voices_#.bank", "music_#.bank"])), D("video", many(7, gb * 0.09, ["intro_#.webm", "scene_#.webm"])), D("bin", many(6, gb * 0.06, ["engine_#.dll", "render_#.dll"])));
const top = [
  D("Games", game("Starfall Odyssey", 118, 14), game("Iron Harbor", 71, 11), game("Neon Drift 2", 46, 9), game("Hollow Peaks", 24, 8), game("Tiny Rails", 6.4, 5)),
  D("Users", D("alex",
    D("Videos", D("Holiday 2026", many(12, 41, (i) => `beach_${i + 1}.mp4`, 0.82)), D("Screen recordings", many(14, 27, (i) => `2026-1${i % 3}-${10 + i} ${12 + (i % 9)}-24-07.mkv`, 0.8)), many(5, 9, ["birthday_#.mov"])),
    D("AppData", D("Local", D("npm-cache", many(24, 7.6, (i) => `content-${i}.tgz`, 0.92)), D("Browser", D("Cache", many(20, 5.2, (i) => `f_00${i + 10}`, 0.9))), D("Temp", many(16, 3.4, (i) => `setup-${i}.tmp`, 0.8)), D("Discourse", many(9, 2.1, ["app-#.asar"]))), D("Roaming", D("Editor", many(12, 4.3, ["index-#.db"])), D("Music", many(10, 2.6, ["track-#.cache"])))),
    D("Projects", D("blackdisk", D("target", many(18, 11.8, (i) => `libdeps-${i}.rlib`, 0.84)), D("node_modules", many(20, 1.4, (i) => `bundle-${i}.js`, 0.88)), D("src", many(9, 0.02, ["view-#.svelte"]))), D("portfolio", D("node_modules", many(22, 2.2, (i) => `chunk-${i}.js`, 0.9)), D("photos", many(12, 1.9, ["shoot-#.png"])))),
    D("Pictures", D("Camera", many(40, 21, (i) => `IMG_${4100 + i}.HEIC`, 0.96)), D("RAW", many(26, 17, (i) => `DSC_${900 + i}.ARW`, 0.95))),
    D("Downloads", F("ubuntu-26.04-desktop.iso", 6.3), F("backup-old-laptop.zip", 14.2), F("design-assets.7z", 4.8), many(14, 5.5, ["installer_#.exe", "slides_#.pdf"], 0.8)),
    D("Music", many(24, 8.4, ["album_#.flac"], 0.93)), D("Documents", many(18, 1.7, ["report_#.pdf", "notes_#.docx"], 0.85)))),
  D("Program Files", D("Video Studio", many(16, 36, ["library_#.dll"], 0.8)), D("Paint Lab", many(13, 19, ["brushes_#.dll"], 0.8)), D("Office", many(12, 9.6, ["office_#.dll"], 0.82)), D("Browser", many(8, 1.6, ["browser_#.dll"])), D("Common Files", many(9, 0.9, ["shared_#.dll"]))),
  D("Windows", D("WinSxS", many(28, 15.4, (i) => `amd64_component_${i}.dll`, 0.93)), D("System32", many(30, 7.2, (i) => `system_${i}.dll`, 0.93)), D("Installer", many(12, 3.1, (i) => `${(4e5 + i * 7919).toString(16)}.msi`, 0.85)), D("SoftwareDistribution", many(8, 2.2, ["update_#.cab"])), D("Fonts", many(14, 0.5, ["font_#.ttf"]))),
  F("pagefile.sys", 12.5), F("hiberfil.sys", 6.3), D("ProgramData", many(12, 4.9, ["package_#.msi"], 0.8)),
];
for (const k of top) { k.up = drive; drive.kids.push(k); }
const sum = (n) => { if (!n.dir) return; n.kids.forEach(sum); n.size = n.kids.reduce((a, k) => a + k.size, 0); n.files = n.kids.reduce((a, k) => a + k.files, 0) + Math.round(n.kids.length * 41 * (0.3 + (n.id % 7) / 7)); n.kids.sort((a, b) => b.size - a.size); };
sum(drive);

export { drive, nodes };
export const CAPACITY = 931 * G;
export const find = (name, up) => nodes.find((n) => n.name === name && (!up || n.up.name === up));
/** What Blackdisk would call easy to free */
export const EASY = [find("target"), find("npm-cache"), find("Temp"), find("node_modules", "portfolio"), find("node_modules", "blackdisk")];

const left = (n, gone) => (gone.has(n) ? 0 : n.dir ? n.kids.reduce((s, k) => s + left(k, gone), 0) : n.size);
const path = (n) => (n.up ? `${path(n.up).replace(/\\$/, "")}\\${n.name}` : "C:\\");

/** The same shape the app gets from Rust: six levels deep, with tiny things together. Without what is in `gone`. */
export function view(top, gone = new Set()) {
  const whole = left(top, gone);
  const slice = (n, depth) => {
    const s = { id: n.id, name: n.name, size: left(n, gone), files: n.files, dir: n.dir, rest: [0, 0] };
    if (depth === 6) return s;
    s.kids = [];
    for (const k of n.kids) {
      const size = left(k, gone);
      if (!size) continue;
      if (size < whole * 0.0026) {
        s.rest[0]++;
        s.rest[1] += size;
      } else s.kids.push(slice(k, depth + 1));
    }
    s.kids.sort((a, b) => b.size - a.size);
    return s;
  };
  return { slice: slice(top, 0), path: path(top) };
}
