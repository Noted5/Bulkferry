import { readFileSync } from "node:fs";
import { join } from "node:path";
import { deflateSync } from "node:zlib";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { choose, file, linkOn, test } from "./server";

/** A real picture in one colour */
function png(width: number, height: number, colour: [number, number, number]) {
  const table = Array.from({ length: 256 }, (_, n) => [...Array(8)].reduce((c) => (c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1), n) >>> 0);
  const crc = (data: Buffer) => (data.reduce((c, b) => table[(c ^ b) & 255] ^ (c >>> 8), 0xffffffff) ^ 0xffffffff) >>> 0;
  const chunk = (name: string, data: Buffer) => {
    const body = Buffer.concat([Buffer.from(name), data]);
    const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
    size.writeUInt32BE(data.length);
    sum.writeUInt32BE(crc(body));
    return Buffer.concat([size, body, sum]);
  };
  const head = Buffer.alloc(13);
  head.writeUInt32BE(width, 0);
  head.writeUInt32BE(height, 4);
  head.set([8, 2, 0, 0, 0], 8);
  const row = Buffer.concat([Buffer.from([0]), Buffer.from(Array.from({ length: width }, () => colour).flat())]);
  return Buffer.concat([Buffer.from("\x89PNG\r\n\x1a\n", "latin1"), chunk("IHDR", head), chunk("IDAT", deflateSync(Buffer.concat(Array(height).fill(row)))), chunk("IEND", Buffer.alloc(0))]);
}

const real = (name: string, buffer: Buffer<ArrayBuffer>) => ({ ...file(name, 0), buffer });
const PDF = `%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]>>endobj
trailer<</Root 1 0 R>>`;

async function makeLink(page: Page, ...files: ReturnType<typeof real>[]) {
  await choose(page, ...files);
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
  return linkOn(page);
}

test("every kind of preview shows, and pictures come as a gallery", async ({ page, ready }) => {
  const film = await page.evaluate(async () => {
    const canvas = Object.assign(document.createElement("canvas"), { width: 160, height: 90 });
    const context = canvas.getContext("2d")!;
    // Now and then, Chrome records a film without pictures. That is no fault of the preview, so it gets another try.
    for (let round = 0; round < 10; round++) {
      const recorder = new MediaRecorder(canvas.captureStream(20), { mimeType: "video/webm" });
      const chunks: Blob[] = [];
      recorder.ondataavailable = (event) => chunks.push(event.data);
      recorder.start();
      for (let i = 0; i < 15; i++) {
        context.fillStyle = `hsl(${i * 20} 80% 50%)`;
        context.fillRect(0, 0, 160, 90);
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
      await new Promise((resolve) => {
        recorder.onstop = resolve;
        recorder.stop();
      });
      const film = new Blob(chunks);
      // Without pictures, only the head of the file is there.
      if (film.size > 200) return [...new Uint8Array(await film.arrayBuffer())];
    }
    throw new Error("Chrome cannot record a film");
  });
  const sound = readFileSync(join(import.meta.dirname, "../../../../assets/sounds/sent.wav"));
  const link = await makeLink(
    page,
    real("1 red.png", png(1200, 800, [200, 40, 40])),
    real("2 blue.png", png(300, 900, [40, 60, 200])),
    real("3 film.webm", Buffer.from(film)),
    real("4 sound.wav", sound),
    real("5 paper.pdf", Buffer.from(PDF)),
    real("6 page.html", Buffer.from("<script>document.title='hacked'</script><h1>Hello</h1>")),
    real("7 broken.jpg", Buffer.from("this is no picture")),
    real("8 data.bin", Buffer.from("x")),
  );
  const complaints: string[] = [];
  page.on("console", (message) => message.type() === "error" && complaints.push(message.text()));
  await page.goto(link);
  await expect(page.getByRole("button", { name: "Look at 8 data.bin" })).toHaveCount(0);
  await page.getByRole("button", { name: "Look at 1 red.png" }).click();
  const viewer = page.getByRole("dialog");
  const next = () => page.keyboard.press("ArrowRight");
  const picture = viewer.getByRole("img", { name: "1 red.png" });
  await expect(picture).toBeVisible();
  await expect.poll(() => picture.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(1200);
  await next();
  await expect(viewer.getByRole("img", { name: "2 blue.png" })).toBeVisible();
  await next();
  await expect.poll(() => viewer.locator("video").evaluate((v: HTMLVideoElement) => v.videoWidth)).toBe(160);
  await next();
  await expect.poll(() => viewer.locator("audio").evaluate((a: HTMLAudioElement) => a.duration)).toBeGreaterThan(0.1);
  await next();
  await expect(viewer.locator("iframe")).toBeVisible();
  await next();
  await expect(viewer.getByText("<h1>Hello</h1>")).toBeVisible();
  await expect(page).not.toHaveTitle("hacked");
  await next();
  await expect(viewer.getByText("This browser cannot show this file")).toBeVisible();
  await expect(viewer.getByRole("button", { name: "Next file" })).toBeDisabled();
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => v.id)).toEqual([]);
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);

  await page.getByRole("radio", { name: "Pictures" }).or(page.getByRole("button", { name: "Pictures" })).first().click();
  const small = page.getByRole("list", { name: "Pictures" }).locator("img");
  // The sender's browser made small ones of the two real pictures. The broken one is small enough to be tried itself.
  await expect(small.first()).toHaveAttribute("src", /\/thumb\//);
  await expect.poll(() => small.first().evaluate((img: HTMLImageElement) => img.naturalWidth)).toBe(640);
  expect(complaints.filter((text) => !text.includes("404"))).toEqual([]);

  const html = await (await page.request.get(link)).text();
  expect(html).toMatch(/property="og:image" content="http[^"]+\/thumb\/\w+"/);
  expect(html).toContain('content="8 files');
  void ready;
});

