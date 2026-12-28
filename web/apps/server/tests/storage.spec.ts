import { existsSync, mkdirSync, readdirSync, rmSync } from "node:fs";
import http from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { choose, file, linkOn, Server, signIn, test as base } from "./server";

/** A server with two disks, and a storage that keeps everything in memory */
const test = base.extend<{ home: Server; storage: { url: string; objects: Map<string, Buffer> } }>({
  home: async ({ page }, run) => {
    const server = new Server();
    // Without its folder, a disk counts as not connected.
    mkdirSync(join(server.folder, "second"));
    await server.start({ BULKFERRY_FILES_2: join(server.folder, "second"), BULKFERRY_FILES_NAME: "Small disk", BULKFERRY_FILES_2_NAME: "Large disk" });
    await server.setUp();
    await signIn(page, server.url);
    await run(server);
    await server.kill();
    rmSync(server.folder, { recursive: true, force: true, maxRetries: 5 });
  },
  storage: async ({}, run) => {
    const objects = new Map<string, Buffer>();
    const listener = http.createServer(async (request, answer) => {
      const body: Buffer[] = [];
      for await (const chunk of request) body.push(chunk);
      const name = request.url ?? "";
      if (!request.headers.authorization?.includes("Credential=good/")) return answer.writeHead(403).end("<Error><Code>InvalidAccessKeyId</Code></Error>");
      if (request.method === "PUT") objects.set(name, Buffer.concat(body));
      if (request.method === "DELETE") objects.delete(name);
      if (request.method !== "GET") return answer.writeHead(200).end();
      const found = objects.get(name);
      if (!found) return answer.writeHead(404).end("<Error><Code>NoSuchKey</Code></Error>");
      const [from, to] = (request.headers.range ?? "bytes=0-").slice(6).split("-").map(Number);
      answer.writeHead(206).end(found.subarray(from, to + 1));
    });
    await new Promise<void>((resolve) => listener.listen(0, "127.0.0.1", resolve));
    await run({ url: `http://127.0.0.1:${(listener.address() as AddressInfo).port}`, objects });
    listener.closeAllConnections();
    listener.close();
  },
});

const clean = async (page: Page) => {
  await page.waitForTimeout(500);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
  expect.soft(violations.map((v) => `${page.url()}: ${v.id} ${v.nodes.map((n) => n.target).join(" ")}`)).toEqual([]);
};

async function upload(page: Page, ...files: ReturnType<typeof file>[]) {
  await page.goto(new URL("/", page.url()).href);
  await choose(page, ...files);
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByRole("heading", { name: "Your link is ready" }).waitFor();
  return linkOn(page);
}

const links = (server: Server, folder: string) => (existsSync(join(server.folder, folder)) ? readdirSync(join(server.folder, folder)) : []);

test("a file that is here already is not sent again", async ({ page, ready }) => {
  await page.goto(ready.url);
  const film = file("film.mp4", 20_000_000);
  await upload(page, film);
  let sent = 0;
  page.on("request", (request) => {
    if (/\/parts\/\d+$/.test(request.url())) sent++;
  });
  const other = await upload(page, { ...film, name: "again.mp4" }, file("note.txt", 5));
  expect(sent, "only the note").toBe(1);
  await page.goto(other);
  await expect(page.getByText("again.mp4")).toBeVisible();
  const { files } = await (await page.request.get(`${ready.url}/api/v1/shares/${other.split("/").pop()}`)).json();
  const got = await page.request.get(`${other}/file/${files[0].id}`);
  expect((await got.body()).equals(film.buffer)).toBe(true);
  // The same size, but something else in it
  sent = 0;
  await upload(page, file("different.mp4", 20_000_000, 8));
  expect(sent).toBeGreaterThan(0);
});

test("files that are there already follow to the new disk", async ({ page, home }) => {
  const link = await upload(page, file("a.txt", 5000));
  await page.goto(`${home.url}/settings/storage`);
  await expect(page.getByRole("heading", { name: "Files that are there already" })).toHaveCount(0);
  await page.getByRole("combobox", { name: "Disk" }).click();
  await page.getByRole("option", { name: "Large disk" }).click();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByText("1 file, 5.0 KB in other places")).toBeVisible();
  await clean(page);
  expect(links(home, "second")).toHaveLength(0);
  await page.getByRole("button", { name: "Move them" }).click();
  await expect(page.getByRole("heading", { name: "Files that are there already" })).toHaveCount(0, { timeout: 15_000 });
  expect(links(home, "second")).toHaveLength(1);
  await expect.poll(() => links(home, "files")).toHaveLength(0);
  await page.goto(link);
  await expect(page.getByText("a.txt")).toBeVisible();
});

test("an S3 storage is connected, used and removed", async ({ page, home, storage }) => {
  await page.goto(`${home.url}/settings/storage`);
  await page.getByRole("button", { name: "Connect a storage" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Address").fill(storage.url);
  await dialog.getByLabel("Bucket").fill("my-bucket");
  await dialog.getByLabel("Access key").fill("bad");
  await dialog.getByRole("textbox", { name: "Secret key" }).fill("secret");
  await dialog.getByRole("button", { name: "Test and save" }).click();
  await expect(dialog.getByText("The storage does not know this access key")).toBeVisible();
  await clean(page);
  await dialog.getByLabel("Access key").fill("good");
  await dialog.getByRole("button", { name: "Test and save" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("my-bucket", { exact: true })).toBeVisible();
  expect(storage.objects.size, "the test left nothing behind").toBe(0);

  await page.getByRole("combobox", { name: "Disk" }).click();
  await page.getByRole("option", { name: "S3, my-bucket" }).click();
  await expect(page.getByText(/Uploads arrive on the first disk/)).toBeVisible();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await clean(page);
  const link = await upload(page, file("far away.bin", 3000));
  await expect.poll(() => storage.objects.size).toBe(1);
  await page.goto(link);
  const [got] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: /Download/ }).click()]);
  expect(await got.failure()).toBeNull();

  await page.goto(`${home.url}/settings/storage`);
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).last().click();
  await expect(page.getByText("New files still go there. Choose another place for them first")).toBeVisible();
  await page.setViewportSize({ width: 360, height: 800 });
  expect(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth)).toBeLessThanOrEqual(0);
});
