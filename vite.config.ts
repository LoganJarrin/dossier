import path from "node:path";
import process from "node:process";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

// https://vite.dev/config/
export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: { "@": path.resolve(__dirname, "./src") },
  },
  // dither-kit reads process.env.NODE_ENV; define it so the webview never sees a bare `process`.
  define: { "process.env.NODE_ENV": JSON.stringify(mode) },
  // The notch and quick-capture windows load their own small pages, not the whole app.
  build: {
    rolldownOptions: {
      input: {
        index: path.resolve(__dirname, "index.html"),
        notch: path.resolve(__dirname, "notch.html"),
        capture: path.resolve(__dirname, "capture.html"),
      },
    },
  },

  // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
}));
