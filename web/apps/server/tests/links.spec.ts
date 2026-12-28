import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { choose, file, linkOn, PASSWORD, type Server, signIn, test } from "./server";

/** A real picture, so that browsers show it */
const picture = (color: string) =>
  `<canvas id="c" width="320" height="200"></canvas><script>const c=document.getElementById("c").getContext("2d");c.fillStyle="${color}";c.fillRect(0,0,320,200)</script>`;
async function draw(page: Page, color: string): Promise<Buffer> {
  const other = await page.context().newPage();
  await other.setContent(picture(color));
  const shot = await other.locator("#c").screenshot();
  await other.close();
  return shot;
}

async function upload(page: Page, server: Server, name: string, size = 5) {
  await page.goto(server.url);
  await choose(page, file(name, size));
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("heading", { name: "Your link is ready" }).waitFor();
  return linkOn(page);
}

const person = (server: Server, page: Page, name: string) =>
  page.context().cookies().then((cookies) => server.call("POST", "/admin/users", { name, password: PASSWORD }, cookies.map((c) => `${c.name}=${c.value}`).join(";")));

const clean = async (page: Page) => {
  // Colours are measured when nothing fades any more.
  await page.waitForTimeout(500);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  expect.soft(violations.map((v) => `${page.url()}: ${v.id} ${v.nodes.map((n) => n.target).join(" ")}`)).toEqual([]);
};

test("a link opens by itself when its time has come", async ({ page, browser, ready }) => {
  await choose(page, file("surprise.txt", 5));
  await page.getByRole("button", { name: "Change Who and when" }).click();
  await page.getByRole("switch", { name: "Open later" }).click();
  await clean(page);
  const field = page.getByLabel("Opens on");
  const [min, tomorrow] = [await field.getAttribute("min"), await field.inputValue()];
  expect(tomorrow > min!, "it suggests a time in the future").toBe(true);
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByText(/Anybody with the link\. Opens on/)).toBeVisible();
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("heading", { name: "Your link is ready" }).waitFor();
  const link = await linkOn(page);

  const visitor = await (await browser.newContext()).newPage();
  await visitor.goto(link);
  await expect(visitor.getByRole("timer")).toBeVisible();
  await expect(visitor.getByText("surprise.txt")).toHaveCount(0);
  await clean(visitor);
  // The owner moves it to a few seconds from now.
  const { shares } = await (await page.request.get(`${ready.url}/api/v1/shares`)).json();
  const headers = { origin: ready.url };
  await page.request.patch(`${ready.url}/api/v1/shares/${shares[0].id}`, { headers, data: { opens: Date.now() + 4000 } });
  await visitor.reload();
  await expect(visitor.getByRole("timer")).toContainText("seconds");
  await expect(visitor.getByText("surprise.txt")).toBeVisible({ timeout: 8000 });
});

test("a link for one person asks to sign in and comes back", async ({ page, browser, ready }) => {
  for (const name of ["Sam", "Kim"]) await person(ready, page, name);
  await choose(page, file("for sam.txt", 5));
  await page.getByRole("button", { name: "Change Who and when" }).click();
  await page.getByText("Only some people").click();
  await expect(page.getByRole("button", { name: "Done" })).toBeDisabled();
  await page.getByLabel("Name of an account").fill("Sma");
  await page.getByLabel("Name of an account").press("Enter");
  await clean(page);
  await page.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByText("There is no account with the name Sma")).toBeVisible();
  await page.getByRole("button", { name: "Change Who and when" }).click();
  await page.getByRole("button", { name: "Remove Sma" }).click();
  // Without the button for adding, the name counts too.
  await page.getByLabel("Name of an account").fill("sam");
  await page.getByRole("switch", { name: "Open later" }).focus();
  await page.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("heading", { name: "Your link is ready" }).waitFor();
  const link = await linkOn(page);

  const enter = async (name: string) => {
    const guest = await (await browser.newContext()).newPage();
    await guest.goto(link);
    await clean(guest);
    await guest.getByRole("button", { name: "Sign in" }).click();
    await guest.getByLabel("Name").fill(name);
    await guest.getByRole("textbox", { name: "Password" }).fill(PASSWORD);
    await guest.getByRole("button", { name: "Sign in", exact: true }).click();
    await guest.waitForURL(link);
    return guest;
  };
  await expect((await enter("Sam")).getByText("for sam.txt")).toBeVisible();
  await expect((await enter("Kim")).getByRole("heading", { name: "This link is for other people" })).toBeVisible();
});

test("one link has its own colour and picture, all others stay as they were", async ({ page, browser, ready }) => {
  const link = await upload(page, ready, "party.txt");
  const other = await upload(page, ready, "work.txt");
  await page.getByRole("link", { name: "Links" }).click();
  await page.getByRole("link", { name: /party\.txt/ }).click();
  await page.getByText("Rose", { exact: true }).click();
  await page.locator('input[type=file][accept*="png"]').setInputFiles({ name: "p.png", mimeType: "image/png", buffer: await draw(page, "#305080") });
  await expect(page.locator('img[src*="/background?v="]')).toBeVisible();
  await expect(page.getByRole("radio", { name: "Rose" })).toBeChecked();
  await clean(page);

  const visitor = await (await browser.newContext()).newPage();
  const complaints: string[] = [];
  visitor.on("console", (message) => message.type() === "error" && complaints.push(message.text()));
  await visitor.goto(link);
  await expect(visitor.locator("html")).toHaveAttribute("data-accent", "rose");
  await expect(visitor.locator('img[src*="/background?v="]')).toBeVisible();
  await expect(visitor.getByText("party.txt")).toBeVisible();
  await visitor.goto(other);
  await expect(visitor.getByText("work.txt")).toBeVisible();
  await expect(visitor.locator("html")).toHaveAttribute("data-accent", "blue");
  await expect(visitor.locator('img[src*="/background?v="]')).toHaveCount(0);
  expect(complaints).toEqual([]);

  await page.getByText("As everywhere", { exact: true }).click();
  await expect(page.getByRole("radio", { name: "As everywhere" })).toBeChecked();
  await page.getByRole("button", { name: "Remove Background picture" }).click();
  await expect(page.locator('img[src*="/background?v="]')).toHaveCount(0);
});

