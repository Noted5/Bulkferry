// Finds the finished picture inside camera and Photoshop files. It runs in the browser of the visitor, or of the
// sender, so the server never opens such a file. It believes nothing that the file says about itself.

/** The bytes from `from` up to `to`, or fewer at the end of the file */
export type Read = (from: number, to: number) => Promise<Uint8Array<ArrayBuffer>>;

export class NoPicture extends Error {
  why: "none" | "large";
  constructor(why: "none" | "large" = "none") {
    super(why);
    this.why = why;
  }
}

export const fromFile =
  (file: Blob): Read =>
  async (from, to) =>
    new Uint8Array(await file.slice(from, to).arrayBuffer());

export const fromAddress =
  (url: string, size: number, signal: AbortSignal): Read =>
  async (from, to) => {
    signal.throwIfAborted();
    if (from >= Math.min(to, size)) return new Uint8Array(0);
    const answer = await fetch(url, { signal, headers: { range: `bytes=${from}-${Math.min(to, size) - 1}` } });
    if (answer.status !== 206) throw new Error("no part");
    return new Uint8Array(await answer.arrayBuffer());
  };

const BLOCK = 64 << 10;

/** Many small looks close to each other become one request. */
function nearby(read: Read, size: number) {
  const blocks = new Map<number, Promise<Uint8Array<ArrayBuffer>>>();
  return async (at: number, length: number) => {
    if (!(at >= 0) || at + length > size) throw new NoPicture();
    const all = new Uint8Array(length);
    for (let n = Math.floor(at / BLOCK); n * BLOCK < at + length; n++) {
      let block = blocks.get(n);
      if (!block) blocks.set(n, (block = read(n * BLOCK, (n + 1) * BLOCK)));
      const bytes = (await block).subarray(Math.max(0, at - n * BLOCK), at + length - n * BLOCK);
      all.set(bytes, Math.max(0, n * BLOCK - at));
    }
    return new DataView(all.buffer);
  };
}
type Look = ReturnType<typeof nearby>;

const text = (view: DataView, at: number, length: number) => String.fromCharCode(...new Uint8Array(view.buffer, view.byteOffset + at, length));

// JPEG

type Jpeg = { at: number; size: number; width: number; height: number; turned: boolean };

/** Camera files also keep their sensor data as a kind of JPEG that no browser can show. */
async function jpeg(look: Look, at: number, size: number): Promise<Jpeg | undefined> {
  if ((await look(at, 2)).getUint16(0) !== 0xffd8) return;
  let turned = false;
  for (let place = at + 2, n = 0; n < 200 && place + 20 < at + size; n++) {
    const head = await look(place, 18);
    const mark = head.getUint8(1);
    if (head.getUint8(0) !== 0xff) return;
    if (mark === 0xff) {
      place++;
      continue;
    }
    if (mark === 0xe1 && text(head, 4, 4) === "Exif") {
      const inner: Look = (from, length) => look(place + 10 + from, length);
      turned ||= (await tiff(inner).catch(() => undefined))?.turn !== undefined;
    }
    if (mark >= 0xc0 && mark <= 0xc2) {
      const [height, width] = [head.getUint16(5), head.getUint16(7)];
      return head.getUint8(4) === 8 && width && height ? { at, size, width, height, turned } : undefined;
    }
    if (mark === 0xd9 || mark === 0xda || (mark > 0xc2 && mark < 0xd0 && mark !== 0xc4)) return;
    place += 2 + head.getUint16(2);
  }
}

/** Large enough for a screen, and as few bytes as possible. */
function best(all: Jpeg[]): Jpeg | undefined {
  const long = (one: Jpeg) => Math.max(one.width, one.height);
  const enough = all.filter((one) => long(one) >= 1600).sort((a, b) => a.size - b.size);
  return enough[0] ?? all.sort((a, b) => long(b) - long(a))[0];
}

/** The picture often lies on its side, and only the camera file says so. */
function turnedBy(turn: number) {
  const mark = [0xff, 0xe1, 0, 34, 0x45, 0x78, 0x69, 0x66, 0, 0, 0x4d, 0x4d, 0, 42, 0, 0, 0, 8, 0, 1, 1, 0x12, 0, 3, 0, 0, 0, 1, 0, turn, 0, 0, 0, 0, 0, 0];
  return new Uint8Array(mark);
}

async function cut(read: Read, one: Jpeg | undefined, turn = 1) {
  if (!one) throw new NoPicture();
  const bytes = await read(one.at, one.at + one.size);
  const parts = !one.turned && turn > 1 && turn <= 8 ? [bytes.subarray(0, 2), turnedBy(turn), bytes.subarray(2)] : [bytes];
  return new Blob(parts, { type: "image/jpeg" });
}

