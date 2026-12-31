// Same units as Windows Explorer: 1 GB = 1024 MB
const UNITS = ["B", "KB", "MB", "GB", "TB"];

export function size(bytes) {
  let v = bytes;
  let u = 0;
  while (v >= 1000 && u < UNITS.length - 1) {
    v /= 1024;
    u++;
  }
  return `${v.toLocaleString("en-US", { maximumFractionDigits: v < 100 && u > 1 ? 1 : 0 })}\u00a0${UNITS[u]}`;
}

export const number = (n) => n.toLocaleString("en-US");
export const files = (n) => `${number(n)} ${n === 1 ? "file" : "files"}`;
export const percent = (x) => x > 0 && x < 0.0005 ? "<0.1%" : `${(x * 100).toLocaleString("en-US", { maximumFractionDigits: x < 0.1 ? 1 : 0 })}%`;

/** Seconds since 1970 as "yesterday 14:20" or "Mon 22 Dec 14:20", without the "Mon" when there is little room. */
export function when(time, short = false) {
  const date = new Date(time * 1000);
  const midnight = new Date().setHours(0, 0, 0, 0);
  const clock = date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const days = Math.ceil((midnight - date) / 864e5);
  const day = days <= 0 ? "today" : days === 1 ? "yesterday" : date.toLocaleDateString("en-GB", { weekday: short ? undefined : "short", day: "numeric", month: "short" }).replace(",", "");
  return `${day} ${clock}`;
}

/** Seconds since 1970 as "22 Dec 2024". */
export const day = (time) => new Date(time * 1000).toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });

/** A difference: "+1.2 GB", "−300 MB" or "0 B" */
export const signed = (bytes) => `${bytes > 0 ? "+" : bytes < 0 ? "−" : ""}${size(Math.abs(bytes))}`;

/** Between the parts of a path */
let sep = "\\";
export const pathsWith = (s) => (sep = s);
export const join = (folder, name) => (folder.endsWith(sep) ? folder : folder + sep) + name;
/** The last part of a path */
export const last = (path) => path.split(sep).filter(Boolean).pop() ?? path;

/** The folder a path is in. */
export function folderOf(path) {
  const cut = path.lastIndexOf(sep);
  // The drive itself keeps its separator: `C:\` or `/`
  const top = sep === "/" ? 0 : 2;
  return cut <= top ? path.slice(0, top + 1) : path.slice(0, cut);
}

export const inside = (path, folder) => path === folder || path.startsWith(folder.endsWith(sep) ? folder : folder + sep);

export function extension(name) {
  const i = name.lastIndexOf(".");
  return i > 0 && name.length - i <= 9 ? name.slice(i + 1).toLowerCase() : "";
}