test("a collection shows several links on one page", async ({ page, browser, ready }) => {
  await upload(page, ready, "monday.txt");
  await upload(page, ready, "tuesday.txt");
  await page.goto(`${ready.url}/links/collections`);
  await page.getByRole("button", { name: "New collection" }).click();
  await page.getByLabel("Title").fill("Our trip");
  await page.getByRole("button", { name: "Create collection" }).click();
  await page.getByRole("button", { name: "Add links" }).click();
  const dialog = page.getByRole("dialog");
  for (const name of ["monday.txt", "tuesday.txt"]) await dialog.getByRole("checkbox", { name }).click();
  await clean(page);
  await dialog.getByRole("button", { name: "Add 2 links" }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByRole("button", { name: "Move tuesday.txt up" }).click();
  await expect(page.getByRole("listitem").first()).toContainText("tuesday.txt");
  await clean(page);

  const visitor = await (await browser.newContext({ viewport: { width: 390, height: 800 } })).newPage();
  await visitor.goto((await page.locator('a[href*="/c/"]').getAttribute("href"))!);
  await expect(visitor.getByRole("heading", { name: "Our trip" })).toBeVisible();
  await expect(visitor.getByRole("listitem").first()).toContainText("tuesday.txt");
  await clean(visitor);
  expect(await visitor.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
  await visitor.getByRole("link", { name: /monday/ }).click();
  await expect(visitor.getByRole("button", { name: /Download/ })).toBeVisible();
  await visitor.goto(`${ready.url}/c/nothing`);
  await expect(visitor.getByRole("heading", { name: "This link does not exist" })).toBeVisible();
});

test("many links go in one go, and can come back", async ({ page, ready }) => {
  await upload(page, ready, "small.txt", 10);
  await upload(page, ready, "large.bin", 90_000);
  await upload(page, ready, "middle.bin", 5000);
  await page.goto(`${ready.url}/links`);
  await page.getByRole("button", { name: "Clean up" }).click();
  await expect(page.getByRole("listitem").nth(1)).toContainText("large.bin");
  await page.getByRole("checkbox", { name: "large.bin" }).click();
  await page.getByRole("checkbox", { name: "middle.bin" }).click();
  await expect(page.getByRole("checkbox", { name: "Mark all" })).toHaveAttribute("data-state", "indeterminate");
  await expect(page.getByText("2 links, 95.0 KB")).toBeVisible();
  await clean(page);
  await page.getByRole("button", { name: "Remove marked" }).click();
  await page.getByRole("button", { name: "Withdraw", exact: true }).click();
  await expect(page.getByRole("checkbox", { name: "large.bin" })).toHaveCount(0);
  await expect(page.getByRole("checkbox", { name: "small.txt" })).toBeVisible();
  await page.getByRole("link", { name: "All links" }).click();
  await page.getByRole("link", { name: /large\.bin/ }).click();
  await page.getByRole("button", { name: "Bring link back" }).click();
  await expect(page.getByRole("heading", { name: "Options" })).toBeVisible();
  for (const width of [360, 390, 768]) {
    await page.setViewportSize({ width, height: 800 });
    for (const path of ["/links", "/links/cleanup"]) {
      await page.goto(ready.url + path);
      await page.getByText("large.bin").first().waitFor();
      expect.soft(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), `${path} at ${width}`).toBeLessThanOrEqual(0);
    }
  }
});

test("a lost browser is signed out from another one", async ({ page, browser, ready }) => {
  const lost = await (await browser.newContext({ userAgent: "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) Version/26.0 Safari/604.1" })).newPage();
  await signIn(lost, ready.url);
  await page.goto(`${ready.url}/account`);
  await expect(page.getByText("This browser")).toBeVisible();
  await clean(page);
  await page.getByRole("button", { name: "Sign out Safari on iPhone" }).click();
  await expect(page.getByText("Safari on iPhone")).toHaveCount(0);
  await lost.reload();
  await expect(lost.getByRole("heading", { name: "Sign in" })).toBeVisible();
});

test("the nightly backup is switched on and off", async ({ page, ready }) => {
  await page.goto(`${ready.url}/settings/backup`);
  const nightly = page.getByRole("region", { name: "Every night" });
  await nightly.getByLabel("Passphrase").fill("four random words here");
  await nightly.getByRole("button", { name: "Switch on and save the first one" }).click();
  await expect(nightly.getByText(/Last backup:/)).toBeVisible();
  await clean(page);
  const folder = join(ready.folder, "files/Bulkferry backups");
  expect(existsSync(folder) && readdirSync(folder)).toHaveLength(1);
  await nightly.getByRole("button", { name: "Switch off" }).click();
  await nightly.getByRole("button", { name: "Switch off", exact: true }).last().click();
  await expect(nightly.getByText(/Last backup:/)).toHaveCount(0);
});
