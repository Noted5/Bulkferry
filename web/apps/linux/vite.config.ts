import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";
import { smoothCorners } from "../../packages/ui/smooth-corners.ts";

const path = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));

export default defineConfig({
  root: path("."),
  plugins: [react()],
  resolve: { alias: { "@": path("../../packages/ui/src") } },
  build: { assetsInlineLimit: 0, target: "safari18", modulePreload: { polyfill: false } },
  css: { postcss: { plugins: [smoothCorners()] } },
});
