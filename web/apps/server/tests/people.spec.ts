import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";
import https from "node:https";
import http from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect } from "@playwright/test";
import { choose, file, PASSWORD, Server, signIn, test } from "./server";

test("somebody is invited, and an admin changes their limits", async ({ page, browser, ready }) => {
  await page.goto(`${ready.url}/settings/users`);
  await page.getByRole("button", { name: "Invite somebody" }).click();
  await page.getByRole("button", { name: "Create invitation" }).click();
  const link = await page.getByText(/\/invite#bsi_/).innerText();
  const guest = await (await browser.newContext()).newPage();
  await guest.goto(link);
  await guest.getByLabel("Name").fill("Sam");
  await guest.getByRole("textbox", { name: "Password" }).fill(PASSWORD);
  await guest.getByRole("button", { name: "Create account" }).click();
  await expect(guest.getByRole("heading", { name: "Share files" })).toBeVisible();
  await expect(guest.getByRole("link", { name: "Settings" })).toHaveCount(0);

  await page.reload();
  await page.getByRole("link", { name: "Sam, open" }).click();
  await page.getByLabel("Largest link in GB").fill("0.001");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await guest.reload();
  await choose(guest, file("big.bin", 2_000_000));
  await expect(guest.getByText("This is too large. One link can hold 1.0 MB.")).toBeVisible();
  await expect(guest.getByRole("button", { name: "Create link" })).toBeDisabled();
});

test("sensitive changes ask for the password again, then go on", async ({ page, ready }) => {
  // The password was entered eleven minutes ago.
  execFileSync(process.execPath, ["--no-warnings", "-e", `const { DatabaseSync } = require("node:sqlite"); new DatabaseSync(process.argv[1]).exec("UPDATE sessions SET confirmed = confirmed - 660000")`, join(ready.folder, "data/bulkshare.db")]);
  await page.goto(`${ready.url}/settings/appearance`);
  await page.getByLabel("Name of this server").fill("Alex's files");
  await page.getByRole("button", { name: "Save changes" }).click();
  await expect(page.getByRole("heading", { name: "Enter your password again" })).toBeVisible();
  await page.getByRole("textbox", { name: "Password" }).fill(PASSWORD);
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("button", { name: "Saved" })).toBeVisible();
  await expect(page.getByRole("link", { name: "Alex's files" })).toBeVisible();
});

