// The few words and keys that differ between Windows, macOS and Linux.
import { pathsWith } from "./format.js";

export const OS = navigator.userAgent.includes("Windows") ? "windows" : navigator.userAgent.includes("Mac") ? "mac" : "linux";
if (OS !== "windows") pathsWith("/");

export const SYSTEM = { windows: "Windows", mac: "macOS", linux: "Linux" }[OS];
export const BIN = OS === "windows" ? "Recycle Bin" : "Trash";
/** The button for faster scans, and what it takes to see locked folders. Never needed on a Mac */
export const FASTER = OS === "linux" ? "Use your password to scan a whole drive in seconds" : "Restart as admin to scan a whole drive in seconds";
export const UNLOCK = { windows: "restart as admin", mac: "allow full disk access", linux: "use your password" }[OS];
export const REVEAL = { windows: "Show in Explorer", mac: "Show in Finder", linux: "Show in files" }[OS];
