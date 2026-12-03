import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// https://vite.dev/config/
export default defineConfig(async () => ({
  plugins: [svelte()],

  // Tauri expects a fixed port and wants to see Rust errors.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      // The reference copies of the Tools Pack are huge; never watch them.
      ignored: ["**/src-tauri/**", "**/MOMW Tools Pack/**"],
    },
  },
}));
