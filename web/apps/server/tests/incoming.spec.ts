import { readFileSync } from "node:fs";
import AxeBuilder from "@axe-core/playwright";
import { type Browser, devices, expect, type Page } from "@playwright/test";
import { receive } from "../src/incoming/receive";
import { file, linkOn, type Server, signIn, test } from "./server";

const { defaultBrowserType: _, ...pixel } = devices["Pixel 7"];

/** Chrome on a phone, as far as a page can tell */
async function phone(browser: Browser, server: Server, signedIn = true) {
  const page = await (await browser.newContext(pixel)).newPage();
  if (signedIn) await signIn(page, server.url);
  else await page.goto(server.url);
  await ready(page);
  return page;
}
const ready = (page: Page) => expect.poll(() => page.evaluate(async () => (await navigator.serviceWorker.getRegistration("/shared"))?.active?.state)).toBe("activated");

/** What Android does when somebody chooses Bulkferry in a share menu: a form for `/shared`, sent by the app itself */
async function share(page: Page, ...files: ReturnType<typeof file>[]) {
  await page.evaluate(() => {
    document.body.insertAdjacentHTML("beforeend", '<form id="android" action="/shared" method="post" enctype="multipart/form-data"><input name="files" type="file" multiple></form>');
  });
  await page.locator("#android input").setInputFiles(files);
  await page.evaluate(() => (document.querySelector("#android") as HTMLFormElement).submit());
  await page.waitForURL((url) => url.pathname === "/");
}
const shelf = (page: Page) =>
  page.evaluate(async () => {
    const all: string[] = [];
    const place = await (await navigator.storage.getDirectory()).getDirectoryHandle("shared").catch(() => undefined);
    if (place) for await (const [id] of place.entries()) all.push(id);
    return all.length;
  });

function noise(size: number, seed: number) {
  const data = Buffer.alloc(size);
  for (let i = 0, x = seed; i < size; i++) {
    x = (Math.imul(x, 1_103_515_245) + 12_345) >>> 0;
    data[i] = x >>> 16;
  }
  return data;
}

test("files from the share menu become a link", async ({ ready: server, browser }) => {
  const page = await phone(browser, server);
  const film = { ...file("Ferien 2026 ü.mp4", 0), buffer: noise(40_000_003, 1) };
  const odd = { ...file('a "b" 100%.jpg', 0), buffer: Buffer.from("\r\n--not the end\r\n------") };
  await share(page, film, odd, file("empty.txt", 0));
  await expect(page.getByText("3 files, 40.0 MB")).toBeVisible();
  await expect(page.getByText(film.name)).toBeVisible();
  await expect(page.getByText(odd.name)).toBeVisible();
  expect(new URL(page.url()).search).toBe("");
  expect(await shelf(page)).toBe(1);

  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
  const visitor = await (await browser.newContext()).newPage();
  await visitor.goto(await linkOn(page));
  // Not every system allows quotation marks in a name.
  for (const [name, data] of [[film.name, film.buffer], ["a _b_ 100%.jpg", odd.buffer]] as const) {
    const [download] = await Promise.all([visitor.waitForEvent("download"), visitor.getByRole("link", { name: `Download ${name}` }).click()]);
    expect(readFileSync(await download.path()).equals(data), name).toBe(true);
  }
  // The copies do not fill the phone.
  await expect.poll(() => shelf(page)).toBe(0);
});

test("files wait until somebody has signed in, and go when they sign out", async ({ ready: server, browser }) => {
  const page = await phone(browser, server, false);
  await share(page, file("first.jpg", 1000));
  await page.getByLabel("Name").fill("Alex");
  await page.getByRole("textbox", { name: "Password" }).fill("correct horse battery");
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await expect(page.getByText("first.jpg")).toBeVisible();

  // Another share comes as a new page, like any other start of the app.
  await share(page, file("second.jpg", 1000));
  await expect(page.getByText("second.jpg")).toBeVisible();
  await expect(page.getByText("first.jpg")).toHaveCount(0);
  expect(await shelf(page)).toBe(1);
  await page.getByRole("link", { name: "Account" }).click();
  await page.getByRole("button", { name: "Sign out", exact: true }).click();
  await expect(page.getByLabel("Name")).toBeVisible();
  await expect.poll(() => shelf(page)).toBe(0);
});

