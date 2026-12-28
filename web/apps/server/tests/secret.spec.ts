import { readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { crc32, deflateSync } from "node:zlib";
import AxeBuilder from "@axe-core/playwright";
import { type Browser, expect, type Page } from "@playwright/test";
import { choose, type file, linkOn, PASSWORD, type Server, signIn, test } from "./server";

/** Bytes without a pattern, but the same every time */
function noise(size: number, seed: number) {
  const data = Buffer.alloc(size);
  for (let i = 0, x = seed; i < size; i++) {
    x = (Math.imul(x, 1_103_515_245) + 12_345) >>> 0;
    data[i] = x >>> 16;
  }
  return data;
}

/** A small red picture */
function png() {
  const part = (kind: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(kind), data]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(crc32(body));
    return Buffer.concat([size, body, sum]);
  };
  const row = Buffer.concat([Buffer.from([0]), Buffer.alloc(40 * 3).fill(Buffer.from([220, 30, 30]))]);
  const head = Buffer.from([0, 0, 0, 40, 0, 0, 0, 40, 8, 2, 0, 0, 0]);
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), part("IHDR", head), part("IDAT", deflateSync(Buffer.concat(Array(40).fill(row)))), part("IEND", Buffer.alloc(0))]);
}

const named = (name: string, buffer: Buffer<ArrayBuffer>) => ({ name, mimeType: "application/octet-stream", buffer });

/** What is in a zip, read from the list at its end */
function unzip(zip: Buffer): Map<string, Buffer> {
  const found = new Map<string, Buffer>();
  const end = zip.lastIndexOf(Buffer.from("PK\x05\x06"));
  let at = zip.readUInt32LE(end + 16);
  for (let i = zip.readUInt16LE(end + 10); i > 0; i--) {
    const [crc, size, name, extra] = [zip.readUInt32LE(at + 16), zip.readUInt32LE(at + 24), zip.readUInt16LE(at + 28), zip.readUInt16LE(at + 30)];
    const head = zip.readUInt32LE(at + 42);
    const start = head + 30 + zip.readUInt16LE(head + 26) + zip.readUInt16LE(head + 28);
    const data = zip.subarray(start, start + size);
    expect(crc32(data)).toBe(crc);
    found.set(zip.subarray(at + 46, at + 46 + name).toString(), data);
    at += 46 + name + extra;
  }
  expect(at).toBe(end);
  return found;
}

const files = (server: Server) =>
  readdirSync(join(server.folder, "files"), { recursive: true, encoding: "utf8" })
    .map((name) => join(server.folder, "files", name))
    .filter((name) => statSync(name).isFile());

