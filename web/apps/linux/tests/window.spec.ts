import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import type { State } from "../src/agent";
import { asked, link, offer, open, person, sam, server, transfer, trip } from "./agent";

const button = (page: Page, name: string) => page.getByRole("button", { name, exact: true });
const title = (page: Page) => page.getByRole("heading", { level: 1 });

test("files from a right-click go to somebody nearby", async ({ page }) => {
  const agent = await open(page, { state: { nearby: [sam] }, show: { Send: ["/home/alex/Trip", "/home/alex/plan.pdf"] }, answers: { Send: "1" } });
  await expect(title(page)).toHaveText("Share 2 items");
  await expect(page.getByText("3 files, 7.5 MB")).toBeVisible();
  await expect(page.getByText("10.0 MB in total")).toBeVisible();
  await page.getByRole("button", { name: "Zip" }).click();
  await button(page, "Send to someone nearby").click();
  await page.getByRole("button", { name: "Send to Sam" }).click();
  await expect(title(page)).toHaveText("Transfer");
  await agent.news({ transfers: [transfer] });
  await expect(title(page)).toHaveText("Sending to Sam");
  await expect(page.getByText("96.0 MB per second, 10 seconds left")).toBeVisible();
  await expect(page.getByText("44%")).toBeVisible();
  await button(page, "Pause").click();
  await agent.news({ transfers: [{ ...transfer, stage: "Done", bytes: transfer.total }] });
  await expect(title(page)).toHaveText("Sent to Sam");
  await button(page, "Done").click();
  await expect(title(page)).toHaveText("Share files");
  const commands = await agent.commands();
  expect(asked(commands, "Send")).toEqual([{ to: [sam.id], paths: ["/home/alex/Trip", "/home/alex/plan.pdf"], zip: true }]);
  expect(asked(commands, "Pause")).toEqual(["1"]);
});

test("an offer can be taken in part, and the folder opens afterwards", async ({ page }) => {
  const agent = await open(page, { state: { offers: [offer] }, show: { Offer: offer.id } });
  await expect(title(page)).toHaveText("Sam sends you 3 files");
  await expect(page.getByText("From a Windows PC on your network")).toBeVisible();
  await expect(page.getByText("916.2 MB, 84.0 GB free")).toBeVisible();
  await expect(button(page, "Accept")).toBeFocused();
  await page.getByRole("checkbox", { name: "Day 2" }).click();
  await expect(page.getByText("4.2 MB, 84.0 GB free")).toBeVisible();
  await button(page, "Accept").click();
  await expect(title(page)).toHaveText("Getting ready");
  const got = { ...transfer, id: offer.id, receiving: true, files: trip.slice(1), count: 2 };
  await agent.news({ offers: [], transfers: [got] });
  await agent.news({ transfers: [{ ...got, stage: "Done" }] });
  await expect(title(page)).toHaveText("Received from Sam");
  await button(page, "Open folder").click();
  const commands = await agent.commands();
  expect(asked(commands, "Accept")).toEqual([{ offer: offer.id, files: [2, 3], replace: null }]);
  expect(asked(commands, "Reveal")).toEqual([offer.id]);
});

test("an offer that is taken back leads to what was there before", async ({ page }) => {
  const agent = await open(page, { state: { offers: [offer] }, show: { Offer: offer.id } });
  // A new one must not take the place of one that somebody is about to answer.
  const second = { ...offer, id: "offer-2", from: person("7", "Robin") };
  await agent.news({ offers: [offer, second] });
  await agent.push({ Show: [{ Offer: second.id }, "Quiet"] });
  await expect(title(page)).toHaveText("Sam sends you 3 files");
  await agent.news({ offers: [second] });
  await expect(title(page)).toHaveText("Robin sends you 3 files");
  await expect(page.getByRole("status")).toContainText("The offer is gone");
  // Somebody could be typing when it comes up by itself.
  await page.keyboard.press("Enter");
  await page.keyboard.press("Space");
  expect(asked(await agent.commands(), "Accept")).toEqual([]);
  await button(page, "Decline").click();
  await expect(title(page)).toHaveText("Share files");
  await agent.push({ Show: [{ Send: ["/a.txt"] }, "Centre"] });
  await expect(title(page)).toHaveText("Share 1 item");
});