test("pasting, a QR code, replacing a file and bringing it back, and a copy", async ({ page, ready }) => {
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.items.add(new File(["not really a picture"], "image.png", { type: "image/png" }));
    dispatchEvent(new ClipboardEvent("paste", { clipboardData: data }));
  });
  await expect(page.getByText(/^Pasted picture 20.*\.png$/)).toBeVisible();
  await page.getByRole("button", { name: /Remove Pasted/ }).click();
  await expect(page.getByRole("button", { name: "Create link" })).toHaveCount(0);
  await makeLink(page, file("plan.txt", 100), file("list.txt", 50));
  await page.getByRole("button", { name: "QR code" }).last().click();
  await expect(page.getByRole("dialog").getByRole("img", { name: "QR code" })).toBeVisible();
  await page.keyboard.press("Escape");

  await page.getByRole("link", { name: "Links" }).click();
  await page.getByRole("link", { name: /^plan.txt/ }).click();
  const chooser = page.waitForEvent("filechooser");
  await page.getByRole("button", { name: "Add or replace files" }).click();
  await (await chooser).setFiles([file("plan.txt", 9000), file("extra.txt", 10)]);
  await expect(page.getByText("3 files, 9.1 KB")).toBeVisible();
  await expect(page.getByRole("heading", { name: "Old versions and removed files" })).toBeVisible();
  await page.getByRole("button", { name: "Bring back plan.txt" }).click();
  await expect(page.getByText("3 files, 160 bytes")).toBeVisible();
  await page.getByRole("button", { name: "Remove extra.txt" }).click();
  await expect(page.getByText("2 files, 150 bytes")).toBeVisible();

  await page.getByRole("textbox", { name: "Title" }).fill("Our plan");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("heading", { name: "Our plan" })).toBeVisible();
  const before = page.url();
  await page.getByRole("button", { name: "Copy as a new link" }).click();
  await expect(page).not.toHaveURL(before);
  // The page before has the same title and needs a moment to fade out.
  await expect(page.getByRole("heading", { name: "Our plan" })).toHaveCount(1);
  await page.getByRole("link", { name: "All links" }).last().click();
  await expect(page.getByRole("link", { name: /^Our plan/ })).toHaveCount(2);
  void ready;
});

test("others send files without an account, and get no link", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/links/requests`);
  await page.getByRole("button", { name: "New link for receiving" }).click();
  await page.getByLabel("What do you need?").fill("Photos of the party");
  await page.getByLabel("Number of uploads").fill("1");
  await page.getByRole("button", { name: "Create link" }).click();
  const link = (await page.locator('a[href*="/r/"]').last().getAttribute("href"))!;
  const guest = await (await browser.newContext({ viewport: { width: 390, height: 800 } })).newPage();
  await guest.goto(link);
  await expect(guest.getByText("Alex asks you for files")).toBeVisible();
  await expect(guest.getByRole("navigation")).toHaveCount(0);
  await choose(guest, real("cake.png", png(50, 50, [250, 200, 200])));
  await guest.getByLabel("Your name").fill("Kim");
  await guest.getByRole("button", { name: "Send files" }).click();
  await expect(guest.getByRole("heading", { name: "Alex has your files" })).toBeVisible();
  expect(await guest.content()).not.toContain("/s/");
  await guest.reload();
  await expect(guest.getByRole("heading", { name: "This link takes no more files" })).toBeVisible();

  await page.goto(`${ready.url}/links`);
  await expect(page.getByRole("listitem").filter({ hasText: "Photos of the party" })).toContainText("From Kim");
  await expect(page.getByText("Received", { exact: true })).toBeVisible();
});

test("the look, legal texts and statistics", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/settings/appearance`);
  for (const [i, colour] of ([[180, 200, 220], [220, 200, 180]] as [number, number, number][]).entries()) {
    const chooser = page.waitForEvent("filechooser");
    await page.getByRole("button", { name: "Add picture" }).click();
    await (await chooser).setFiles(real(`${i}.png`, png(64, 40, colour)));
    await expect(page.getByRole("button", { name: `Remove picture ${i + 1}` })).toBeVisible();
  }
  await page.getByRole("radio", { name: "Dark" }).or(page.getByRole("button", { name: "Dark" })).first().click();
  await page.getByRole("combobox", { name: "Change the picture" }).click();
  await page.getByRole("option", { name: "Every 10 seconds" }).click();
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await page.goto(`${ready.url}/settings/legal`);
  await page.getByRole("textbox", { name: "Imprint" }).fill("Alex Example\nmail@example.com");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();

  const visitor = await (await browser.newContext({ colorScheme: "light" })).newPage();
  await visitor.goto(`${ready.url}/s/nothing`);
  await expect(visitor.locator("html")).toHaveAttribute("data-theme", "dark");
  await expect(visitor.getByRole("button", { name: "Stop the changing background" })).toBeVisible();
  await expect(visitor.getByRole("link", { name: "Privacy" })).toHaveCount(0);
  await visitor.getByRole("link", { name: "Imprint" }).click();
  await expect(visitor.getByRole("link", { name: "mail@example.com" })).toBeVisible();

  await page.goto(ready.url);
  await makeLink(page, file("a.bin", 5_000_000));
  await page.goto(`${ready.url}/settings/statistics`);
  await expect(page.getByRole("heading", { name: "Stored" })).toBeVisible();
  await expect(page.getByText("No file is there twice.")).toBeVisible();
  await expect(page.locator("main")).toContainText("in 30 days");
});
