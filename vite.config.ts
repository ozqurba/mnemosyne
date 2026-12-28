import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // no-store: WebKitGTK keeps modules across dev restarts; a cached component whose
  // CSS the new server never compiled renders unstyled.
  server: { port: 1420, strictPort: true, headers: { "Cache-Control": "no-store" } },
  build: { target: "es2022" },
});
