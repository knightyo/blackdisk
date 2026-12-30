// The few words and keys that differ between Windows, macOS and Linux.
import { pathsWith } from "./format.js";

export const OS = navigator.userAgent.includes("Windows") ? "windows" : navigator.userAgent.includes("Mac") ? "mac" : "linux";
if (OS !== "windows") pathsWith("/");

export const SYSTEM = { windows: "Windows", mac: "macOS", linux: "Linux" }[OS];
export const BIN = OS === "windows" ? "Recycle Bin" : "Trash";
export const REVEAL = { windows: "Show in Explorer", mac: "Show in Finder", linux: "Show in files" }[OS];
