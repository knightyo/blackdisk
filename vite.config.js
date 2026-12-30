import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({ plugins: [svelte()], build: { target: ["darwin", "linux"].includes(process.env.TAURI_ENV_PLATFORM) ? "safari16" : "chrome120" }, server: { port: 5190, strictPort: true, watch: { ignored: ["**/src-tauri/**", "**/scanner/**"] } } });
