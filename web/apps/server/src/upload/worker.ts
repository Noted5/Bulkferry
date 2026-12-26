/// <reference lib="webworker" />
// Sends the files of one upload. It runs beside the page, so hashing never makes the page stutter.
import { createBLAKE3 } from "hash-wasm";

export type Start = { share: string; token: string; files: { id: string; file: File }[]; resume: boolean };
export type News =
  | { kind: "progress"; sent: number; speed: number; offline: boolean }
  | { kind: "finishing" }
  | { kind: "done" }
  | { kind: "failed"; code: string; message: string; file?: string };

const MIB = 1 << 20;
const SMALLEST = 8 * MIB;
const LARGEST = 90 * MIB;
/** A part should take about this long: short enough for proxies, long enough to be worth a request. */
const SECONDS = 10;
const LANES = 4;
/** Read in pieces, so that a phone does not have to hold whole parts in its memory. */
const PIECE = 4 * MIB;

type Part = { id: string; file: File; start: number; size: number };

class Refused extends Error {
  code: string;
  file?: string;
  constructor(code: string, message: string, file?: string) {
    super(message);
    this.code = code;
    this.file = file;
  }
}

const tell = (news: News) => postMessage(news);
const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

let token = "";
let partSize = SMALLEST;
let safe = 0;
let offline = false;
const running = new Map<number, number>();
const samples: [number, number][] = [];

const sent = () => safe + [...running.values()].reduce((sum, n) => sum + n, 0);

function speed(): number {
  const [first, last] = [samples[0], samples[samples.length - 1]];
  return !first || last[0] - first[0] < 500 ? 0 : Math.max(0, ((last[1] - first[1]) / (last[0] - first[0])) * 1000);
}

function report() {
  const now = performance.now();
  samples.push([now, sent()]);
  while (samples.length > 2 && now - samples[0][0] > 10_000) samples.shift();
  tell({ kind: "progress", sent: sent(), speed: speed(), offline });
}

/** Tries until it works. Only an answer that will not change ends it. */
async function call(method: string, path: string): Promise<any> {
  for (let wait = 1000; ; wait = Math.min(wait * 2, 15_000)) {
    try {
      const response = await fetch(`/api/v1${path}`, {
        method,
        headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
        body: method === "GET" ? undefined : "{}",
      });
      if (response.ok) {
        offline = false;
        return await response.json();
      }
      if (response.status < 500 && response.status !== 429) {
        const { error } = await response.json();
        throw new Refused(error.code, error.message);
      }
    } catch (error) {
      if (error instanceof Refused) throw error;
      offline = true;
    }
    await sleep(wait);
  }
}

/** What is not on the server yet, as ranges. */
async function gaps(id: string, size: number, resume: boolean): Promise<[number, number][]> {
  if (size === 0) return [];
  if (!resume) return [[0, size]];
  const { parts } = (await call("GET", `/uploads/${id}`)) as { parts: { n: number; size: number }[] };
  const missing: [number, number][] = [];
  let at = 0;
  for (const part of parts) {
    if (part.n * MIB > at) missing.push([at, part.n * MIB]);
    at = part.n * MIB + part.size;
  }
  if (at < size) missing.push([at, size]);
  return missing;
}

async function* parts(files: Start["files"], resume: boolean): AsyncGenerator<Part> {
  for (const { id, file } of files) {
    const missing = await gaps(id, file.size, resume);
    safe += file.size - missing.reduce((sum, [from, to]) => sum + to - from, 0);
    for (const [from, to] of missing) {
      for (let start = from; start < to; ) {
        const size = Math.min(partSize, to - start);
        yield { id, file, start, size };
        start += size;
      }
    }
  }
}

type Answer = { status: number; code?: string; message?: string };

/** `fetch` cannot tell how much was sent, so this is the old way. */
function put(lane: number, part: Part, hash: string): Promise<Answer> {
  return new Promise((resolve) => {
    const request = new XMLHttpRequest();
    request.open("PUT", `/api/v1/uploads/${part.id}/parts/${part.start / MIB}`);
    request.setRequestHeader("authorization", `Bearer ${token}`);
    request.setRequestHeader("part-hash", hash);
    request.upload.onprogress = (event) => running.set(lane, event.loaded);
    request.onload = () => {
      try {
        const { error } = JSON.parse(request.responseText);
        resolve({ status: request.status, code: error?.code, message: error?.message });
      } catch {
        resolve({ status: request.status });
      }
    };
    request.onerror = request.onabort = request.ontimeout = () => resolve({ status: 0 });
    request.send(part.file.slice(part.start, part.start + part.size));
  });
}