// Camera files

const WIDTH: Record<number, number> = { 1: 1, 2: 1, 3: 2, 4: 4, 7: 1, 13: 4 };

/** Most camera files are TIFF files, with the pictures in lists that point at each other. */
async function tiff(look: Look) {
  const start = await look(0, 8);
  const little = start.getUint16(0) === 0x4949;
  // 42 is TIFF. The others are Olympus and Panasonic.
  if ((!little && start.getUint16(0) !== 0x4d4d) || ![42, 0x4f52, 0x5352, 0x55].includes(start.getUint16(2, little))) throw new NoPicture();
  const lists = [start.getUint32(4, little)];
  const found: [number, number][] = [];
  let turn: number | undefined;
  for (let n = 0; n < lists.length && n < 30; n++) {
    const at = lists[n];
    if (!at || lists.indexOf(at) < n) continue;
    const many = (await look(at, 2)).getUint16(0, little);
    if (many > 500) continue;
    const list = await look(at + 2, many * 12 + 4);
    const tags = new Map<number, number[]>();
    for (let i = 0; i < many; i++) {
      const [tag, type, count] = [list.getUint16(i * 12, little), list.getUint16(i * 12 + 2, little), list.getUint32(i * 12 + 4, little)];
      const width = WIDTH[type];
      if (tag === 0x2e) found.push([list.getUint32(i * 12 + 8, little), count]);
      if (![0x111, 0x112, 0x117, 0x14a, 0x201, 0x202].includes(tag) || !width || count > 20) continue;
      const far = width * count > 4;
      const values = far ? await look(list.getUint32(i * 12 + 8, little), width * count) : list;
      const first = far ? 0 : i * 12 + 8;
      tags.set(tag, Array.from({ length: count }, (_, k) => (width === 2 ? values.getUint16(first + k * 2, little) : width === 4 ? values.getUint32(first + k * 4, little) : values.getUint8(first + k))));
    }
    if (n === 0) turn = tags.get(0x112)?.[0];
    for (const [from, size] of [[0x111, 0x117], [0x201, 0x202]]) {
      const [a, b] = [tags.get(from), tags.get(size)];
      if (a?.length === 1 && b?.length === 1) found.push([a[0], b[0]]);
    }
    lists.push(list.getUint32(many * 12, little), ...(tags.get(0x14a) ?? []));
  }
  return { found, turn };
}

/** Some makers hide the picture in notes of their own. It lies in front of the sensor data. */
async function search(read: Read, most: number, look: Look, size: number): Promise<Jpeg[]> {
  const bytes = await read(0, most);
  const all: Jpeg[] = [];
  for (let at = 0; at + 3 < bytes.length; at++) {
    if (bytes[at] !== 0xff || bytes[at + 1] !== 0xd8 || bytes[at + 2] !== 0xff) continue;
    const one = await jpeg(look, at, size - at).catch(() => undefined);
    if (!one) continue;
    const end = endOf(bytes, at);
    if (!end) continue;
    all.push({ ...one, size: end - at });
    at = end - 1;
  }
  return all;
}

function endOf(bytes: Uint8Array, start: number): number | undefined {
  let at = start + 2;
  while (at + 4 < bytes.length && bytes[at] === 0xff && bytes[at + 1] !== 0xda) at += bytes[at + 1] === 0xff ? 1 : 2 + (bytes[at + 2] << 8) + bytes[at + 3];
  for (; at + 1 < bytes.length; at++) if (bytes[at] === 0xff && bytes[at + 1] === 0xd9) return at + 2;
}

/** Newer Canon files consist of boxes, like a film. */
async function boxes(look: Look, size: number) {
  const found: [number, number][] = [];
  let turn: number | undefined;
  for (let at = 0, n = 0; at + 16 <= size && n < 50; n++) {
    const head = await look(at, 16);
    const long = head.getUint32(0) === 1;
    const length = long ? Number(head.getBigUint64(8)) : head.getUint32(0);
    const kind = text(head, 4, 4);
    if (length < 8) break;
    if (kind === "moov" || (kind === "uuid" && length < 20 << 20)) {
      const start = await look(at, Math.min(length, 4096, size - at));
      for (let i = 8; i + 24 < start.byteLength; i++) {
        const name = start.getUint32(i);
        if (name === 0x434d5431) {
          const place = at + i + 4;
          turn ??= (await tiff((from, many) => look(place + from, many)).catch(() => undefined))?.turn;
        } else if (name === 0x50525657) {
          for (let k = i + 4; k < i + 22; k++) if (start.getUint16(k) === 0xffd8) found.push([at + k, length - k]);
        }
      }
    }
    at += length;
  }
  return { found, turn };
}

