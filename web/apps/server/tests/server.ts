import { type ChildProcess, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Transform } from "node:stream";
import { test as base, type Page } from "@playwright/test";

const PROGRAM = process.env.BULKSHARE_SERVER ?? join(import.meta.dirname, "../../../../target/debug/bulkshare-server");
export const PASSWORD = "correct horse battery";

export class Server {
  readonly folder = mkdtempSync(join(tmpdir(), "bulkshare-web-"));
  port = 0;
  code = "";
  /** What the container log would show */
  log = "";
  private child?: ChildProcess;

  async start(more: Record<string, string> = {}) {
    const child = spawn(PROGRAM, [], {
      env: {
        ...process.env,
        BULKSHARE_LISTEN: `127.0.0.1:${this.port}`,
        BULKSHARE_DATA: join(this.folder, "data"),
        BULKSHARE_FILES: join(this.folder, "files"),
        // No test asks GitHub.
        BULKSHARE_RELEASES: "http://127.0.0.1:9/",
        ...more,
      },
      stdio: ["ignore", "pipe", "inherit"],
    });
    this.child = child;
    await new Promise<void>((resolve, reject) => {
      child.on("error", reject);
      child.stdout.on("data", (data) => {
        this.log += data;
        const address = /started on 127\.0\.0\.1:(\d+)/.exec(this.log);
        if (!address) return;
        this.port = Number(address[1]);
        this.code = /setup code is:\s*(\S+)/.exec(this.log)?.[1] ?? "";
        resolve();
      });
    });
  }

  /** As if somebody pulled the plug */
  kill = () =>
    new Promise<void>((resolve) => {
      if (!this.child || this.child.exitCode !== null) return resolve();
      this.child.on("exit", () => resolve());
      this.child.kill("SIGKILL");
    });

  get url() {
    return `http://127.0.0.1:${this.port}`;
  }

  /** Makes the admin Alex. */
  async setUp() {
    const answer = await this.call("POST", "/setup", { code: this.code, name: "Alex", password: PASSWORD });
    const cookie = answer.headers.getSetCookie()[0].split(";")[0];
    // The disk of this computer may be almost full, and a server keeps some of it free.
    const { settings } = (await (await this.call("GET", "/admin/settings", undefined, cookie)).json()) as { settings: object };
    await this.call("PUT", "/admin/settings", { ...settings, free_percent: 0 }, cookie);
  }

  async call(method: string, path: string, body?: unknown, cookie?: string) {
    const answer = await fetch(`${this.url}/api/v1${path}`, {
      method,
      headers: { "content-type": "application/json", origin: this.url, ...(cookie && { cookie }) },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    if (!answer.ok) throw new Error(`${path}: ${await answer.text()}`);
    return answer;
  }
}

/** A connection that lets `rate` bytes per second through, and that can break. */
export class Line {
  port = 0;
  private free = 0;
  private broken = false;
  private readonly open = new Set<net.Socket>();
  private readonly listener: net.Server;

  constructor(to: Server, rate: number) {
    const brake = () =>
      new Transform({
        transform: (chunk: Buffer, _, done) => {
          this.free = Math.max(this.free, Date.now()) + (chunk.length / rate) * 1000;
          setTimeout(() => done(null, chunk), Math.max(0, this.free - Date.now()));
        },
      });
    this.listener = net.createServer((browser) => {
      if (this.broken) return browser.destroy();
      const server = net.connect(to.port, "127.0.0.1");
      browser.pipe(brake()).pipe(server);
      server.pipe(browser);
      for (const side of [browser, server]) {
        this.open.add(side);
        side.on("error", () => {});
        side.on("close", () => {
          this.open.delete(side);
          browser.destroy();
          server.destroy();
        });
      }
    });
  }

  start = () =>
    new Promise<void>((resolve) =>
      this.listener.listen(0, "127.0.0.1", () => {
        this.port = (this.listener.address() as net.AddressInfo).port;
        resolve();
      }),
    );

  cut() {
    this.broken = true;
    for (const side of this.open) side.destroy();
  }

  mend() {
    this.broken = false;
  }

  get url() {
    return `http://127.0.0.1:${this.port}`;
  }
}

/** `server` is new and empty, `ready` has the admin Alex, who is signed in on `page`. */
export const test = base.extend<{ server: Server; ready: Server; line: Line }>({
  server: async ({}, run) => {
    const server = new Server();
    await server.start();
    await run(server);
    await server.kill();
    rmSync(server.folder, { recursive: true, force: true, maxRetries: 5 });
  },
  ready: async ({ server, page }, run) => {
    await server.setUp();
    await signIn(page, server.url);
    await run(server);
  },
  line: async ({ ready }, run) => {
    const line = new Line(ready, 3_000_000);
    await line.start();
    await run(line);
    line.cut();
  },
});

export async function signIn(page: Page, url: string, name = "Alex", password = PASSWORD) {
  await page.goto(url);
  await page.getByLabel("Name").fill(name);
  await page.getByRole("textbox", { name: "Password" }).fill(password);
  await page.getByRole("button", { name: "Sign in", exact: true }).click();
  await page.getByRole("heading", { name: "Share files" }).waitFor();
}

export const file = (name: string, size: number, fill = 7) => ({ name, mimeType: "application/octet-stream", buffer: Buffer.alloc(size, fill) });

export const choose = (page: Page, ...files: ReturnType<typeof file>[]) => page.locator("input[type=file]").first().setInputFiles(files);

export const linkOn = async (page: Page) => (await page.locator('a[href*="/s/"]').last().getAttribute("href"))!;