test("files can be dropped anywhere", async ({ page }) => {
  await open(page);
  const says = (payload: object) => page.evaluate((payload) => (window as unknown as Record<string, (p: unknown) => void>).dragged(payload), payload);
  await says({ over: true });
  await expect(page.getByText("Drop to add")).toBeVisible();
  await says({ paths: ["/a.txt", "/b.jpg"] });
  await expect(title(page)).toHaveText("Share 2 items");
  await button(page, "Remove a.txt").click();
  await button(page, "Remove b.jpg").click();
  await expect(title(page)).toHaveText("Share files");
});

test("a link with password, own time and encryption", async ({ page }) => {
  const agent = await open(page, { state: { servers: [server] }, show: { Send: ["/plan.pdf"] }, answers: { Share: "link-1" } });
  await button(page, "Get a link").click();
  await expect(page.getByText("2.5 MB on Home")).toBeVisible();
  await page.getByRole("switch", { name: "Password" }).click();
  const password = page.getByRole("textbox", { name: "Password for the link" });
  await expect(password).toHaveValue(/^[a-z2-9]{5}-[a-z2-9]{5}-[a-z2-9]{5}$/);
  await password.fill("open sesame");
  await page.getByRole("switch", { name: "End-to-end encryption" }).click();
  await button(page, "Other").click();
  const days = page.getByRole("textbox", { name: "Days" });
  await expect(days).toHaveValue("7");
  await days.fill("soon");
  await expect(page.getByText("Enter a number of days, such as 14")).toBeVisible();
  await expect(button(page, "Create link")).toBeDisabled();
  await days.fill("0,5");
  await button(page, "Create link").click();
  expect(asked(await agent.commands(), "Share")).toEqual([
    { server: "server-1", paths: ["/plan.pdf"], zip: false, encrypt: true, password: "open sesame", lifetime: 43_200_000 },
  ]);
  const share = { ...transfer, id: "link-1", other: person("s", "Home"), link: { url: "https://share.example.com/s/abc", password: true, expires: null } };
  await agent.news({ transfers: [share] });
  await expect(title(page)).toHaveText("Uploading to Home");
  await agent.news({ transfers: [{ ...share, stage: "Done" }] });
  await expect(page.getByRole("status")).toContainText("The link is copied");
  await button(page, "Copy the link share.example.com/s/abc").click();
  await expect(page.getByRole("status")).toHaveText("Copied");
});

test("a server is connected with address and code pasted at once", async ({ page }) => {
  const agent = await open(page, { problems: { Connect: "This code does not work any more" } });
  await button(page, "Settings").click();
  await page.getByRole("button", { name: "Server None" }).click();
  await page.getByRole("textbox", { name: "Address of the server" }).fill("https://share.example.com  abcde-fghij");
  await expect(page.getByRole("textbox", { name: "Code from the website" })).toHaveValue("abcde-fghij");
  await button(page, "Connect").click();
  await expect(page.getByRole("status")).toHaveText("This code does not work any more");
  expect(asked(await agent.commands(), "Connect")).toEqual([{ address: "https://share.example.com", code: "abcde-fghij", instead: null }]);
});