async function camera(read: Read, size: number): Promise<Blob> {
  const look = nearby(read, size);
  const start = await look(0, 92);
  const kind = text(start, 0, 8);
  const places =
    kind === "FUJIFILM" ? { found: [[start.getUint32(84), start.getUint32(88)] as [number, number]], turn: undefined } : kind.slice(4) === "ftyp" ? await boxes(look, size) : await tiff(look);
  const all: Jpeg[] = [];
  for (const [at, length] of places.found) {
    const one = at + length <= size && length > 100 ? await jpeg(look, at, length).catch(() => undefined) : undefined;
    if (one) all.push(one);
  }
  for (const most of [3 << 19, 4 << 20]) {
    if (!all.some((one) => Math.max(one.width, one.height) >= 1000)) all.push(...(await search(read, Math.min(size, most), look, size)));
  }
  return cut(read, best(all), places.turn);
}

// Photoshop

const LONGEST = 2400;
const MOST = 300 << 20;
/** A tiny file can claim to be huge. */
const MOST_PIXELS = 300_000_000;
const PIECE = 4 << 20;
const MODES: Record<number, number> = { 0: 1, 1: 1, 2: 1, 3: 3, 4: 4, 8: 1, 9: 3 };

/** The stored picture is packed line by line, one colour after the other. */
async function photoshop(read: Read, size: number): Promise<Blob> {
  const look = nearby(read, size);
  const head = await look(0, 30);
  const big = head.getUint16(4) === 2;
  const [channels, height, width, depth, mode] = [head.getUint16(12), head.getUint32(14), head.getUint32(18), head.getUint16(22), head.getUint16(24)];
  const colors = MODES[mode];
  const allowed = mode === 0 ? [1] : mode === 2 ? [8] : [8, 16, 32];
  if (text(head, 0, 4) !== "8BPS" || !colors || channels < colors || !allowed.includes(depth) || !width || !height) throw new NoPicture();
  if (width * height > MOST_PIXELS) throw new NoPicture("large");
  const table = mode === 2 ? await look(30, 768) : undefined;
  let at = 30 + head.getUint32(26);
  const resources = (await look(at, 4)).getUint32(0);
  await check(look, at + 4, resources);
  at += 4 + resources;
  const layers = await look(at, 8);
  at += big ? 8 + Number(layers.getBigUint64(0)) : 4 + layers.getUint32(0);
  const packed = (await look(at, 2)).getUint16(0);
  at += 2;
  if (packed > 1) throw new NoPicture();

  const line = Math.ceil((width * depth) / 8);
  const lines = height * colors;
  const feed = reader(read, size, at);
  let counts: DataView | undefined;
  if (packed) {
    const wide = big ? 4 : 2;
    if (height * channels * wide > size) throw new NoPicture();
    const bytes = await feed(height * channels * wide);
    counts = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
  }
  const count = (n: number) => (counts ? (big ? counts.getUint32(n * 4) : counts.getUint16(n * 2)) : line);
  let whole = 0;
  for (let n = 0; n < lines; n++) whole += count(n);
  if (whole > MOST) throw new NoPicture("large");

  const step = Math.max(1, Math.ceil(Math.max(width, height) / LONGEST));
  const [wide, tall] = [Math.ceil(width / step), Math.ceil(height / step)];
  const planes = Array.from({ length: table ? 3 : colors }, () => new Uint8ClampedArray(wide * tall));
  const open = new Uint8Array(line);
  const sums = planes.map(() => new Float32Array(wide));
  let rest = performance.now();
  for (let color = 0; color < colors; color++) {
    for (let y = 0; y < height; y++) {
      const data = await feed(count(color * height + y));
      // The page stays alive, and hears if nobody looks any more.
      if (performance.now() - rest > 12) {
        await pause();
        await read(0, 0);
        rest = performance.now();
      }
      const row = counts ? unpack(data, open) : data;
      const values = new DataView(row.buffer, row.byteOffset, line);
      for (let to = 0, x = 0; to < wide; to++) {
        const stop = Math.min(x + step, width);
        if (table) for (; x < stop; x++) for (let c = 0; c < 3; c++) sums[c][to] += table.getUint8(c * 256 + row[x]);
        else {
          let sum = 0;
          if (depth === 8) for (; x < stop; x++) sum += row[x];
          else if (depth === 16) for (; x < stop; x++) sum += values.getUint16(x * 2) / 257;
          else if (depth === 32) for (; x < stop; x++) sum += light(values.getFloat32(x * 4));
          else for (; x < stop; x++) sum += (row[x >> 3] >> (7 - (x & 7))) & 1 ? 0 : 255;
          sums[color][to] += sum;
        }
      }
      if ((y + 1) % step && y + 1 < height) continue;
      const high = (y % step) + 1;
      const target = Math.floor(y / step) * wide;
      for (const [c, plane] of planes.entries()) {
        if (!table && c !== color) continue;
        for (let x = 0; x < wide; x++) plane[target + x] = sums[c][x] / (high * Math.min(step, width - x * step));
        sums[c].fill(0);
      }
    }
  }

  const canvas = new OffscreenCanvas(wide, tall);
  const context = canvas.getContext("2d");
  if (!context) throw new NoPicture();
  const picture = context.createImageData(wide, tall);
  paint(picture.data, planes, mode);
  context.putImageData(picture, 0, 0);
  return canvas.convertToBlob({ type: "image/jpeg", quality: 0.92 });
}

