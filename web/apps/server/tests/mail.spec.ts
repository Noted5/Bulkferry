import net, { type AddressInfo } from "node:net";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page } from "@playwright/test";
import { choose, file, test } from "./server";

/** A mail server at home, without encryption. It knows no nobody@… */
async function post() {
  const letters: { to: string; raw: string }[] = [];
  const listener = net.createServer((socket) => {
    let [rest, to, data] = ["", "", false];
    socket.write("220 ready\r\n");
    socket.on("error", () => {});
    socket.on("data", (part) => {
      rest += part;
      for (;;) {
        const end = rest.indexOf(data ? "\r\n.\r\n" : "\r\n");
        if (end < 0) return;
        const line = rest.slice(0, end);
        rest = rest.slice(end + (data ? 5 : 2));
        if (data) letters.push({ to, raw: line.replace(/=\r\n/g, "").replace(/=([0-9A-F]{2})/g, (_, hex) => String.fromCharCode(Number.parseInt(hex, 16))) });
        const word = data ? "" : line.split(" ")[0].toUpperCase();
        data = word === "DATA";
        if (word === "RCPT") to = /<(.*)>/.exec(line)?.[1] ?? "";
        const refused = word === "RCPT" && to.startsWith("nobody@");
        socket.write(word === "EHLO" ? "250 hello\r\n" : data ? "354 go\r\n" : refused ? "550 no such person\r\n" : "250 ok\r\n");
      }
    });
  });
  await new Promise<void>((resolve) => listener.listen(0, "127.0.0.1", resolve));
  return { letters, port: (listener.address() as AddressInfo).port, stop: () => listener.close() };
}

const accessible = async (page: Page) => {
  // A page that still fades in has too little contrast.
  await page.waitForTimeout(600);
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag22aa"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
};

test("email is set up, sends a link, and warns its owner", async ({ page, ready }) => {
  const mail = await post();
  // Without a mail server, nobody is offered an email.
  await page.goto(ready.url);
  await choose(page, file("plan.txt", 5));
  await page.getByRole("button", { name: "Create link" }).click();
  await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Send by email" })).toHaveCount(0);

  await page.goto(`${ready.url}/settings/channels`);
  await page.getByRole("button", { name: "Set up" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("Mail server").fill("127.0.0.1");
  await dialog.getByLabel("Port").fill(String(mail.port));
  await dialog.getByLabel("Sender address").fill("share@example.com");
  await dialog.getByLabel("Send a test to").fill("nobody@example.com");
  await dialog.getByRole("button", { name: "Test and save" }).click();
  await expect(dialog.getByText("127.0.0.1 leads to an address that is not allowed")).toBeVisible();
  await dialog.getByRole("switch", { name: "Runs in my home network" }).click();
  await dialog.getByRole("button", { name: "Test and save" }).click();
  await expect(dialog.getByText("The mail server refuses this email (no such person)")).toBeVisible();
  await accessible(page);
  await dialog.getByLabel("Send a test to").fill("alex@example.com");
  await dialog.getByRole("button", { name: "Test and save" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText("From share@example.com through 127.0.0.1")).toBeVisible();
  expect(mail.letters[0]).toMatchObject({ to: "alex@example.com" });

  // The messages of the server go there too.
  await page.getByRole("button", { name: "Add a service" }).click();
  await dialog.getByRole("radio", { name: "Email" }).click();
  await dialog.getByLabel("Email address").fill("alex@example.com");
  await dialog.getByRole("button", { name: "Add and test" }).click();
  await expect(dialog).toHaveCount(0);
  await expect(page.getByText(/^Email\. Last message on/)).toHaveCount(1);
  expect(mail.letters[1].raw).toContain("Messages from this server arrive here.");

  // A link for two people, of whom one does not exist
  await page.goto(`${ready.url}/links`);
  await page.getByRole("link", { name: /^plan.txt/ }).click();
  await page.getByRole("button", { name: "Send by email" }).click();
  await dialog.getByLabel("To").fill("kim@example.com, nobody@example.com");
  await dialog.getByLabel("Message").fill("Have a look");
  await dialog.getByRole("button", { name: "Send", exact: true }).click();
  await expect(dialog.getByText(/^Sent on/)).toBeVisible();
  await expect(dialog.getByText("Not sent")).toBeVisible();
  await expect(dialog.getByLabel("To")).toHaveValue("");
  await accessible(page);
  expect(mail.letters).toHaveLength(3);
  expect(mail.letters[2].raw).toMatch(/Have a look[^]*\/s\//);

  // The own address, with the code that arrives there
  await page.goto(`${ready.url}/account`);
  await page.getByRole("button", { name: "Add address" }).click();
  await dialog.getByLabel("Email address").fill("alex@example.com");
  await dialog.getByRole("button", { name: "Send code" }).click();
  await expect(dialog.getByLabel("Code from the email")).toBeFocused();
  await dialog.getByLabel("Code from the email").fill("wrong-wrong");
  await dialog.getByRole("button", { name: "Confirm" }).click();
  await expect(dialog.getByText("The code is wrong or too old")).toBeVisible();
  const code = /Your code is ([a-z2-9-]{11})/.exec(mail.letters[3].raw)?.[1] ?? "";
  await dialog.getByLabel("Code from the email").fill(code);
  await dialog.getByRole("button", { name: "Confirm" }).click();
  await expect(page.getByText("alex@example.com hears about your links one day before they end.")).toBeVisible();
  mail.stop();
});
