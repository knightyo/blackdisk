// npm run release: builds the installer and puts everything for a GitHub release in
// `release/`. Upload those files to a release named v<version>; every installed
// Blackdisk then finds the update by itself.
//
// Needs the private key that belongs to the public one in tauri.conf.json. It is never
// part of this project: whoever has it can send updates to everyone.
import { execSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const { version, plugins } = JSON.parse(fs.readFileSync("src-tauri/tauri.conf.json", "utf8"));
const [endpoint] = plugins.updater.endpoints;
if (!endpoint) throw new Error("There is no address for updates in tauri.conf.json yet");

const env = {
  ...process.env,
  TAURI_SIGNING_PRIVATE_KEY: process.env.TAURI_SIGNING_PRIVATE_KEY ?? path.join(os.homedir(), ".tauri", "blackdisk.key"),
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD: process.env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ?? "",
  // Keeps the name of the Windows account out of the app
  RUSTFLAGS: `--remap-path-prefix=${os.homedir()}=home`,
};
execSync("npx tauri build", { stdio: "inherit", env });

const built = path.join(process.env.CARGO_TARGET_DIR ?? "src-tauri/target", "release/bundle/nsis");
const file = `Blackdisk_${version}_x64-setup.exe`;
fs.rmSync("release", { recursive: true, force: true });
fs.mkdirSync("release");
fs.copyFileSync(path.join(built, file), path.join("release", file));
const latest = {
  version,
  pub_date: new Date().toISOString(),
  platforms: {
    "windows-x86_64": {
      signature: fs.readFileSync(path.join(built, `${file}.sig`), "utf8"),
      url: endpoint.replace("latest/download/latest.json", `download/v${version}/${file}`),
    },
  },
};
fs.writeFileSync("release/latest.json", JSON.stringify(latest, null, 2));
console.log(`Ready in release/: ${file} and latest.json, for a release named v${version}`);