import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { PASSWORD, signIn, test } from "./server";

const box = async (page: Page, selector: string) => (await page.locator(selector).first().boundingBox())!;
const panel = "main [class*=_panel_]";
const dock = "main > nav";

test("the page and the menu bar stand where the admin wants them, with a note below", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/settings/appearance`);
  const pick = async (group: string, name: string) => page.getByRole("radiogroup", { name: group }).or(page.getByRole("group", { name: group })).getByText(name, { exact: true }).click();
  await pick("Place of the page and the menu bar", "Left");
  await expect.poll(async () => (await box(page, panel)).x).toBeLessThan(120);
  await page.getByLabel("Text of the note").fill("Welcome!\nFiles are deleted after a week.");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(page.getByRole("contentinfo")).toContainText("Welcome!");

  const visitor = await (await browser.newContext({ viewport: { width: 1280, height: 860 } })).newPage();
  await visitor.goto(`${ready.url}/s/nothing`);
  await expect(visitor.getByRole("contentinfo")).toContainText("Files are deleted after a week.");
  expect((await box(visitor, panel)).x).toBeLessThan(120);
  await visitor.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page: visitor }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => v.id)).toEqual([]);

  await pick("Place of the page and the menu bar", "Right");
  await page.getByRole("switch", { name: "Note at the bottom" }).click();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(page.getByRole("contentinfo")).toHaveCount(0);
  const [one, two] = [await box(page, panel), await box(page, dock)];
  expect(one.x + one.width).toBeGreaterThan(1160);
  expect(Math.abs(one.x + one.width - (two.x + two.width))).toBeLessThan(2);
  // On a phone, there is only one place.
  await page.setViewportSize({ width: 390, height: 800 });
  await expect.poll(async () => (await box(page, panel)).x).toBeLessThan(20);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});

test("the theme of the admin counts until somebody chooses another one", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/settings/appearance`);
  await page.getByRole("radiogroup", { name: "Theme" }).or(page.getByRole("group", { name: "Theme" })).getByText("Dark", { exact: true }).click();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  const guest = await (await browser.newContext({ colorScheme: "light" })).newPage();
  await signIn(guest, ready.url);
  const theme = guest.locator("html");
  await expect(theme).toHaveAttribute("data-theme", "dark");
  await guest.goto(`${ready.url}/account`);
  const own = guest.getByRole("radiogroup", { name: "Theme" }).or(guest.getByRole("group", { name: "Theme" }));
  await own.getByText("System", { exact: true }).click();
  await expect(theme).toHaveAttribute("data-theme", "light");
  await guest.reload();
  await expect(theme).toHaveAttribute("data-theme", "light");
});

test("changing the tab moves the panel without a jump", async ({ page, ready }) => {
  await page.getByRole("button", { name: "Choose a folder" }).waitFor();
  const tab = (name: string) => page.getByRole("navigation", { name: "Main pages" }).getByRole("link", { name });
  // The first visit also loads the page.
  for (const name of ["Links", "Upload"]) {
    await tab(name).click();
    await page.waitForTimeout(700);
  }
  await page.evaluate(() => {
    const place = () => document.querySelector("main [class*=_panel_]")!.getBoundingClientRect();
    const film = [place()];
    (window as any).film = film;
    const start = performance.now();
    const step = () => {
      film.push(place());
      if (performance.now() - start < 1200) requestAnimationFrame(step);
    };
    requestAnimationFrame(step);
  });
  await tab("Links").click();
  await page.waitForTimeout(1300);
  const film = await page.evaluate(() => (window as any).film.map((r: DOMRect) => [r.x, r.y, r.width]) as number[][]);
  const step = (k: number) => Math.max(...film.slice(1).map((frame, i) => Math.abs(frame[k] - film[i][k])));
  expect(film.at(-1)![2] - film[0][2], "narrow, then wide").toBeGreaterThan(250);
  // It used to be all at once: 300 pixels wider and 160 higher. A busy computer may skip some frames.
  expect(step(2)).toBeLessThan(150);
  expect(step(1)).toBeLessThan(80);
  void ready;
});

