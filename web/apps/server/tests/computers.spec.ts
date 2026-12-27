import { expect } from "@playwright/test";
import { choose, file, type Server, test } from "./server";

type Offer = { id: string; files: { id: string; path: string; size: number }[]; accepted: boolean; ready: boolean };

/** Does what the app does, as far as the website can see it. */
class Computer {
  private seen: string | null = null;
  private offers: Offer[] = [];
  private gone = false;
  private constructor(
    private server: Server,
    private token: string,
    private name: string,
  ) {}

  static async connect(server: Server, code: string, name: string) {
    const answer = await server.call("POST", "/device/pair", { code, name, os: "windows" });
    const computer = new Computer(server, (await answer.json()).token, name);
    computer.listen();
    return computer;
  }

  ask = (path: string, body?: unknown) =>
    fetch(`${this.server.url}/api/v1${path}`, {
      method: body === undefined ? "GET" : "POST",
      headers: { authorization: `Bearer ${this.token}`, "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
    });

  private async listen() {
    while (!this.gone) {
      const answer = await this.ask("/device/wait", { seen: this.seen, name: this.name, receiving: true }).catch(() => undefined);
      if (!answer?.ok) return;
      const news = await answer.json();
      this.seen = news.version;
      this.offers = news.offers ?? this.offers;
    }
  }

  leave() {
    this.gone = true;
  }

  async offer(wanted: (offer: Offer) => boolean = () => true): Promise<Offer> {
    await expect.poll(() => this.offers.some(wanted), { timeout: 10_000 }).toBe(true);
    return this.offers.find(wanted) as Offer;
  }
}

test("a computer is connected, gets files, and is removed", async ({ page, ready }) => {
  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Connect a computer" }).click();
  const code = await page.getByText(/^[a-z2-9]{5}-[a-z2-9]{5}$/).innerText();
  const computer = await Computer.connect(ready, code, "Desk");
  await expect(page.getByText("Desk is connected")).toBeVisible();
  await page.getByRole("button", { name: "Done" }).click();
  await expect(page.getByText("Windows. Connected")).toBeVisible();

  // Only two of three files are wanted there.
  await page.goto(ready.url);
  await choose(page, file("a.txt", 5), file("b.txt", 7), file("c.txt", 9));
  await page.getByText("To a computer").click();
  await expect(page.getByRole("radio", { name: "Desk" })).toBeChecked();
  await expect(page.getByText("Link works for")).toBeHidden();
  await page.getByRole("button", { name: "Send to Desk" }).click();
  await expect(page.getByRole("heading", { name: "Waiting for Desk" })).toBeVisible();
  const offer = await computer.offer();
  expect(offer.files.map((one) => one.path)).toEqual(["a.txt", "b.txt", "c.txt"]);
  await computer.ask(`/device/offers/${offer.id}`, { answer: "accept", files: offer.files.slice(1).map((one) => one.id) });
  const ready2 = await computer.offer((one) => one.ready);
  await expect(page.getByText("Desk is loading the files")).toBeVisible();
  const sizes = await Promise.all(ready2.files.map(async (one) => (await (await computer.ask(`/device/offers/${offer.id}/files/${one.id}/pieces/0`)).arrayBuffer()).byteLength));
  expect(sizes).toEqual([7, 9]);
  await computer.ask(`/device/offers/${offer.id}/taken`, {});
  await expect(page.getByRole("heading", { name: "Desk has the files" })).toBeVisible();
  await expect(page.getByText("2 files, 16 bytes")).toBeVisible();
  // The panel is as high as what is in it.
  await expect
    .poll(async () => {
      const panel = await page.locator("main [class*=_panel_]").boundingBox();
      const button = await page.getByRole("button", { name: "Share more files" }).last().boundingBox();
      return panel && button ? Math.round(panel.y + panel.height - button.y - button.height) : 0;
    })
    .toBeLessThan(40);

  // Nobody wants the next one.
  await page.getByRole("button", { name: "Share more files" }).last().click();
  await choose(page, file("d.txt", 5));
  await page.getByText("To a computer").click();
  await page.getByRole("button", { name: "Send to Desk" }).click();
  const next = await computer.offer((one) => one.id !== offer.id);
  await computer.ask(`/device/offers/${next.id}`, { answer: "decline" });
  await expect(page.getByText("Somebody there declined")).toBeVisible();

  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Remove Desk" }).click();
  await page.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.getByText("Windows. Connected")).toBeHidden();
  computer.leave();
});

test("files from a phone go on to a computer", async ({ page, ready, browser }) => {
  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Connect a computer" }).click();
  const code = await page.getByText(/^[a-z2-9]{5}-[a-z2-9]{5}$/).innerText();
  const computer = await Computer.connect(ready, code, "Desk");
  const made = await (await computer.ask("/requests", { title: "Photos", lifetime: null, to_me: true })).json();

  const phone = await (await browser.newContext({ viewport: { width: 390, height: 800 } })).newPage();
  await phone.goto(made.url);
  await choose(phone, file("a.jpg", 5));
  await phone.getByRole("button", { name: "Send files" }).click();
  await expect(phone.getByRole("heading", { name: "Alex has your files" })).toBeVisible();
  const offer = await computer.offer();
  expect(offer.files.map((one) => one.path)).toEqual(["a.jpg"]);
  const piece = await computer.ask(`/device/offers/${offer.id}/files/${offer.files[0].id}/pieces/0`);
  expect((await piece.arrayBuffer()).byteLength).toBe(5);
  await computer.ask(`/device/offers/${offer.id}/taken`, {});

  await page.goto(`${ready.url}/links`);
  await page.getByText("Receive", { exact: true }).click();
  await expect(page.getByText("Everything goes on to the computer Desk")).toBeVisible();
  computer.leave();
});
