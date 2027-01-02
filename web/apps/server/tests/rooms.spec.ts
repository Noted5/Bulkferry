import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { type Browser, devices, expect, type Page } from "@playwright/test";
import { file, type Server, test } from "./server";

const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];

const visit = async (browser: Browser, url: string, options = {}) => {
  const page = await (await browser.newContext({ acceptDownloads: true, ...options })).newPage();
  await page.goto(url);
  return page;
};
const accessible = async (page: Page) => {
  // A page that still fades in has too little contrast.
  await page.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
};

/** Makes a room on the page of its owner, and returns its link. */
async function makeRoom(page: Page, server: Server, more?: () => Promise<void>) {
  await page.goto(`${server.url}/links/rooms`);
  await page.getByRole("button", { name: "New room" }).click();
  await page.getByLabel("Name of the room").fill("Trip to the sea");
  await more?.();
  await page.getByRole("button", { name: "Create room" }).click();
  await expect(page.getByText("The room is open")).toBeVisible();
  return (await page.locator('a[href*="/room/"]').last().getAttribute("href"))!;
}

async function addFiles(page: Page, name: string | undefined, ...files: ReturnType<typeof file>[] | string[]) {
  await page.locator("input[type=file]").first().setInputFiles(files);
  const sheet = page.getByRole("dialog", { name: "Add to the room" });
  if (name !== undefined) await sheet.getByLabel("Your name").fill(name);
  await sheet.getByRole("button", { name: "Add", exact: true }).click();
  await expect(sheet).toHaveCount(0);
}
const row = (page: Page, name: string) => page.getByRole("listitem").filter({ hasText: name });

test("three people fill a room together, and everybody sees it at once", async ({ page, ready, browser }) => {
  const url = await makeRoom(page, ready);
  await page.goto(url);
  const [sam, robin] = await Promise.all([visit(browser, url, phone), visit(browser, url)]);
  await expect(sam.getByRole("heading", { name: "Trip to the sea" })).toBeVisible();
  await expect(sam.getByText("A shared room of Alex.")).toBeVisible();
  await expect(sam.getByText("Nothing here yet")).toBeVisible();
  await accessible(sam);

  await Promise.all([
    addFiles(page, undefined, file("plan.txt", 1000, 1)),
    addFiles(sam, "Sam", file("IMG_1.bin", 30_000_000, 2), file("note.txt", 20, 65)),
    addFiles(robin, "Robin", file("IMG_1.bin", 2_000_000, 3)),
  ]);
  for (const one of [page, sam, robin]) {
    await expect(row(one, "IMG_1.bin")).toHaveCount(2);
    await expect(row(one, "plan.txt")).toContainText("Alex");
    await expect(row(one, "note.txt")).toContainText("Sam");
  }
  // Alex has an account here. The others only say who they are.
  await expect(row(robin, "plan.txt").getByRole("img", { name: "Has an account here" })).toBeVisible();
  await expect(row(robin, "note.txt").getByRole("img", { name: "Has an account here" })).toHaveCount(0);

  // Everybody loads everything, and looks at it.
  await sam.getByRole("button", { name: "Look at plan.txt" }).click();
  await expect(sam.getByRole("dialog")).toBeVisible();
  await sam.getByRole("button", { name: "Close preview" }).click();
  const [zip] = await Promise.all([robin.waitForEvent("download"), robin.getByRole("button", { name: /^Download all/ }).click()]);
  expect(zip.suggestedFilename()).toBe("Trip to the sea.zip");
  const bytes = readFileSync(await zip.path());
  for (const name of ["plan.txt", "note.txt", "IMG_1.bin", "IMG_1 (2).bin"]) expect(bytes.includes(name), name).toBe(true);

  // Only the own files have a button to delete them, except for the owner of the room.
  await expect(sam.getByRole("button", { name: /^Delete / })).toHaveCount(2);
  await expect(robin.getByRole("button", { name: /^Delete / })).toHaveCount(1);
  await expect(page.getByRole("button", { name: /^Delete / })).toHaveCount(4);
  await accessible(page);
  await sam.getByRole("button", { name: "Delete note.txt" }).click();
  await expect(sam.getByText("note.txt is gone for everybody")).toBeVisible();
  await accessible(sam);
  await sam.getByRole("button", { name: "Delete", exact: true }).click();
  for (const one of [sam, robin, page]) await expect(row(one, "note.txt")).toHaveCount(0);

  // The browser knows Sam again, and remembers the name.
  await sam.reload();
  await expect(sam.getByRole("button", { name: "Delete IMG_1.bin" })).toHaveCount(1);
  await sam.locator("input[type=file]").first().setInputFiles(file("more.txt", 5));
  await expect(sam.getByLabel("Your name")).toHaveValue("Sam");
  await sam.keyboard.press("Escape");

  await page.goto(`${ready.url}/links/rooms`);
  await expect(page.getByText("3 files from 3 people")).toBeVisible();
  await accessible(page);
  // Files of a room are no links.
  await page.goto(`${ready.url}/links`);
  await expect(page.getByText("IMG_1.bin")).toHaveCount(0);
  await page.goto(`${ready.url}/links/rooms`);
  await page.getByRole("button", { name: "Close Trip to the sea" }).click();
  const question = page.getByRole("group", { name: "Delete all files in it?" });
  await expect(question).toBeVisible();
  // It takes no answer in the first moment, because that could be a double click.
  await page.waitForTimeout(400);
  await question.getByRole("button", { name: "Close", exact: true }).click();
  await expect(page.getByText("Share files as a group")).toBeVisible();
  for (const one of [sam, robin]) await expect(one.getByRole("heading", { name: "This room is closed" })).toBeVisible();
});

