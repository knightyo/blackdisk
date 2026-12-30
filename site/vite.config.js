import fs from "node:fs";
import { defineConfig } from "vite";

const at = (path) => new URL(path, import.meta.url);
const { version } = JSON.parse(fs.readFileSync(at("../src-tauri/tauri.conf.json"), "utf8"));

/** Fills in the version from the app and the icons, so both are plain HTML */
const fill = {
  name: "fill",
  transformIndexHtml: {
    order: "pre",
    handler: (html) =>
      html.replaceAll("{{version}}", version).replace(/{{icon ([\w-]+)}}/g, (_, name) => {
        const svg = fs.readFileSync(at(`../node_modules/lucide-static/icons/${name}.svg`), "utf8");
        return `<svg viewBox="0 0 24 24" aria-hidden="true">${svg.replace(/^[\s\S]*?<svg[^>]*>|<\/svg>\s*$/g, "").replace(/\s+/g, " ")}</svg>`;
      }),
  },
};

export default defineConfig({
  base: "./",
  plugins: [fill],
  build: { target: "es2022", assetsInlineLimit: 0 },
  preview: { port: 5191, strictPort: true },
});
