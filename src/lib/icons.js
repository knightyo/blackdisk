// Lucide line icons, one size and one stroke everywhere (see Icon.svelte).
import appWindow from "lucide-static/icons/app-window.svg?raw";
import arrowUp from "lucide-static/icons/arrow-up.svg?raw";
import biggest from "lucide-static/icons/arrow-down-wide-narrow.svg?raw";
import bell from "lucide-static/icons/bell.svg?raw";
import chartPie from "lucide-static/icons/chart-pie.svg?raw";
import check from "lucide-static/icons/check.svg?raw";
import chevron from "lucide-static/icons/chevron-right.svg?raw";
import code from "lucide-static/icons/code.svg?raw";
import compare from "lucide-static/icons/git-compare.svg?raw";
import copy from "lucide-static/icons/copy.svg?raw";
import download from "lucide-static/icons/download.svg?raw";
import ellipsis from "lucide-static/icons/ellipsis.svg?raw";
import file from "lucide-static/icons/file.svg?raw";
import fileText from "lucide-static/icons/file-text.svg?raw";
import film from "lucide-static/icons/film.svg?raw";
import folder from "lucide-static/icons/folder.svg?raw";
import folderTree from "lucide-static/icons/folder-tree.svg?raw";
import gamepad from "lucide-static/icons/gamepad-2.svg?raw";
import hardDrive from "lucide-static/icons/hard-drive.svg?raw";
import image from "lucide-static/icons/image.svg?raw";
import listChecks from "lucide-static/icons/list-checks.svg?raw";
import lock from "lucide-static/icons/lock.svg?raw";
import pointer from "lucide-static/icons/mouse-pointer-click.svg?raw";
import pause from "lucide-static/icons/circle-pause.svg?raw";
import play from "lucide-static/icons/circle-play.svg?raw";
import plus from "lucide-static/icons/plus.svg?raw";
import refresh from "lucide-static/icons/refresh-cw.svg?raw";
import search from "lucide-static/icons/search.svg?raw";
import shapes from "lucide-static/icons/shapes.svg?raw";
import shield from "lucide-static/icons/shield.svg?raw";
import trend from "lucide-static/icons/trending-up.svg?raw";
import trash from "lucide-static/icons/trash-2.svg?raw";
import x from "lucide-static/icons/x.svg?raw";
import zip from "lucide-static/icons/file-archive.svg?raw";

const inner = (svg) => svg.slice(svg.indexOf(">", svg.indexOf("<svg")) + 1, svg.lastIndexOf("</svg>"));

export const icons = Object.fromEntries(
  Object.entries({
    app: appWindow, room: listChecks, bell, caret: chevron, check, code, compare, copy, disc: chartPie, download, drive: hardDrive, file, files: biggest, folder, image, lock, other: ellipsis,
    pad: gamepad, pause, play, plus, pointer, refresh, search, shield, text: fileText, trash, trend, tree: folderTree, types: shapes, up: arrowUp, video: film, x, zip,
  }).map(([name, svg]) => [name, inner(svg)]),
);

/** Same order as KINDS in main.rs. */
export const kinds = [
  { name: "Game data", icon: "pad" },
  { name: "Videos", icon: "video" },
  { name: "Images", icon: "image" },
  { name: "Apps", icon: "app" },
  { name: "Archives", icon: "zip" },
  { name: "Code and builds", icon: "code" },
  { name: "Audio and documents", icon: "text" },
  { name: "Other", icon: "other" },
];