/// <reference lib="webworker" />
// Sends the files of one upload. It runs beside the page, so hashing never makes the page stutter.
import { createBLAKE3 } from "hash-wasm";
import { fileKey, INSIDE, PIECE as SEALED, sealedSize, sealPiece } from "~/secret/format";
import { fromFile, pictureInside } from "~/share/inside";
import { viewerOf } from "~/share/kinds";

/** `n` is the number of a file in an encrypted link, and `secret` what encrypts it. */
export type Start = { share: string; token: string; files: { id: string; file: File; n?: number; known?: boolean }[]; resume: boolean; secret?: string };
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
/** An encrypted part has to be in the memory as a whole. */
const LARGEST_SEALED = 16 * MIB;
/** So long the server may compare a file before it is sent after all */
const LONGEST_COMPARE = 120_000;

type Part = { id: string; file: File; n?: number; start: number; size: number };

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
let secret: string | undefined;
let largest = LARGEST;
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
async function call(method: string, path: string, body: unknown = {}): Promise<any> {
  for (let wait = 1000; ; wait = Math.min(wait * 2, 15_000)) {
    try {
      const response = await fetch(`/api/v1${path}`, {
        method,
        headers: { authorization: `Bearer ${token}`, "content-type": "application/json" },
        body: method === "GET" ? undefined : JSON.stringify(body),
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

async function hashOf(file: File, hasher: Awaited<ReturnType<typeof createBLAKE3>>, from = 0, to = file.size): Promise<string> {
  hasher.init();
  for (let at = from; at < to; at += PIECE) {
    const bytes = await file
      .slice(at, Math.min(at + PIECE, to))
      .arrayBuffer()
      .catch(() => {
        throw new Refused("file_changed", "", file.name);
      });
    hasher.update(new Uint8Array(bytes));
  }
  return hasher.digest("hex");
}

/** Files that the server has from another link of the same person need not be sent. Returns the ones that do. */
async function compare(files: Start["files"]): Promise<Start["files"]> {
  const left: Start["files"] = [];
  const hasher = await createBLAKE3();
  for (const one of files) {
    const hash = await hashOf(one.file, hasher);
    const start = performance.now();
    let answer: { same: boolean; pending: boolean };
    do answer = await call("POST", `/uploads/${one.id}/same`, { hash });
    while (answer.pending && performance.now() - start < LONGEST_COMPARE);
    if (answer.same) safe += one.file.size;
    else left.push(one);
  }
  return left;
}

/** While some are compared, the others are on their way already. */
async function* all(files: Start["files"], resume: boolean): AsyncGenerator<Part> {
  const isKnown = (one: Start["files"][number]) => !resume && !!one.known;
  const left = compare(files.filter(isKnown));
  // Its error is told below, and not before somebody listens.
  left.catch(() => {});
  yield* parts(files.filter((one) => !isKnown(one)), resume);
  yield* parts(await left, false);
}

async function* parts(files: Start["files"], resume: boolean): AsyncGenerator<Part> {
  for (const { id, file, n } of files) {
    const whole = secret ? sealedSize(file.size) : file.size;
    const missing = await gaps(id, whole, resume);
    safe += whole - missing.reduce((sum, [from, to]) => sum + to - from, 0);
    for (const [from, to] of missing) {
      for (let start = from; start < to; ) {
        const size = Math.min(partSize, to - start);
        yield { id, file, n, start, size };
        start += size;
      }
    }
  }
}

type Answer = { status: number; code?: string; message?: string };

/** `fetch` cannot tell how much was sent, so this is the old way. */
function put(lane: number, part: Part, body: Blob, hash: string): Promise<Answer> {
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
    request.send(body);
  });
}

/** Encrypts one part. It starts and ends between two pieces, because the parts of an upload are whole MiB. */
async function seal(part: Part, hasher: Awaited<ReturnType<typeof createBLAKE3>>): Promise<{ body: Blob; hash: string }> {
  const key = await fileKey(secret!, part.n!);
  const pieces: Uint8Array<ArrayBuffer>[] = [];
  hasher.init();
  for (let index = part.start / SEALED; index * SEALED < part.start + part.size; index++) {
    const plain = await part.file
      .slice(index * INSIDE, (index + 1) * INSIDE)
      .arrayBuffer()
      .catch(() => {
        throw new Refused("file_changed", "", part.file.name);
      });
    const piece = await sealPiece(key, index, plain);
    hasher.update(piece);
    pieces.push(piece);
  }
  return { body: new Blob(pieces), hash: hasher.digest("hex") };
}

async function open(part: Part, hasher: Awaited<ReturnType<typeof createBLAKE3>>): Promise<{ body: Blob; hash: string }> {
  const end = part.start + part.size;
  return { body: part.file.slice(part.start, end), hash: await hashOf(part.file, hasher, part.start, end) };
}

async function lane(number: number, queue: AsyncGenerator<Part>) {
  const hasher = await createBLAKE3();
  for await (const part of queue) {
    const { body, hash } = await (secret ? seal : open)(part, hasher);
    let damaged = 0;
    for (let wait = 1000; ; wait = Math.min(wait * 2, 15_000)) {
      const start = performance.now();
      running.set(number, 0);
      const answer = await put(number, part, body, hash);
      running.delete(number);
      if (answer.status === 200) {
        offline = false;
        safe += part.size;
        const perSecond = part.size / ((performance.now() - start) / 1000);
        partSize = Math.min(largest, Math.max(SMALLEST, Math.floor((perSecond * SECONDS) / MIB) * MIB));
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

const PICTURE = /\.(jpe?g|png|webp|gif|avif|bmp|hei[cf])$/i;
const PREVIEW = 640;

/**
 * Small pictures for the gallery and for link cards. They are made here, so the server never has to open a picture
 * that a stranger sent. Without one, everything else still works.
 */
async function thumbs(files: Start["files"]) {
  if (typeof OffscreenCanvas === "undefined") return;
  for (const { id, file } of files) {
    const inside = ["raw", "psd"].find((kind) => kind === viewerOf(file.name)?.[0]);
    if (!inside && (!PICTURE.test(file.name) || file.size > 60 * MIB)) continue;
    try {
      const picture = await createImageBitmap(inside ? await pictureInside(inside, fromFile(file), file.size) : file);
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
  // A preview would show the server what is in the picture.
  const pictures = secret ? Promise.resolve() : thumbs(files);
  const queue = all(files, resume);
  await Promise.all(Array.from({ length: LANES }, (_, i) => lane(i, queue)));
  report();
  tell({ kind: "finishing" });
  await pictures;
  await call("POST", `/shares/${share}/complete`);
  tell({ kind: "done" });
}

onmessage = (event: MessageEvent<Start>) => {
  ({ token, secret } = event.data);
  if (secret) largest = LARGEST_SEALED;
  const timer = setInterval(report, 250);
  run(event.data)
    .catch((error) => {
      const known = error instanceof Refused;
      tell({ kind: "failed", code: known ? error.code : "unknown", message: known ? error.message : String(error), file: known ? error.file : undefined });
    })
    .finally(() => clearInterval(timer));
};