test("what others send can be opened, also while it is on its way", async ({ page, ready }) => {
  const cookie = (await page.context().cookies()).map((c) => `${c.name}=${c.value}`).join(";");
  const request = await ready.call("POST", "/requests", { title: "Photos of the party" }, cookie).then((answer) => answer.json());
  const slug = request.url.split("/").pop();
  const mib = 1 << 20;
  const send = (path: string, sender: string) => ready.call("POST", `/requests/${slug}/shares`, { files: [{ path, size: 2 * mib }], sender, message: "Have fun" }).then((answer) => answer.json());
  await page.goto(`${ready.url}/links/requests`);
  await page.getByRole("link", { name: /^Photos of the party/ }).click();
  await expect(page.getByText("Nothing has arrived yet")).toBeVisible();

  const upload = await send("dance.txt", "Kim");
  const row = page.getByRole("list", { name: "Received" }).getByRole("link");
  await expect(row).toContainText("0 % arrived", { timeout: 10_000 });
  // Half of the file, with the hash that the server asks for
  const hash = async (bytes: Uint8Array<ArrayBuffer>) => (await import("hash-wasm")).blake3(bytes);
  const part = async (n: number) => {
    const bytes = new Uint8Array(mib).fill(65);
    const answer = await fetch(`${ready.url}/api/v1/uploads/${upload.files[0].id}/parts/${n}`, { method: "PUT", headers: { authorization: `Bearer ${upload.upload_token}`, "part-hash": await hash(bytes) }, body: bytes });
    expect(answer.status).toBe(200);
  };
  await part(0);
  await expect(row).toContainText("50 % arrived");
  await row.click();
  await expect(page.getByText("Kim sent you 1 file")).toBeVisible();
  await expect(page.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "50");
  await part(1);
  await fetch(`${ready.url}/api/v1/shares/${upload.id}/complete`, { method: "POST", headers: { authorization: `Bearer ${upload.upload_token}` } });
  // The page goes on by itself.
  await expect(page.getByRole("heading", { name: "Files", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "Look at dance.txt" }).click();
  await expect(page.getByRole("dialog").getByText(/^A{100}/)).toBeVisible();
  await page.keyboard.press("Escape");
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("link", { name: "Download dance.txt" }).click()]);
  expect(download.suggestedFilename()).toBe("dance.txt");
});

test("a lost password comes back, with a link or with the log", async ({ page, browser, ready }) => {
  const cookie = (await page.context().cookies()).map((c) => `${c.name}=${c.value}`).join(";");
  const invite = await ready.call("POST", "/admin/invites", {}, cookie).then((answer) => answer.json());
  await ready.call("POST", "/invites/accept", { token: invite.token, name: "Sam", password: PASSWORD });
  await page.goto(`${ready.url}/settings/users`);
  await page.getByRole("button", { name: "Change Sam" }).click();
  await page.getByRole("button", { name: "Make link" }).click();
  const link = await page.getByText(/\/reset#bsr_/).innerText();
  const sam = await (await browser.newContext()).newPage();
  await sam.goto(link);
  await sam.getByLabel("New password").fill("another long password");
  await sam.getByRole("button", { name: "Set password and sign in" }).click();
  await expect(sam.getByRole("heading", { name: "Share files" })).toBeVisible();
  await expect(sam.getByRole("link", { name: "Settings" })).toHaveCount(0);

  const alex = await (await browser.newContext()).newPage();
  await alex.goto(ready.url);
  await alex.getByRole("button", { name: "I cannot sign in" }).click();
  await alex.getByRole("button", { name: "Write a code into the log" }).click();
  await expect.poll(() => ready.log).toMatch(/new admin password is:\s+\S+/);
  expect(ready.log).toContain("Admins: Alex");
  await alex.getByLabel("Code from the log").fill(/new admin password is:\s+(\S+)/.exec(ready.log)![1]);
  await alex.getByLabel("Name").fill("Alex");
  await alex.getByLabel("New password").fill("found it again");
  await alex.getByRole("button", { name: "Set password and sign in" }).click();
  await expect(alex.getByRole("link", { name: "Settings" })).toBeVisible();
});