/** Photoshop can leave the finished picture out. Then there is only an empty one, and a note about it. */
async function check(look: Look, from: number, length: number) {
  for (let at = from; at + 12 < from + length; ) {
    const head = await look(at, 12);
    if (text(head, 0, 4) !== "8BIM") return;
    const name = 2 * Math.floor((head.getUint8(6) + 2) / 2);
    const size = (await look(at + 6 + name, 4)).getUint32(0);
    if (head.getUint16(4) === 1057) {
      if (size > 4 && !(await look(at + 14 + name, 1)).getUint8(0)) throw new NoPicture();
      return;
    }
    at += 10 + name + size + (size % 2);
  }
}

/** Hands out the next bytes, one after the other. */
function reader(read: Read, size: number, start: number) {
  let [at, piece] = [start, new Uint8Array(0)];
  return async (length: number) => {
    while (piece.length < length) {
      const more = await read(at, Math.min(size, at + Math.max(PIECE, length - piece.length)));
      if (!more.length) throw new NoPicture();
      const all = new Uint8Array(piece.length + more.length);
      all.set(piece);
      all.set(more, piece.length);
      [at, piece] = [at + more.length, all];
    }
    const some = piece.subarray(0, length);
    piece = piece.subarray(length);
    return some;
  };
}

/** Browsers make timers wait much longer, most of all in a tab that is not in front. */
const pause = () =>
  new Promise<void>((resolve) => {
    const { port1, port2 } = new MessageChannel();
    port1.onmessage = () => {
      port1.close();
      resolve();
    };
    port2.postMessage(0);
  });

/** PackBits: a number says how many bytes follow, or how often the next one counts. */
function unpack(data: Uint8Array, open: Uint8Array): Uint8Array {
  let to = 0;
  for (let at = 0; at < data.length && to < open.length; ) {
    const n = data[at++];
    if (n < 128) {
      for (let left = Math.min(n + 1, open.length - to); left > 0; left--) open[to++] = data[at++];
    } else if (n > 128) {
      open.fill(data[at++], to, to + 257 - n);
      to += 257 - n;
    }
  }
  return open.fill(0, Math.min(to, open.length));
}

function paint(out: Uint8ClampedArray, [a, b, c, k]: Uint8ClampedArray[], mode: number) {
  for (let i = 0, to = 0; i < a.length; i++, to += 4) {
    out[to + 3] = 255;
    if (mode === 4) {
      // Ink, stored the other way round
      out[to] = (a[i] * k[i]) / 255;
      out[to + 1] = (b[i] * k[i]) / 255;
      out[to + 2] = (c[i] * k[i]) / 255;
    } else if (mode === 9) {
      out.set(lab((a[i] * 100) / 255, b[i] - 128, c[i] - 128), to);
    } else {
      out[to] = a[i];
      out[to + 1] = (b ?? a)[i];
      out[to + 2] = (c ?? a)[i];
    }
  }
}

/** From an amount of light to the number that a screen gets */
function light(amount: number) {
  const v = Math.min(1, Math.max(0, amount));
  return 255 * (v <= 0.0031308 ? 12.92 * v : 1.055 * v ** (1 / 2.4) - 0.055);
}

function lab(l: number, a: number, b: number): number[] {
  const y = (l + 16) / 116;
  const line = (v: number) => (v > 6 / 29 ? v ** 3 : (v - 4 / 29) * 3 * (6 / 29) ** 2);
  const [X, Y, Z] = [0.9642 * line(y + a / 500), line(y), 0.8249 * line(y - b / 200)];
  const linear = [3.1339 * X - 1.6169 * Y - 0.4906 * Z, -0.9788 * X + 1.9161 * Y + 0.0335 * Z, 0.0719 * X - 0.229 * Y + 1.4052 * Z];
  return linear.map(light);
}

export async function pictureInside(view: string, read: Read, size: number): Promise<Blob> {
  return view === "psd" ? photoshop(read, size) : camera(read, size);
}
