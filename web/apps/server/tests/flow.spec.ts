import { mkdirSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { devices, expect } from "@playwright/test";
import { choose, file, linkOn, PASSWORD, test } from "./server";

test("a new server is set up in the browser", async ({ page, server }) => {
  await page.goto(server.url);
  await expect(page.getByText("Not encrypted")).toBeVisible();
  await page.getByLabel("Setup code").fill("wrong-wrong");
  await page.getByLabel("Name").fill("Alex");
  await page.getByRole("textbox", { name: "Password" }).fill(PASSWORD);
  await page.getByRole("button", { name: "Create admin" }).click();
  await expect(page.getByText("This is not the setup code")).toBeVisible();
  await page.getByLabel("Setup code").fill(server.code);
  await page.getByRole("button", { name: "Create admin" }).click();
  await page.getByRole("radio", { name: "People anywhere" }).click();
  await page.getByLabel("Public address").fill("http://share.example.com");
  await page.getByRole("button", { name: "Next" }).click();
  await expect(page.getByText("must start with https://")).toBeVisible();
  await page.getByRole("radio", { name: "People in my network" }).click();
  await page.getByRole("button", { name: "Next" }).click();
  await page.getByRole("button", { name: "Finish setup" }).click();
  await expect(page.getByText("Code, works for 10 minutes")).toBeVisible();
  await page.getByRole("button", { name: "Not now" }).click();
  await expect(page.getByRole("heading", { name: "Share files" })).toBeVisible();
});

const { defaultBrowserType: _, ...phone } = devices["Pixel 7"];
for (const [kind, options] of Object.entries({ desktop: {}, phone })) {
  test.describe(kind, () => {
    test.use(options);

    test("from choosing files to downloading them, with the live page in between", async ({ page, context, line }) => {
      await page.goto(line.url);
      await choose(page, file("film.mp4", 9_000_000), file("notes.txt", 1200, 65));
      await page.getByRole("button", { name: "Add", exact: true }).click();
      await page.getByRole("textbox", { name: "Title" }).fill("Mountains");
      await page.getByRole("textbox", { name: "Message" }).fill("See you soon");
      await page.getByRole("button", { name: "Done" }).click();
      await page.getByRole("button", { name: "Create link" }).click();
      await expect(page.getByRole("heading", { name: "Uploading 2 files" })).toBeVisible();

      const visitor = await context.newPage();
      await visitor.goto(await linkOn(page));
      await expect(visitor.getByRole("heading", { name: "Alex is still uploading" })).toBeVisible();
      await expect(visitor.getByText(/Ready in/)).toBeVisible();
      await visitor.getByRole("button", { name: "Remind me" }).click();
      await expect(visitor.getByText(/You hear a sound|You get a notification/)).toBeVisible();

      // It changes by itself, without a reload.
      await visitor.evaluate(() => Object.assign(window, { same: true }));
      await expect(visitor.getByRole("heading", { name: "Mountains" })).toBeVisible({ timeout: 30_000 });
      await expect(visitor).toHaveTitle("Ready: Mountains");
      expect(await visitor.evaluate(() => "same" in window)).toBe(true);
      await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();

      const one = visitor.waitForEvent("download");
      await visitor.getByRole("link", { name: "Download notes.txt" }).click();
      expect((await one).suggestedFilename()).toBe("notes.txt");
      const all = visitor.waitForEvent("download");
      await visitor.getByRole("button", { name: /Download all/ }).click();
      expect((await all).suggestedFilename()).toBe("Mountains.zip");
      expect(await (await all).failure()).toBeNull();
    });
  });
}

test("a broken connection only pauses the upload", async ({ page, context, line }) => {
  await page.goto(line.url);
  await choose(page, file("film.mp4", 25_000_000));
  await page.getByRole("button", { name: "Create link" }).click();
  const link = (await linkOn(page)).replace(String(line.port), "PORT");
  await page.waitForTimeout(3500);
  line.cut();
  await expect(page.getByText("No connection. It goes on by itself.")).toBeVisible({ timeout: 10_000 });
  line.mend();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible({ timeout: 40_000 });
  expect(link).toContain("PORT/s/");
  await context.close();
});

test("after a reload, the same files continue the upload, and others do not", async ({ page, line, ready }) => {
  const folder = join(ready.folder, "mine");
  mkdirSync(folder);
  const day = new Date("2026-01-02T03:04:05Z");
  const make = (name: string, size: number, fill: number) => {
    writeFileSync(join(folder, name), Buffer.alloc(size, fill));
    utimesSync(join(folder, name), day, day);
    return join(folder, name);
  };
  const film = make("film.mp4", 26_000_000, 3);
  await page.goto(line.url);
  await page.locator("input[type=file]").first().setInputFiles(film);
  await page.getByRole("button", { name: "Create link" }).click();
  const link = await linkOn(page);
  // Until at least one part is safe on the server
  await expect.poll(async () => (await page.request.get(`${ready.url}/api/v1/shares/${link.split("/").pop()}`).then((r) => r.json())).received, { timeout: 30_000 }).toBeGreaterThan(17_000_000);
  page.on("dialog", (dialog) => dialog.accept());
  await page.reload();
  await expect(page.getByRole("heading", { name: "Unfinished upload" })).toBeVisible();

  const again = page.getByRole("button", { name: "Choose the files" });
  const pick = async (path: string) => {
    const chooser = page.waitForEvent("filechooser");
    await again.click();
    await (await chooser).setFiles(path);
  };
  await pick(make("other.mp4", 1000, 1));
  await expect(page.getByText("1 file missing")).toBeVisible();
  await pick(film);
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible({ timeout: 30_000 });
  expect(await linkOn(page)).toBe(link);
  const saved = await page.request.get(`${ready.url}/s/${link.split("/").pop()}/zip`);
  expect((await saved.body()).includes(Buffer.alloc(5_000_000, 3))).toBe(true);
});

test("strangers can upload if the admin allows it, and ten thousand files are no problem", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/settings/access`);
  await page.getByRole("radio", { name: "Everybody" }).click();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  const stranger = await (await browser.newContext()).newPage();
  await stranger.goto(ready.url);
  await stranger.getByRole("heading", { name: "Share files" }).waitFor();
  const took = await stranger.evaluate(async () => {
    const data = new DataTransfer();
    for (let i = 0; i < 10_000; i++) data.items.add(new File(["x"], `file ${i}.txt`, { lastModified: 1 }));
    const start = performance.now();
    const input = document.querySelector<HTMLInputElement>("input[type=file]")!;
    input.files = data.files;
    input.dispatchEvent(new Event("change", { bubbles: true }));
    while (!document.body.innerText.includes("10,000 files")) await new Promise(requestAnimationFrame);
    return performance.now() - start;
  });
  expect(took).toBeLessThan(2000);
  // Only the rows in sight exist.
  expect(await stranger.getByRole("listitem").count()).toBeLessThan(30);
  await stranger.reload();
  await choose(stranger, file("one.txt", 5));
  await stranger.getByRole("button", { name: "Create link" }).click();
  await expect(stranger.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
});

test("folders, one zip, passwords, and changing a link", async ({ page, context, ready }) => {
  const folder = join(ready.folder, "Trip");
  mkdirSync(join(folder, "day 1"), { recursive: true });
  writeFileSync(join(folder, "day 1", "a.jpg"), "a");
  writeFileSync(join(folder, "b.jpg"), "b");
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Choose a folder" }).click();
  await (await chooser).setFiles(folder);
  await page.getByRole("button", { name: "Open Trip" }).click();
  await expect(page.getByRole("button", { name: "Open day 1" })).toBeVisible();
  await page.getByRole("radio", { name: "One zip" }).or(page.getByRole("button", { name: "One zip" })).first().click();
  await page.getByRole("switch", { name: "Password" }).click();
  await page.getByRole("textbox", { name: "Password" }).fill("open sesame");
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();

  const visitor = await context.newPage();
  await visitor.goto(await linkOn(page));
  await visitor.getByRole("textbox", { name: "Password" }).fill("wrong");
  await visitor.getByRole("button", { name: "Open link" }).click();
  await expect(visitor.getByText("The password is wrong")).toBeVisible();
  await visitor.getByRole("textbox", { name: "Password" }).fill("open sesame");
  await visitor.getByRole("button", { name: "Open link" }).click();
  await expect(visitor.getByText("You get everything as one zip file.")).toBeVisible();
  await expect(visitor.getByRole("link", { name: /Download/ })).toHaveCount(0);

  await page.getByRole("link", { name: "Links" }).click();
  await page.getByRole("link", { name: /^Trip/ }).click();
  await page.getByRole("button", { name: "Withdraw", exact: true }).click();
  await page.getByRole("group").or(page.locator("main")).getByRole("button", { name: "Withdraw", exact: true }).last().click();
  await expect(page.getByText("This link is withdrawn")).toBeVisible();
  await visitor.reload();
  await expect(visitor.getByRole("heading", { name: "This link was withdrawn" })).toBeVisible();
  await page.getByRole("button", { name: "Bring link back" }).click();
  await expect(page.getByRole("heading", { name: "Options" })).toBeVisible();
  await visitor.reload();
  await expect(visitor.getByText("You get everything as one zip file.")).toBeVisible();
  await visitor.goto(`${ready.url}/s/nothing`);
  await expect(visitor.getByRole("heading", { name: "This link does not exist" })).toBeVisible();
});
