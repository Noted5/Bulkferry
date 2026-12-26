import { defineConfig } from "@playwright/test";

/** Uses the Chrome of this computer. GitHub's computers have one too. Build the website and the server first. */
export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  workers: 4,
  timeout: 60_000,
  outputDir: "../../node_modules/.cache/browser-tests",
  reporter: "list",
  use: { channel: "chrome", viewport: { width: 1280, height: 860 } },
});