test("own links can be withdrawn, and links for receiving are made", async ({ page }) => {
  const links = { links: [link], inboxes: [], problems: [] };
  const agent = await open(page, { state: { servers: [server] }, answers: { OpenInbox: "in-1" } });
  await button(page, "My links").click();
  await agent.news({ links });
  await page.getByRole("button", { name: /^Trip/ }).click();
  await button(page, "Withdraw").click();
  await agent.news({ links: { ...links, links: [{ ...link, life: { Withdrawn: Date.now() + 80_000_000 } }] } });
  await expect(button(page, "Bring it back")).toBeVisible();
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  await button(page, "Receive files").click();
  await button(page, "New link").click();
  await page.getByRole("textbox", { name: "What is it for?" }).fill("Photos");
  await page.keyboard.press("Enter");
  await agent.news({ links: { ...links, inboxes: [{ server: "server-1", id: "in-1", url: "https://share.example.com/r/in-1", title: "Photos", uploads: 0, expires: null }] } });
  await expect(title(page)).toHaveText("Photos");
  await expect(page.getByRole("img", { name: /QR/ })).toBeVisible();
  const commands = await agent.commands();
  expect(asked(commands, "Change")).toEqual([{ server: "server-1", link: "abc", what: "Withdraw" }]);
  expect(asked(commands, "OpenInbox")).toEqual([{ server: "server-1", title: "Photos", lifetime: 604_800_000 }]);
  // The agent only asks the servers for as long as somebody looks.
  expect(asked(commands, "Links")).toEqual([true, false, true]);
});

test("a text survives an offer and goes to several people", async ({ page }) => {
  const agent = await open(page, { state: { nearby: [sam, person("7", "Robin")] } });
  await button(page, "Text").click();
  await page.getByRole("textbox", { name: "Text" }).fill("See you at 8");
  await agent.news({ offers: [offer] });
  await agent.push({ Show: [{ Offer: offer.id }, "Quiet"] });
  await expect(title(page)).toHaveText("Sam sends you 3 files");
  await button(page, "Decline").click();
  await expect(page.getByRole("textbox", { name: "Text" })).toHaveValue("See you at 8");
  await button(page, "Choose who gets it").click();
  await button(page, "Send to several people").click();
  await page.getByRole("checkbox", { name: /Sam/ }).click();
  await page.getByRole("checkbox", { name: /Robin/ }).click();
  await button(page, "Send to 2 people").click();
  await expect(page.getByRole("status")).toHaveText("The text was sent");
  expect(asked(await agent.commands(), "Text")).toEqual([{ to: [sam.id, "7"], body: "See you at 8" }]);
});

test("settings are saved at once", async ({ page }) => {
  const agent = await open(page, { picked: ["/home/alex/Pictures/From others"] });
  await button(page, "Settings").click();
  await page.getByRole("button", { name: /^Sending/ }).click();
  await button(page, "Custom").click();
  await page.getByRole("textbox", { name: /Own limit/ }).fill("7,5");
  await page.keyboard.press("Enter");
  await expect(page.getByText("bulkferry --copied")).toBeVisible();
  await button(page, "Back").click();
  await page.getByRole("button", { name: /^Receiving/ }).click();
  await button(page, "By date").click();
  await page.getByRole("button", { name: /^Folders by type/ }).click();
  await button(page, "Choose a folder for Pictures").click();
  await expect(page.getByText("/home/alex/Pictures/From others")).toBeVisible();
  await button(page, "Back").click();
  await button(page, "Back").click();
  await page.getByRole("button", { name: /^General/ }).click();
  await button(page, "Dark").click();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "dark");
  await page.getByRole("switch", { name: "Right-click menu" }).click();
  await page.getByRole("switch", { name: "Phones with LocalSend" }).click();
  const commands = await agent.commands();
  const saved = asked(commands, "Save") as State["settings"][];
  expect(saved.at(-1)).toMatchObject({ speed_limit: 7_500_000, sort: "date", kind_folders: { picture: "/home/alex/Pictures/From others" }, theme: "dark", port: 16979, localsend: false });
  expect(asked(commands, "Menu")).toEqual([false]);
});

test("the first start asks for a name", async ({ page }) => {
  const agent = await open(page, { settings: { welcomed: false, name: "Anonymous" }, show: { Send: ["/plan.pdf"] } });
  await expect(title(page)).toHaveText("Welcome");
  await expect(button(page, "Stay anonymous")).toBeVisible();
  await page.getByRole("textbox", { name: "Your name" }).fill(" Alex ");
  await page.keyboard.press("Enter");
  await expect(title(page)).toHaveText("Share 1 item");
  expect(asked(await agent.commands(), "Save")).toMatchObject([{ name: "Alex", welcomed: true, anonymous: false }]);
});

