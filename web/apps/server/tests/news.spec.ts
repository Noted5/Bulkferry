import { readFileSync } from "node:fs";
import http from "node:http";
import type { AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { PASSWORD, Server, signIn, test } from "./server";

type Heard = { path: string; headers: http.IncomingHttpHeaders; body: string };

/** Another service that writes down what it gets */
async function service(answer: unknown = {}) {
  const heard: Heard[] = [];
  const state = { status: 200, answer };
  const listener = http.createServer((request, reply) => {
    const parts: Buffer[] = [];
    request.on("data", (part) => parts.push(part));
    request.on("end", () => {
      heard.push({ path: request.url ?? "", headers: request.headers, body: Buffer.concat(parts).toString() });
      reply.writeHead(state.status).end(JSON.stringify(state.answer));
    });
  });
  await new Promise<void>((resolve) => listener.listen(0, "127.0.0.1", resolve));
  return { heard, state, url: `http://127.0.0.1:${(listener.address() as AddressInfo).port}`, stop: () => listener.close() };
}

const accessible = async (page: Page) => {
  // A page that still fades in has too little contrast.
  await page.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
};

test("a service is added, tested, changed and removed", async ({ page, ready }) => {
  const phone = await service();
  await page.goto(`${ready.url}/settings/channels`);
  await page.getByRole("button", { name: "Add a service" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("radio", { name: "Gotify" }).click();
  await dialog.getByLabel("Address of Gotify").fill(phone.url);
  await dialog.getByRole("textbox", { name: "Token" }).fill("app-token");
  await dialog.getByRole("button", { name: "Add and test" }).click();
  await expect(dialog.getByText("the address must start with https://")).toBeVisible();
  await dialog.getByRole("switch", { name: "Runs in my home network" }).click();
  phone.state.status = 401;
  await dialog.getByRole("button", { name: "Add and test" }).click();
  await expect(dialog.getByText("It does not accept the token or the address")).toBeVisible();
  await accessible(page);
  phone.state.status = 200;
  await dialog.getByRole("button", { name: "Add and test" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText(/^Gotify\. Last message on/)).toHaveCount(1);
  expect(phone.heard.at(-1)).toMatchObject({ path: "/message", headers: { "x-gotify-key": "app-token" } });
  expect(phone.heard.at(-1)?.body).toContain("Messages from this server arrive here.");

  await page.getByRole("button", { name: "Change Gotify" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("My phone");
  await page.getByRole("dialog").getByRole("checkbox", { name: "A link is ready" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Save changes" }).click();
  await page.getByRole("button", { name: "Change My phone" }).click();
  await expect(page.getByRole("checkbox", { name: "A link is ready" })).toBeChecked();
  await page.getByRole("dialog").getByRole("button", { name: "Remove" }).click();
  // The button ignores a second click that comes faster than a person can read.
  await page.waitForTimeout(600);
  await page.getByRole("group", { name: "Remove it?" }).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByText("My phone")).toHaveCount(0);
  phone.stop();
});

test("a new version shows up in the settings, with what changed", async ({ browser }) => {
  const github = await service({ tag_name: "v99.0.0", body: "- Faster\n- <b>Safer</b>", html_url: "https://example.com/r", published_at: null });
  const server = new Server();
  await server.start({ BULKSHARE_RELEASES: `${github.url}/latest` });
  await server.call("POST", "/setup", { code: server.code, name: "Alex", password: PASSWORD });
  const page = await (await browser.newContext()).newPage();
  await signIn(page, server.url);
  await page.goto(`${server.url}/settings/about`);
  await page.getByRole("button", { name: "Check now" }).click();
  await page.getByRole("link", { name: "Version 99.0.0 is out" }).click();
  await expect(page.getByRole("heading", { name: "Version 99.0.0 is out" })).toBeVisible();
  await expect(page.getByText("<b>Safer</b>")).toBeVisible();
  await expect(page.getByText("This server has no public address")).toBeVisible();
  await expect(page.getByRole("link", { name: /Settings.*to look at/ })).toBeVisible();
  await accessible(page);
  await server.kill();
  github.stop();
});

test("a key comes with a file for ShareX that works", async ({ page, ready }) => {
  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Create key" }).click();
  await page.getByRole("dialog").getByLabel("Name").fill("Screenshots");
  await page.getByRole("dialog").getByRole("button", { name: "Create key" }).click();
  const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Save file for ShareX" }).click()]);
  expect(download.suggestedFilename()).toBe("BulkShare.sxcu");
  const sharex = JSON.parse(readFileSync(await download.path(), "utf8"));
  expect(sharex.Body).toBe("Binary");
  // What ShareX does with it
  const name = encodeURIComponent(sharex.Parameters.name.replace("{filename}", "Screen 1 ü.png"));
  const answer = await fetch(`${sharex.RequestURL}?name=${name}`, { method: sharex.RequestMethod, headers: { ...sharex.Headers, "content-type": "image/png" }, body: "picture" });
  expect(answer.status).toBe(201);
  const { url, manage } = await answer.json();
  await page.goto(url);
  await expect(page.getByRole("button", { name: "Look at Screen 1 ü.png" })).toBeVisible();
  await page.goto(manage);
  await expect(page.getByRole("button", { name: "Withdraw" })).toBeVisible();
});

test("Telegram needs only the token of a bot", async ({ browser }) => {
  const telegram = await service({ ok: true, result: [{ update_id: 1, message: { chat: { id: 4711 } } }] });
  const server = new Server();
  await server.start({ BULKSHARE_TELEGRAM: telegram.url });
  await server.call("POST", "/setup", { code: server.code, name: "Alex", password: PASSWORD });
  const page = await (await browser.newContext()).newPage();
  await signIn(page, server.url);
  await page.goto(`${server.url}/settings/channels`);
  await page.getByRole("button", { name: "Add a service" }).click();
  await page.getByRole("radio", { name: "Telegram" }).click();
  await page.getByRole("textbox", { name: "Token" }).fill("12:abc");
  await page.getByRole("button", { name: "Add and test" }).click();
  // On the internet, only https counts. The small service of this test runs at home, which this form does not offer.
  await expect(page.getByText("the address must start with https://")).toBeVisible();
  expect(telegram.heard.at(-1)?.path).toBe("/bot12:abc/getUpdates");
  await server.kill();
  telegram.stop();
});
