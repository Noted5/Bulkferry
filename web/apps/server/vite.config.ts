import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { brotliCompressSync } from "node:zlib";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { smoothCorners } from "../../packages/ui/smooth-corners.ts";

const path = (relative: string) => fileURLToPath(new URL(relative, import.meta.url));

/** The server sends these to everyone who comes over HTTPS. */
const brotli = (): Plugin => ({
  name: "brotli",
  apply: "build",
  closeBundle() {
    for (const file of readdirSync(path("dist"), { recursive: true, encoding: "utf8" })) {
      if (!/\.(js|css|html|svg)$/.test(file)) continue;
      const name = join(path("dist"), file);
      const plain = readFileSync(name);
      const small = brotliCompressSync(plain);
      if (small.length < plain.length) writeFileSync(`${name}.br`, small);
    }
  },
});

const target = process.env.BULKSHARE_DEV_SERVER ?? "http://127.0.0.1:8080";

export default defineConfig({
  root: path("."),
  plugins: [react(), brotli()],
  resolve: { alias: { "@": path("../../packages/ui/src"), "~": path("src") } },
  build: {
    // The content policy of the server allows no files inside other files.
    assetsInlineLimit: 0,
    // Visitors of a link get a small page of their own.
    rolldownOptions: { input: { index: path("index.html"), share: path("share.html") } },
  },
  css: { postcss: { plugins: [smoothCorners()] } },
  worker: { format: "es" },
  server: { proxy: { "/api": target, "^/s/[^/]+/(zip|file)": target } },
});