test("a password, and a room where only people with an account add files", async ({ page, ready, browser }) => {
  const url = await makeRoom(page, ready, () => page.getByLabel("Password", { exact: true }).fill("sand castle"));
  const guest = await visit(browser, url);
  await guest.getByLabel("Password", { exact: true }).fill("wrong");
  await guest.getByRole("button", { name: "Open", exact: true }).or(guest.locator("form button[type=submit]")).first().click();
  await expect(guest.getByText("The password is wrong")).toBeVisible();
  await guest.getByLabel("Password", { exact: true }).fill("sand castle");
  await guest.keyboard.press("Enter");
  await expect(guest.getByRole("heading", { name: "Trip to the sea" })).toBeVisible();

  await page.goto(`${ready.url}/links/rooms`);
  const change = async (work: () => Promise<void>) => {
    await page.getByRole("button", { name: /^Change / }).click();
    await work();
    await page.getByRole("button", { name: "Save", exact: true }).click();
    await expect(page.getByRole("dialog")).toHaveCount(0);
  };
  await change(async () => {
    await page.getByLabel("Name of the room").fill("Two weeks at the sea");
    await page.getByRole("combobox", { name: "Who can add files" }).click();
    await page.getByRole("option", { name: "People with an account here" }).click();
  });
  // Whoever is inside sees the change without a reload.
  await expect(guest.getByRole("heading", { name: "Two weeks at the sea" })).toBeVisible();
  await expect(guest.getByText("Only people with an account here can add files.")).toBeVisible();
  await expect(guest.getByRole("button", { name: "Add files", exact: true })).toHaveCount(0);
  await accessible(guest);
  await change(() => page.getByLabel("New password").fill("another one"));
  await expect(guest.getByLabel("Password", { exact: true })).toBeVisible();
  await guest.getByLabel("Password", { exact: true }).fill("another one");
  await guest.keyboard.press("Enter");

  // Signing in leads back into the room.
  await expect(guest.getByLabel("Password", { exact: true })).toHaveCount(0);
  await guest.getByRole("button", { name: "Sign in to add files" }).click();
  await guest.getByLabel("Name").fill("Alex");
  await guest.getByRole("textbox", { name: "Password" }).fill("correct horse battery");
  await guest.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(guest.getByRole("heading", { name: "Two weeks at the sea" })).toBeVisible();
  await addFiles(guest, undefined, file("late.txt", 100));
  await expect(row(guest, "late.txt")).toBeVisible();
});

test("an upload to a room goes on while its sender is on another page", async ({ page, line, ready }) => {
  await makeRoom(page, ready);
  await page.goto(`${line.url}/links/rooms`);
  const room = page.getByRole("link", { name: /^Trip to the sea/ });
  await room.click();
  await addFiles(page, undefined, file("film.mp4", 24_000_000, 9));
  await expect(page.getByRole("progressbar")).toBeVisible();
  await page.goBack();
  await page.getByRole("link", { name: "Upload" }).click();
  // A new link would stop it, so there is no way to make one yet.
  await expect(page.getByText("They appear in the shared room when all of them are there.")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Share files" })).toBeVisible({ timeout: 30_000 });
  await page.getByRole("link", { name: "Links" }).click();
  await page.getByRole("button", { name: "Rooms" }).click();
  await room.click();
  await expect(row(page, "film.mp4")).toBeVisible();
});

test("an upload to a room that broke off goes on", async ({ page, line, ready, browser }) => {
  const url = (await makeRoom(page, ready)).replace(ready.url, line.url);
  const sam = await visit(browser, url);
  // A real file, because one without a place on the disk has another date every time.
  const large = join(ready.folder, "film.mp4");
  writeFileSync(large, Buffer.alloc(40_000_000, 9));
  await addFiles(sam, "Sam", large);
  await page.goto(url.replace(line.url, ready.url));
  await expect(page.getByText("Sam is adding 1 file")).toBeVisible();
  await expect(sam.getByRole("progressbar")).toBeVisible();
  await sam.waitForTimeout(4500);
  sam.on("dialog", (dialog) => dialog.accept());
  await sam.reload();
  await expect(sam.getByRole("heading", { name: "Unfinished upload" })).toBeVisible();
  // The own upload is not in the list of what others add.
  await expect(sam.getByText("Sam is adding")).toHaveCount(0);
  // It belongs here, and not on the page for new links.
  const other = await sam.context().newPage();
  await other.goto(line.url);
  await expect(other.getByLabel("Name")).toBeVisible();
  await other.close();
  const chooser = sam.waitForEvent("filechooser");
  await sam.getByRole("button", { name: "Choose the files" }).click();
  await (await chooser).setFiles(large);
  await expect(row(sam, "film.mp4")).toBeVisible({ timeout: 30_000 });
  await expect(row(page, "film.mp4")).toBeVisible();
  await expect(page.getByText("Sam is adding")).toHaveCount(0);
});