const past = [
  { time: Date.now(), direction: "sent", device: `${sam.id}ffff`, device_name: "Sam", names: ["Trip/a.jpg", "Trip/b.jpg"], files: 2, bytes: 5e6, sources: ["/home/alex/Trip"], zip: false, folder: null, link: null, problem: "The connection broke" },
] as const;
const known = { id: sam.id, name: "Sam", trust: "ask", last_seen: 0, folder: null, near: true, wakes: false } as const;
const done = { ...transfer, id: "2", stage: "Done", receiving: true } as const;
const failed = { ...transfer, id: "3", stage: { Failed: "Sam does not answer" }, failed: [["Trip/a.jpg", "The disk is full"]] as [string, string][] } as const;

/** Every screen with something in it, for a look at all of them */
const SCREENS: [string, Parameters<typeof open>[1], ((page: Page) => Promise<void>)?][] = [
  ["home", { state: { nearby: [sam, person("7", "Robin", { os: "macos" })], servers: [server], transfers: [done, transfer] } }],
  ["send", { show: { Send: ["/home/alex/Trip", "/home/alex/plan.pdf", "/home/alex/beach.jpg"] }, state: { servers: [server] } }],
  ["nearby", { state: { devices: [{ ...known, near: false }] }, show: { Send: ["/a.pdf"] } }, (page) => button(page, "Send to someone nearby").click()],
  ["offer", { state: { offers: [offer] }, show: { Offer: offer.id } }],
  ["running", { state: { transfers: [transfer] }, show: { Transfer: "1" } }],
  ["received", { state: { transfers: [done] }, show: { Transfer: "2" } }],
  ["failed", { state: { transfers: [failed], devices: [known] }, show: { Transfer: "3" } }],
  ["link", { state: { servers: [server, { ...server, id: "b", name: "Work" }] }, show: { Send: ["/a.pdf"] } }, async (page) => {
    await button(page, "Get a link").click();
    await page.getByRole("switch", { name: "Password" }).click();
  }],
  ["settings", { show: "Settings" }],
  ["general", { show: "Update" }],
  ["sounds", { show: "Settings" }, (page) => page.getByRole("button", { name: /^Sounds/ }).click()],
  ["device", { show: "Settings", state: { devices: [known] } }, async (page) => {
    await page.getByRole("button", { name: /^Known devices/ }).click();
    await page.getByRole("button", { name: /^Sam/ }).click();
  }],
  ["history", { past: [...past] as never }, (page) => button(page, "History").click()],
  ["guest", { state: { guest: { address: "http://192.0.2.7:16980/#code", files: 2, downloaded: 0, busy: false, browser: null } } }, (page) => page.getByRole("button", { name: /^The page for phones/ }).click()],
];

for (const theme of ["light", "dark"] as const) {
  for (const [name, setup, then] of SCREENS) {
    test(`${name}, ${theme}: can be read by everybody and fits`, async ({ page }) => {
      await open(page, { ...setup, settings: { theme } });
      await then?.(page);
      await page.waitForTimeout(700);
      if (process.env.SHOTS) await page.screenshot({ path: `${process.env.SHOTS}/${name}-${theme}.png` });
      const { violations } = await new AxeBuilder({ page }).analyze();
      expect(violations.map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.target).join(", ")}`)).toEqual([]);
      const wide = await page.evaluate(() => [...document.querySelectorAll("main *")].filter((part) => part.getBoundingClientRect().right > innerWidth + 1).length);
      expect(wide).toBe(0);
      // Nothing is squashed or cut off. Lists that scroll say so.
      const cut = await page.evaluate(() =>
        [...document.querySelectorAll("main [class*=group]:not([data-scroll]), main [class*=stack]")].filter((part) => part.scrollHeight > part.clientHeight + 1).map((part) => part.textContent),
      );
      expect(cut).toEqual([]);
      const buttons = await page.locator("footer").evaluate((footer) => footer.getBoundingClientRect().bottom);
      expect(buttons).toBeLessThanOrEqual(600);
    });
  }
}