async function lane(number: number, queue: AsyncGenerator<Part>) {
  const hasher = await createBLAKE3();
  for await (const part of queue) {
    hasher.init();
    for (let at = part.start; at < part.start + part.size; at += PIECE) {
      const piece = part.file.slice(at, Math.min(at + PIECE, part.start + part.size));
      const bytes = await piece.arrayBuffer().catch(() => {
        throw new Refused("file_changed", "", part.file.name);
      });
      hasher.update(new Uint8Array(bytes));
    }
    const hash = hasher.digest("hex");
    let damaged = 0;
    for (let wait = 1000; ; wait = Math.min(wait * 2, 15_000)) {
      const start = performance.now();
      running.set(number, 0);
      const answer = await put(number, part, hash);
      running.delete(number);
      if (answer.status === 200) {
        offline = false;
        safe += part.size;
        const perSecond = part.size / ((performance.now() - start) / 1000);
        partSize = Math.min(LARGEST, Math.max(SMALLEST, Math.floor((perSecond * SECONDS) / MIB) * MIB));
        break;
      }
      // Once can be bad luck. Again and again means that the file is being changed right now.
      if (answer.code === "damaged" && ++damaged > 2) throw new Refused("file_changed", "", part.file.name);
      // Lost on the way, damaged, replaced by a second try, or the server is busy: all of this can pass.
      const again = [0, 408, 422, 429].includes(answer.status) || answer.status >= 500 || answer.code === "replaced";
      if (!again || answer.code === "disk_full" || answer.code === "invalid") {
        throw new Refused(answer.code ?? "unknown", answer.message ?? "");
      }
      if (answer.status === 0) {
        offline = true;
        // A slow connection does better with small parts.
        partSize = SMALLEST;
      }
      await sleep(wait);
    }
  }
}

const PICTURE = /\.(jpe?g|png|webp|gif|avif|bmp)$/i;
const PREVIEW = 640;

/**
 * Small pictures for the gallery and for link cards. They are made here, so the server never has to open a picture
 * that a stranger sent. Without one, everything else still works.
 */
async function thumbs(files: Start["files"]) {
  if (typeof OffscreenCanvas === "undefined") return;
  for (const { id, file } of files) {
    if (!PICTURE.test(file.name) || file.size > 60 * MIB) continue;
    try {
      const picture = await createImageBitmap(file);
      const scale = Math.min(1, PREVIEW / Math.max(picture.width, picture.height));
      const canvas = new OffscreenCanvas(Math.max(1, Math.round(picture.width * scale)), Math.max(1, Math.round(picture.height * scale)));
      const context = canvas.getContext("2d");
      if (!context) return;
      // JPEG knows no transparency, and chats show it best.
      context.fillStyle = "white";
      context.fillRect(0, 0, canvas.width, canvas.height);
      context.imageSmoothingQuality = "high";
      context.drawImage(picture, 0, 0, canvas.width, canvas.height);
      picture.close();
      const body = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.8 });
      const headers = { authorization: `Bearer ${token}`, "content-type": "application/octet-stream" };
      await fetch(`/api/v1/uploads/${id}/thumb`, { method: "PUT", headers, body });
    } catch {
      // Not a picture after all, or the connection is gone.
    }
  }
}

async function run({ share, files, resume }: Start) {
  const pictures = thumbs(files);
  const queue = parts(files, resume);
  await Promise.all(Array.from({ length: LANES }, (_, i) => lane(i, queue)));
  report();
  tell({ kind: "finishing" });
  await pictures;
  await call("POST", `/shares/${share}/complete`);
  tell({ kind: "done" });
}

onmessage = (event: MessageEvent<Start>) => {
  token = event.data.token;
  const timer = setInterval(report, 250);
  run(event.data)
    .catch((error) => {
      const known = error instanceof Refused;
      tell({ kind: "failed", code: known ? error.code : "unknown", message: known ? error.message : String(error), file: known ? error.file : undefined });
    })
    .finally(() => clearInterval(timer));
};
