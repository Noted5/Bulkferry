import { mkdirSync, rmSync } from "node:fs";
import net from "node:net";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { choose, file, linkOn, Server, signIn, test as base } from "./server";

const VIRUS = "this-is-only-a-test-virus";

/** Speaks like ClamAV, and finds a virus wherever the words above are. */
class Clam {
  port = 0;
  slow = false;
  private readonly open = new Set<net.Socket>();
  private readonly listener = net.createServer((line) => {
    this.open.add(line);
    line.on("error", () => {});
    line.on("close", () => this.open.delete(line));
    const chunks: Buffer[] = [];
    line.on("data", (chunk: Buffer) => {
      chunks.push(chunk);
      const data = Buffer.concat(chunks);
      if (data.toString("latin1").startsWith("zVERSION\0")) return void line.end("ClamAV 1.5.5/27865/Tue Dec 29 08:24:11 2026\0");
      // The end is a chunk without anything in it.
      if (data.length < 14 || data.readUInt32BE(data.length - 4) !== 0) return;
      const answer = () => (this.slow ? setTimeout(answer, 50) : line.end(data.includes(VIRUS) ? "stream: Test.Virus-1 FOUND\0" : "stream: OK\0"));
      answer();
    });
  });

  start = () =>
    new Promise<void>((resolve) =>
      this.listener.listen(0, "127.0.0.1", () => {
        this.port = (this.listener.address() as net.AddressInfo).port;
        resolve();
      }),
    );

  stop() {
    this.listener.close();
    for (const line of this.open) line.destroy();
  }
}

const test = base.extend<{ clam: Clam; home: Server }>({
  clam: async ({}, run) => {
    const clam = new Clam();
    await clam.start();
    await run(clam);
    clam.stop();
  },
  home: async ({ page, clam }, run) => {
    const server = new Server();
    mkdirSync(join(server.folder, "scanner"));
    await server.start({ BULKFERRY_SCANNER: `127.0.0.1:${clam.port}`, BULKFERRY_SCANNER_FOLDER: join(server.folder, "scanner") });
    await server.setUp();
    await signIn(page, server.url);
    await run(server);
    await server.kill();
    rmSync(server.folder, { recursive: true, force: true, maxRetries: 5 });
  },
});

const clean = async (page: Page) => {
  await page.waitForTimeout(500);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  expect.soft(violations.map((v) => `${page.url()}: ${v.id} ${v.nodes.map((n) => n.target).join(" ")}`)).toEqual([]);
};

async function upload(page: Page, server: Server, ...files: ReturnType<typeof file>[]) {
  await page.goto(server.url);
  await choose(page, ...files);
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("heading", { name: "Your link is ready" }).waitFor();
  return linkOn(page);
}

const withText = (name: string, text: string) => ({ ...file(name, 0), buffer: Buffer.from(text) });
const toggle = (page: Page) => page.getByRole("switch", { name: "Check uploads for viruses" });

async function switchOn(page: Page, server: Server) {
  await page.goto(`${server.url}/settings/security`);
  await toggle(page).click();
  await expect(page.getByText("The scanner needs about 1.5 GB of memory")).toBeVisible();
  await page.getByRole("button", { name: /^Switch it on/ }).click();
  await expect(page.getByText(/^On, with definitions of/)).toBeVisible({ timeout: 15_000 });
}

test("visitors wait for the scanner, and nobody gets a virus", async ({ page, home, clam, browser }) => {
  await upload(page, home, withText("before.txt", "old"));
  await page.goto(`${home.url}/settings/security`);
  await expect(toggle(page)).not.toBeChecked();
  await toggle(page).click();
  await page.getByRole("button", { name: "Back", exact: true }).click();
  await expect(toggle(page)).not.toBeChecked();
  await switchOn(page, home);
  await clean(page);

  clam.slow = true;
  const url = await upload(page, home, withText("notes.txt", "fine"), withText("tool.exe", VIRUS));
  const other = await browser.newContext();
  const visitor = await other.newPage();
  await visitor.goto(url);
  await expect(visitor.getByText("The files are being checked for viruses")).toBeVisible();
  await expect(visitor.getByText("Being checked", { exact: true })).toHaveCount(2);
  await expect(visitor.getByRole("button", { name: /Download/ })).toBeDisabled();
  await clean(visitor);

  // Without loading the page again
  clam.slow = false;
  await expect(visitor.getByText("The files are being checked for viruses")).toBeHidden({ timeout: 15_000 });
  await expect(visitor.getByText("Held back by the server")).toBeVisible();
  await expect(visitor.getByRole("link", { name: "Download tool.exe" })).toHaveCount(0);
  const [download] = await Promise.all([visitor.waitForEvent("download"), visitor.getByRole("link", { name: "Download notes.txt" }).click()]);
  expect(download.suggestedFilename()).toBe("notes.txt");

  // The owner sees why. An admin knows better.
  await page.goto(`${home.url}/links`);
  await page.locator('a[href^="/links/"]').first().click();
  await expect(page.getByText("Nobody can load this file. A virus was found: Test.Virus-1.")).toBeVisible();
  await clean(page);
  await page.getByRole("button", { name: "Let it go tool.exe" }).click();
  await page.getByRole("button", { name: "Let it go", exact: true }).click();
  await expect(page.getByText("Nobody can load this file.")).toBeHidden();
  await visitor.reload();
  await expect(visitor.getByRole("link", { name: "Download tool.exe" })).toBeVisible();
  await other.close();

  // What was there before
  await page.goto(`${home.url}/settings/security`);
  await expect(page.getByText("1 file from before")).toBeVisible();
  await page.getByRole("button", { name: "Check them" }).click();
  await expect(page.getByText("1 file from before", { exact: true })).toBeHidden();
});

test("switching it off asks first if somebody still waits", async ({ page, home, clam }) => {
  await switchOn(page, home);
  await page.getByRole("button", { name: "Let them through" }).click();
  await expect(page.getByText("After a minute, anybody can load them.")).toBeVisible();
  clam.slow = true;
  const url = await upload(page, home, withText("a.txt", "fine"));
  await page.goto(`${home.url}/settings/security`);
  await expect(page.getByRole("button", { name: "Let them through" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByText("1 file waiting for a check.")).toBeVisible();
  await toggle(page).click();
  await expect(page.getByText("Still waiting for a check: 1 file.")).toBeVisible();
  await page.getByRole("button", { name: "Switch it off" }).click();
  await expect(toggle(page)).not.toBeChecked();
  await page.goto(url);
  await expect(page.getByRole("button", { name: /Download/ })).toBeEnabled();
});

test("without a scanner, the guide helps", async ({ page, ready }) => {
  await page.goto(`${ready.url}/settings/security`);
  await expect(toggle(page)).toBeDisabled();
  await expect(page.getByRole("link", { name: "How to add it" })).toHaveAttribute("href", /setup-server\.md#virus-scan$/);
  await clean(page);
});
