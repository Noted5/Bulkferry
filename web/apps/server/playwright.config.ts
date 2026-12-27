import { availableParallelism } from "node:os";
import { defineConfig } from "@playwright/test";

/** Uses the Chrome of this computer. GitHub's computers have one too. Build the website and the server first. */
export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  // More browsers than cores only make each other slow.
  workers: Math.min(4, availableParallelism()),
  timeout: 60_000,
  outputDir: "../../node_modules/.cache/browser-tests",
  reporter: "list",
  use: { channel: "chrome", viewport: { width: 1280, height: 860 } },
});