test("a passkey signs in over https, and nothing breaks the content policy", async ({ browser }) => {
  const server = new Server();
  const folder = join(server.folder, "tls");
  mkdirSync(folder);
  const [key, cert] = [join(folder, "key"), join(folder, "cert")];
  execFileSync("openssl", ["req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:prime256v1", "-nodes", "-days", "2", "-subj", "/CN=localhost", "-addext", "subjectAltName=DNS:localhost", "-keyout", key, "-out", cert], { stdio: "ignore", env: { ...process.env, MSYS_NO_PATHCONV: "1" } });
  // Like Caddy in front of the server
  const proxy = https.createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (request, answer) => {
    const headers = { ...request.headers, "x-forwarded-proto": "https", "x-forwarded-for": "203.0.113.10" };
    const inner = http.request({ port: server.port, host: "127.0.0.1", path: request.url, method: request.method, headers }, (reply) => {
      answer.writeHead(reply.statusCode ?? 500, reply.headers);
      reply.pipe(answer);
    });
    inner.on("error", () => answer.destroy());
    request.pipe(inner);
  });
  await new Promise<void>((resolve) => proxy.listen(0, resolve));
  const url = `https://localhost:${(proxy.address() as AddressInfo).port}`;
  await server.start({ BULKSHARE_PUBLIC_URL: url, BULKSHARE_TRUSTED_PROXIES: "127.0.0.1" });
  await server.setUp();

  const page = await (await browser.newContext({ ignoreHTTPSErrors: true })).newPage();
  const complaints: string[] = [];
  page.on("console", (message) => message.type() === "error" && complaints.push(message.text()));
  const device = await page.context().newCDPSession(page);
  await device.send("WebAuthn.enable");
  await device.send("WebAuthn.addVirtualAuthenticator", {
    options: { protocol: "ctap2", transport: "internal", hasResidentKey: true, hasUserVerification: true, isUserVerified: true },
  });
  await signIn(page, url);
  expect(complaints).toEqual([]);
  await page.getByRole("link", { name: "Account" }).click();
  await page.getByRole("button", { name: "Add passkey" }).click();
  await page.getByLabel("Name of this device").fill("Laptop");
  await page.getByRole("dialog").getByRole("button", { name: "Add passkey" }).click();
  await expect(page.getByRole("heading", { name: "Save your recovery codes" })).toBeVisible();
  await page.getByRole("button", { name: "I have saved them" }).click();
  // With the button, and without a name
  await page.addInitScript(() => {
    PublicKeyCredential.isConditionalMediationAvailable = async () => false;
  });
  await page.reload();
  await page.getByRole("button", { name: "Sign out", exact: true }).click();
  await page.getByRole("button", { name: "Use a passkey" }).click();
  await expect(page.getByRole("heading", { name: "Share files" })).toBeVisible();
  // The browser offers it in the field for the name. This device says yes at once.
  await page.addInitScript(() => {
    PublicKeyCredential.isConditionalMediationAvailable = async () => true;
  });
  await page.goto(`${url}/account`);
  await expect(page.getByText(/Last used/)).toBeVisible();
  await page.getByRole("button", { name: "Sign out", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Share files" })).toBeVisible();
  proxy.closeAllConnections();
  proxy.close();
  await server.kill();
});

test("the panel is as high as what is in it", async ({ page, ready }) => {
  const fits = () =>
    expect.poll(() =>
      page.evaluate(() => {
        const panel = document.querySelector("main [class*=_swap_]");
        const content = [...(panel?.children ?? [])].at(-1)?.firstElementChild as HTMLElement | undefined;
        if (!panel || !content) return 999;
        return Math.abs(panel.getBoundingClientRect().height - content.offsetHeight);
      }),
    { timeout: 3000 }).toBeLessThan(2);
  for (const path of ["/settings/appearance", "/settings", "/settings/logs", "/links/requests", "/links", "/account", "/"]) {
    await page.goto(ready.url + path);
    await fits();
  }
  for (const name of ["Settings", "Links", "Settings"]) {
    await page.getByRole("link", { name, exact: true }).click();
    await fits();
  }
  await page.getByRole("link", { name: /^Appearance/ }).click();
  await fits();
  // What is in it changes by itself.
  await page.goto(`${ready.url}/links/requests`);
  await page.getByRole("button", { name: "New link for receiving" }).click();
  await page.getByLabel("What do you need?").fill("Photos");
  await page.getByRole("button", { name: "Create link" }).click();
  await page.getByText("Send this link to others").waitFor();
  await page.keyboard.press("Escape");
  await fits();
});

test("corners are smooth like on an iPhone, and circles stay circles", async ({ page, ready }) => {
  await page.goto(ready.url);
  await page.getByRole("button", { name: "Choose a folder" }).waitFor();
  const look = (selector: string) =>
    page.locator(selector).first().evaluate((element) => {
      const style = getComputedStyle(element);
      return [style.getPropertyValue("corner-shape"), Number.parseFloat(style.borderTopLeftRadius)];
    });
  expect(await look("main [class*=_panel_]")).toEqual(["superellipse(1.74)", 24 * 1.528]);
  expect((await look("main button[class*=_secondary_]"))[0]).toBe("superellipse(1.5)");
  await choose(page, file("a.txt", 5));
  // That is how browsers write "round".
  expect((await look("[role=switch]"))[0]).toBe("superellipse(1)");
  // A browser that does not know the curve keeps the corners of before.
  await page.evaluate(() => document.documentElement.style.setProperty("--smooth", "1"));
  expect((await look("main [class*=_panel_]"))[1]).toBe(24);
});

test("every accent can be read", async ({ page, ready }) => {
  await page.goto(`${ready.url}/settings/users`);
  const button = page.getByRole("button", { name: "Invite somebody" });
  await button.waitFor();
  for (const theme of ["light", "dark"]) {
    for (const accent of ["neutral", "violet", "blue", "green", "amber", "orange", "coral", "rose"]) {
      await page.evaluate(([theme, accent]) => Object.assign(document.documentElement.dataset, { theme, accent }), [theme, accent]);
      await page.waitForTimeout(300);
      const { violations } = await new AxeBuilder({ page }).withRules(["color-contrast"]).analyze();
      expect.soft(violations.flatMap((v) => v.nodes.map((n) => `${theme} ${accent}: ${n.target} ${n.any[0]?.data?.contrastRatio}`))).toEqual([]);
    }
  }
});

const sections = ["appearance", "access", "limits", "storage", "statistics", "health", "channels", "network", "security", "users", "services", "logs", "backup", "legal", "about"];
const pages = ["/", "/links", "/links/ID", "/links/requests", "/links/collections", "/links/cleanup", "/r/SLUG", "/legal/imprint", "/account", "/settings", ...sections.map((name) => `/settings/${name}`), "/s/SLUG", "/s/nothing", "/nonsense"];
for (const name of pages) {
  test(`${name} can be read by everybody and fits every screen`, async ({ page, ready }) => {
    await choose(page, file("a rather long name of a file that somebody wrote without thinking of phones.pdf", 5000));
    await page.getByRole("button", { name: "Create link" }).click();
    const link = new URL((await page.locator('a[href*="/s/"]').getAttribute("href"))!).pathname;
    const share = await page.request.get(`${ready.url}/api/v1/shares`).then((answer) => answer.json());
    const request = await ready.call("POST", "/requests", { title: "Photos of the party" }, (await page.context().cookies()).map((c) => `${c.name}=${c.value}`).join(";")).then((answer) => answer.json());
    const made: Record<string, string> = { "/links/ID": `/links/${share.shares[0].id}`, "/r/SLUG": new URL(request.url).pathname, "/s/SLUG": link };
    for (const theme of ["light", "dark"] as const) {
      await page.emulateMedia({ colorScheme: theme, reducedMotion: "reduce" });
      await page.goto(ready.url + (made[name] ?? name));
      await page.getByRole("heading", { level: 1 }).waitFor();
      await page.waitForLoadState("networkidle").catch(() => {});
      const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"]).analyze();
      expect.soft(violations.map((v) => `${theme}: ${v.id} ${v.nodes.map((n) => n.target).join(" ")}`)).toEqual([]);
    }
    for (const width of [360, 390, 768, 1024, 1440]) {
      await page.setViewportSize({ width, height: 800 });
      expect.soft(await page.evaluate(() => document.documentElement.scrollWidth - innerWidth), `at ${width}`).toBeLessThanOrEqual(0);
    }
  });
}