test("without the helper, the page says what to do", async ({ ready: server, browser }) => {
  const page = await phone(browser, server);
  await page.evaluate(async () => (await navigator.serviceWorker.getRegistration("/shared"))!.unregister());
  await share(page, file("photo.jpg", 1000));
  await expect(page.getByText("The files did not arrive. Share them again, or add them here.")).toBeVisible();
  // A page that still fades in has too little contrast.
  await page.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => v.id)).toEqual([]);
  // It is back for the next time.
  await ready(page);
  await share(page, file("photo.jpg", 1000));
  await expect(page.getByText("1 file, 1.0 KB")).toBeVisible();
});

test("only phones with Android are asked to install, and only once", async ({ ready: server, browser, page }) => {
  const offer = (one: Page) =>
    one.evaluate(() => {
      const event = Object.assign(new Event("beforeinstallprompt", { cancelable: true }), { prompt: async () => void (document.title = "asked"), userChoice: Promise.resolve({ outcome: "accepted" }) });
      dispatchEvent(event);
      return event.defaultPrevented;
    });
  expect(await offer(page)).toBe(false);
  await expect(page.getByRole("heading", { name: "Bulkferry in the share menu" })).toHaveCount(0);
  expect(await page.evaluate(async () => (await navigator.serviceWorker.getRegistrations()).length)).toBe(0);

  const mobile = await phone(browser, server);
  expect(await offer(mobile)).toBe(true);
  await expect(mobile.getByRole("heading", { name: "Bulkferry in the share menu" })).toBeVisible();
  // A page that still fades in has too little contrast.
  await mobile.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page: mobile }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => v.id)).toEqual([]);
  await mobile.getByRole("button", { name: "Not now" }).click();
  await expect(mobile.getByRole("heading", { name: "Bulkferry in the share menu" })).toHaveCount(0);
  // It stays in the account.
  await mobile.getByRole("link", { name: "Account" }).click();
  await mobile.getByRole("button", { name: "Install", exact: true }).click();
  await expect(mobile).toHaveTitle("asked");
  await expect(mobile.getByRole("button", { name: "Install" })).toHaveCount(0);

  const manifest = await (await page.request.get(`${server.url}/manifest.webmanifest`)).json();
  expect(manifest).toMatchObject({ name: "Bulkferry", display: "standalone", share_target: { action: "/shared", method: "POST" } });
  for (const { src } of manifest.icons) expect((await page.request.get(server.url + src)).headers()["content-type"]).toBe("image/png");
});

test("a form is read right, wherever its pieces are cut", async () => {
  const mark = "----WebKitFormBoundaryAbC123";
  const contents: [string, Buffer][] = [
    ["a.bin", noise(3000, 5)],
    ["empty", Buffer.alloc(0)],
    ["nearly the end.txt", Buffer.from(`\r\n--${mark.slice(0, -1)}\r\n\r\n--\r\n--${mark.slice(0, -4)}`)],
    ["%22quoted%22.txt", Buffer.from("x")],
  ];
  const form = Buffer.concat([
    Buffer.from(`--${mark}\r\nContent-Disposition: form-data; name="title"\r\n\r\nno file\r\n`),
    ...contents.flatMap(([name, data]) => [Buffer.from(`--${mark}\r\nContent-Disposition: form-data; name="files"; filename="${name}"\r\nContent-Type: image/jpeg\r\n\r\n`), data, Buffer.from("\r\n")]),
    Buffer.from(`--${mark}--\r\n`),
  ]);
  const read = async (data: Buffer, size: () => number) => {
    const got = new Map<string, Buffer>();
    const body = new ReadableStream<Uint8Array<ArrayBuffer>>({
      start(control) {
        for (let at = 0; at < data.length; ) {
          const next = at + size();
          control.enqueue(new Uint8Array(data.subarray(at, next)));
          at = next;
        }
        control.close();
      },
    });
    let open = 0;
    await receive(body, `multipart/form-data; boundary=${mark}`, async (name, type) => {
      expect(type).toBe("image/jpeg");
      const parts: Uint8Array[] = [];
      open++;
      return { write: async (bytes) => void parts.push(bytes.slice()), close: async () => void (open--, got.set(name, Buffer.concat(parts))) };
    });
    expect(open).toBe(0);
    return got;
  };
  let x = 7;
  const random = () => 1 + ((x = (Math.imul(x, 1_103_515_245) + 12_345) >>> 0) >>> 16) % 90;
  for (const size of [() => 1, () => 2, () => 7, () => 64, () => 100_000, random, random, random]) {
    const got = await read(form, size);
    expect([...got.keys()]).toEqual(["a.bin", "empty", "nearly the end.txt", '"quoted".txt']);
    for (const [i, data] of [...got.values()].entries()) expect(data.equals(contents[i][1])).toBe(true);
  }
  await expect(read(form.subarray(0, 2000), random)).rejects.toThrow("broken off");
});