async function makeLink(page: Page, ...chosen: ReturnType<typeof file>[]) {
  await choose(page, ...chosen);
  await page.getByRole("switch", { name: "End-to-end encryption" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
  await expect(page.getByText("Copy the whole link now")).toBeVisible();
  return linkOn(page);
}

const visit = async (browser: Browser, url: string) => {
  const page = await (await browser.newContext({ acceptDownloads: true })).newPage();
  await page.goto(url);
  return page;
};

async function saved(page: Page, click: () => Promise<void>) {
  const [download] = await Promise.all([page.waitForEvent("download"), click()]);
  return { name: download.suggestedFilename(), data: readFileSync(await download.path()) };
}

const accessible = async (page: Page) => {
  // A page that still fades in has too little contrast.
  await page.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
};

test("only the whole link opens encrypted files", async ({ page, ready, browser }) => {
  const [film, picture, words] = [noise(20_000_003, 1), png(), Buffer.from("Meet me at the harbour. Ä")];
  await choose(page, named("Diary 2026.txt", words), named("sunset.png", picture), named("film.bin", film), named("empty.dat", Buffer.alloc(0)));
  await page.getByRole("switch", { name: "End-to-end encryption" }).click();
  await page.getByRole("button", { name: "Add", exact: true }).click();
  await page.getByLabel("Title", { exact: true }).fill("Our secret trip");
  await page.getByLabel("Message", { exact: true }).fill("Do not tell Kim");
  await page.getByRole("button", { name: "Done" }).click();
  await accessible(page);
  const asked: string[] = [];
  page.on("request", (request) => asked.push(`${request.url()} ${request.postData() ?? ""}`));
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
  const url = await linkOn(page);
  const [open, secret] = url.split("#");
  expect(secret).toMatch(/^[\w-]{22}$/);
  await page.getByRole("button", { name: "QR code" }).last().click();
  await expect(page.getByRole("dialog").getByRole("img", { name: "QR code" })).toBeVisible();
  expect(asked.filter((one) => one.includes(secret))).toEqual([]);

  // Nothing readable is on the disk, neither in the files nor in the database.
  const stored = [...files(ready), ...["bulkferry.db", "bulkferry.db-wal"].map((name) => join(ready.folder, "data", name))].map((name) => readFileSync(name));
  for (const word of ["harbour", "Diary", "sunset", "secret trip", "tell Kim", secret, film.subarray(5_000_000, 5_000_020)]) {
    expect(stored.some((data) => data.includes(word as string)), String(word).slice(0, 12)).toBe(false);
  }

  const visitor = await visit(browser, url);
  const heard: string[] = [];
  visitor.on("request", (request) => heard.push(request.url()));
  await expect(visitor.getByRole("heading", { name: "Our secret trip" })).toBeVisible();
  await expect(visitor.getByText("Do not tell Kim")).toBeVisible();
  await expect(visitor.getByText(/4 files, 20(\.\d)? MB/)).toBeVisible();
  await accessible(visitor);
  await visitor.getByRole("button", { name: "Look at sunset.png" }).click();
  await expect.poll(() => visitor.getByRole("img", { name: "sunset.png" }).evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(40);
  await visitor.keyboard.press("ArrowLeft");
  await expect(visitor.getByText("Meet me at the harbour. Ä")).toBeVisible();
  await visitor.getByRole("button", { name: "Close" }).click();
  const one = await saved(visitor, () => visitor.getByRole("button", { name: "Download film.bin" }).click());
  expect(one.name).toBe("film.bin");
  expect(one.data.equals(film)).toBe(true);
  await expect(visitor.getByText("Everything is saved.")).toBeVisible();
  const all = await saved(visitor, () => visitor.getByRole("button", { name: /^Download all/ }).click());
  expect(all.name).toBe("Our secret trip.zip");
  const zip = unzip(all.data);
  expect([...zip.keys()]).toEqual(["Diary 2026.txt", "sunset.png", "film.bin", "empty.dat"]);
  expect(zip.get("film.bin")!.equals(film) && zip.get("Diary 2026.txt")!.equals(words) && zip.get("empty.dat")!.length === 0).toBe(true);
  expect(heard.filter((address) => address.split("#")[0].includes(secret))).toEqual([]);
  // The pictures did not count, and the zip counts as one.
  await page.goto(`${ready.url}/links`);
  await expect(page.getByText("2 downloads")).toBeVisible();

  const lost = await visit(browser, open);
  await expect(lost.getByRole("heading", { name: "A part of the link is missing" })).toBeVisible();
  await lost.goto(`${open}#AAAAAAAAAAAAAAAAAAAAAA`);
  await expect(lost.getByRole("heading", { name: "The key in this link is wrong" })).toBeVisible();
  await accessible(lost);
});

test("a changed file is noticed, and the owner keeps the key", async ({ page, ready, browser }) => {
  await ready.call("PUT", "/admin/settings", { ...(await settings(page)), max_share_size: 50_000_000 }, await cookie(page));
  const url = await makeLink(page, named("plan.pdf", noise(3_000_000, 2)));
  // The browser that made it knows the name and the whole link. Another one does not.
  await page.goto(`${ready.url}/links`);
  await page.getByRole("link", { name: /^plan.pdf/ }).click();
  expect(await linkOn(page)).toBe(url);
  await expect(page.getByRole("button", { name: "Add or replace files" })).toHaveCount(0);
  await page.getByRole("button", { name: "Copy as a new link" }).click();
  await expect.poll(() => linkOn(page)).not.toBe(url);
  const copy = await linkOn(page);
  expect(copy.split("#")[1]).toBe(url.split("#")[1]);
  const other = await (await browser.newContext()).newPage();
  await signIn(other, ready.url);
  await other.goto(`${ready.url}/links`);
  await expect(other.getByText("Encrypted link").first()).toBeVisible();
  await other.getByRole("link", { name: /^Encrypted link/ }).first().click();
  await expect(other.getByText("The whole link is not here")).toBeVisible();

  const visitor = await visit(browser, copy);
  const whole = await saved(visitor, () => visitor.getByRole("button", { name: /^Download/ }).last().click());
  expect(whole.data.equals(noise(3_000_000, 2))).toBe(true);
  // Some private windows allow no helper. Then the page puts the file together itself, and shows no previews.
  const alone = await (await browser.newContext({ acceptDownloads: true, serviceWorkers: "block" })).newPage();
  await alone.goto(copy);
  await expect(alone.getByText("plan.pdf")).toBeVisible();
  await expect(alone.getByRole("button", { name: "Look at plan.pdf" })).toHaveCount(0);
  const own = await saved(alone, () => alone.getByRole("button", { name: /^Download/ }).last().click());
  expect(own.name).toBe("plan.pdf");
  expect(own.data.equals(noise(3_000_000, 2))).toBe(true);
  // Somebody with access to the disk changes one byte in the middle. Both links share this file.
  const name = files(ready)[0];
  const data = readFileSync(name);
  data[1_500_000] ^= 1;
  writeFileSync(name, data);
  await visitor.reload();
  await visitor.getByRole("button", { name: /^Download/ }).last().click();
  await expect(visitor.getByText("The files were changed on the server")).toBeVisible();

  // After signing out, the next person finds nothing.
  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Sign out", exact: true }).first().click();
  await expect(page.getByRole("button", { name: "Sign in", exact: true })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("bulkshare.secrets"))).toBeNull();
});

test("an encrypted upload goes on after a reload", async ({ page, line, ready, browser }) => {
  const film = join(ready.folder, "film.bin");
  const data = noise(26_000_000, 3);
  writeFileSync(film, data);
  await page.goto(line.url);
  await page.locator("input[type=file]").first().setInputFiles(film);
  await page.getByRole("switch", { name: "End-to-end encryption" }).click();
  await page.getByRole("button", { name: "Create link" }).click();
  const url = await linkOn(page);
  // Visitors see the names while the upload is still running.
  const visitor = await visit(browser, url.replace(line.url, ready.url));
  await expect(visitor.getByText("film.bin")).toBeVisible();
  const slug = url.split("#")[0].split("/").pop();
  await expect.poll(async () => (await page.request.get(`${ready.url}/api/v1/shares/${slug}`).then((r) => r.json())).received, { timeout: 30_000 }).toBeGreaterThan(17_000_000);
  page.on("dialog", (dialog) => dialog.accept());
  await page.reload();
  await expect(page.getByRole("heading", { name: "Unfinished upload" })).toBeVisible();
  await expect(page.getByText("film.bin")).toBeVisible();
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Choose the files" }).click();
  await (await chooser).setFiles(film);
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible({ timeout: 30_000 });
  expect(await linkOn(page)).toBe(url);
  const whole = await saved(visitor, () => visitor.getByRole("button", { name: /^Download/ }).last().click());
  expect(whole.data.equals(data)).toBe(true);
});

async function cookie(page: Page) {
  return (await page.context().cookies()).map(({ name, value }) => `${name}=${value}`).join("; ");
}
const settings = async (page: Page) => (await page.request.get(`${new URL(page.url()).origin}/api/v1/admin/settings`).then((r) => r.json())).settings;

test("the key survives signing in", async ({ page, ready, browser }) => {
  const url = await makeLink(page, named("for members.txt", Buffer.from("hello")));
  const { shares } = await page.request.get(`${ready.url}/api/v1/shares`).then((r) => r.json());
  await page.request.patch(`${ready.url}/api/v1/shares/${shares[0].id}`, { headers: { origin: ready.url }, data: { audience: "users" } });
  const guest = await visit(browser, url);
  await guest.getByRole("button", { name: "Sign in" }).click();
  await guest.getByLabel("Name").fill("Alex");
  await guest.getByRole("textbox", { name: "Password" }).fill(PASSWORD);
  await guest.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(guest.getByText("for members.txt")).toBeVisible();
  expect(guest.url()).toBe(url);
});
