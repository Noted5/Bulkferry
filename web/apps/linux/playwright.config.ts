import { availableParallelism } from "node:os";
import { defineConfig } from "@playwright/test";

/** The page of the Linux window in a normal Chrome, with a stand-in for the agent. Build it first. */
export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  // More browsers than cores only make each other slow.
  workers: Math.min(4, availableParallelism()),
  timeout: 30_000,
  outputDir: "../../node_modules/.cache/window-tests",
  reporter: "list",
  use: { channel: "chrome", viewport: { width: 440, height: 600 }, baseURL: "http://127.0.0.1:18090" },
  webServer: { command: "npx vite preview --host 127.0.0.1 --port 18090 --strictPort", url: "http://127.0.0.1:18090", reuseExistingServer: true },
});
