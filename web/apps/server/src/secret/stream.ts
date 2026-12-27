// Makes readable files, or one zip, out of encrypted files on the server. Runs in the service worker,
// and in the page where there is none.
import { createCRC32 } from "hash-wasm";
import { fileKey, INSIDE, openPiece, PIECE, pieceSize, sealedSize } from "./format";

export type Part = { url: string; n: number; path: string; size: number; modified: number | null };
export type Job = {
  secret: string;
  files: Part[];
  /** Missing: shown in the page */
  name?: string;
  /** Missing: the files go into one zip. */
  type?: string;
};

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
/** So often in a row the server may be silent */
const TRIES = 8;

/** The bytes from `from` up to `to`. If the connection breaks, it goes on with the piece that was missing. */
async function* plain(file: Part, secret: string, from: number, to: number): AsyncGenerator<Uint8Array<ArrayBuffer>> {
  if (from >= to) return;
  const key = await fileKey(secret, file.n);
  const last = Math.floor((to - 1) / INSIDE);
  let index = Math.floor(from / INSIDE);
  for (let tries = 0; index <= last; tries++) {
    if (tries > TRIES) throw new Error("silent");
    if (tries) await sleep(Math.min(500 * 2 ** tries, 15_000));
    const end = Math.min((last + 1) * PIECE, sealedSize(file.size));
    const answer = await fetch(file.url, { headers: { range: `bytes=${index * PIECE}-${end - 1}` } }).catch(() => undefined);
    if (!answer || answer.status === 429 || answer.status >= 500) continue;
    if (answer.status !== 206 || !answer.body) throw new Error("gone");
    const reader = answer.body.getReader();
    try {
      let piece = new Uint8Array(pieceSize(file.size, index));
      let filled = 0;
      while (index <= last) {
        const { value, done } = await reader.read().catch(() => ({ value: undefined, done: true }) as const);
        if (done) break;
        for (let at = 0; at < value.length; ) {
          const some = value.subarray(at, at + piece.length - filled);
          piece.set(some, filled);
          filled += some.length;
          at += some.length;
          if (filled < piece.length) break;
          const open = await openPiece(key, index, piece).catch(() => Promise.reject(new Error("damaged")));
          const start = index * INSIDE;
          yield open.subarray(Math.max(0, from - start), Math.min(open.length, to - start));
          index++;
          tries = 0;
          filled = 0;
          if (index > last) return;
          piece = new Uint8Array(pieceSize(file.size, index));
        }
      }
    } finally {
      reader.cancel().catch(() => {});
    }
  }
}

const BIG = 0xffffffff;
const utf8 = new TextEncoder();

/** Little endian numbers, as [how many bytes, value] */
function pack(...fields: [number, number][]): Uint8Array<ArrayBuffer> {
  const bytes = new Uint8Array(fields.reduce((sum, [size]) => sum + size, 0));
  const view = new DataView(bytes.buffer);
  let at = 0;
  for (const [size, value] of fields) {
    if (size === 2) view.setUint16(at, value, true);
    else if (size === 4) view.setUint32(at, value, true);
    else view.setBigUint64(at, BigInt(value), true);
    at += size;
  }
  return bytes;
}

function join(...parts: Uint8Array[]): Uint8Array<ArrayBuffer> {
  const all = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0));
  let at = 0;
  for (const part of parts) {
    all.set(part, at);
    at += part.length;
  }
  return all;
}

function clock(ms: number | null): [number, number] {
  const time = new Date(ms ?? Date.now());
  const year = Math.min(2107, Math.max(1980, time.getFullYear()));
  return [(time.getHours() << 11) | (time.getMinutes() << 5) | (time.getSeconds() >> 1), ((year - 1980) << 9) | ((time.getMonth() + 1) << 5) | time.getDate()];
}

/** The checksum is known only after the file, so it comes behind it (bit 3). Names are UTF-8 (bit 11). */
const FLAGS = 0x0808;

function head(file: Part): Uint8Array<ArrayBuffer> {
  const name = utf8.encode(file.path);
  const big = file.size >= BIG;
  const [time, day] = clock(file.modified);
  const size = big ? BIG : file.size;
  const extra = big ? pack([2, 1], [2, 16], [8, file.size], [8, file.size]) : new Uint8Array(0);
  return join(pack([4, 0x04034b50], [2, big ? 45 : 20], [2, FLAGS], [2, 0], [2, time], [2, day], [4, 0], [4, size], [4, size], [2, name.length], [2, extra.length]), name, extra);
}

function foot(file: Part, crc: number): Uint8Array<ArrayBuffer> {
  const width = file.size >= BIG ? 8 : 4;
  return pack([4, 0x08074b50], [4, crc], [width, file.size], [width, file.size]);
}

/** One line of the list at the end */
function line(file: Part, crc: number, offset: number): Uint8Array<ArrayBuffer> {
  const name = utf8.encode(file.path);
  const [big, far] = [file.size >= BIG, offset >= BIG];
  const [time, day] = clock(file.modified);
  const size = big ? BIG : file.size;
  const long: [number, number][] = [...(big ? ([[8, file.size], [8, file.size]] as [number, number][]) : []), ...(far ? ([[8, offset]] as [number, number][]) : [])];
  const extra = long.length ? pack([2, 1], [2, long.length * 8], ...long) : new Uint8Array(0);
  const version = big || far ? 45 : 20;
  return join(
    pack([4, 0x02014b50], [2, version], [2, version], [2, FLAGS], [2, 0], [2, time], [2, day], [4, crc], [4, size], [4, size]),
    pack([2, name.length], [2, extra.length], [2, 0], [2, 0], [2, 0], [4, 0], [4, far ? BIG : offset]),
    name,
    extra,
  );
}

function end(count: number, size: number, offset: number): Uint8Array<ArrayBuffer> {
  const big = count >= 0xffff || size >= BIG || offset >= BIG;
  const few = Math.min(count, 0xffff);
  const short = pack([4, 0x06054b50], [2, 0], [2, 0], [2, few], [2, few], [4, Math.min(size, BIG)], [4, Math.min(offset, BIG)], [2, 0]);
  if (!big) return short;
  const long = pack([4, 0x06064b50], [8, 44], [2, 45], [2, 45], [4, 0], [4, 0], [8, count], [8, count], [8, size], [8, offset]);
  return join(long, pack([4, 0x07064b50], [4, 0], [8, offset + size], [4, 1]), short);
}

/** Known before the download, because nothing is compressed */
export function zipSize(files: Part[]): number {
  let offset = 0;
  let list = 0;
  for (const file of files) {
    list += line(file, 0, offset).length;
    offset += head(file).length + file.size + foot(file, 0).length;
  }
  return offset + list + end(files.length, list, offset).length;
}

async function* zip(files: Part[], secret: string): AsyncGenerator<Uint8Array<ArrayBuffer>> {
  const hash = await createCRC32();
  const lines: Uint8Array[] = [];
  let offset = 0;
  for (const file of files) {
    const start = head(file);
    yield start;
    hash.init();
    for await (const bytes of plain(file, secret, 0, file.size)) {
      hash.update(bytes);
      yield bytes;
    }
    const crc = Number.parseInt(hash.digest("hex"), 16);
    lines.push(line(file, crc, offset));
    const stop = foot(file, crc);
    yield stop;
    offset += start.length + file.size + stop.length;
  }
  const list = join(...lines);
  yield list;
  yield end(files.length, list.length, offset);
}

export const sizeOf = (job: Job) => (job.type ? job.files[0].size : zipSize(job.files));

/** `[from, to)`, or nothing if the header asks for everything */
function range(header: string | null, size: number): [number, number] | undefined {
  const [, first, last] = /^bytes=(\d*)-(\d*)$/.exec(header ?? "") ?? [];
  if (first === undefined || (!first && !last)) return;
  const from = first ? Number(first) : Math.max(0, size - Number(last));
  const to = first && last ? Math.min(size, Number(last) + 1) : size;
  return from < to ? [from, to] : undefined;
}

/** The first name is for browsers that do not read the second one, and can hold only simple letters. */
function attachment(name: string): string {
  const simple = name.replace(/[^\x20-\x7e]|["\\%]/g, "_");
  const whole = encodeURIComponent(name).replace(/['()*]/g, (c) => `%${c.charCodeAt(0).toString(16)}`);
  return `attachment; filename="${simple}"; filename*=UTF-8''${whole}`;
}

/** What the server would answer if it could read the files. `tell` hears how much has left. */
export function respond(job: Job, wanted: string | null, tell: (sent: number, end?: string) => void): Response {
  const size = sizeOf(job);
  const part = job.type ? range(wanted, size) : undefined;
  const [from, to] = part ?? [0, size];
  const source = job.type ? plain(job.files[0], job.secret, from, to) : zip(job.files, job.secret);
  let sent = 0;
  const body = new ReadableStream<Uint8Array>(
    {
      async pull(control) {
        try {
          const { value, done } = await source.next();
          if (done) {
            control.close();
            tell(sent, "done");
          } else {
            sent += value.length;
            control.enqueue(value);
            tell(sent);
          }
        } catch (error) {
          tell(sent, error instanceof Error ? error.message : "unknown");
          control.error(error);
        }
      },
      async cancel() {
        tell(sent, "stopped");
        await source.return(undefined);
      },
    },
    { highWaterMark: 0 },
  );
  const headers = new Headers({
    "content-type": job.type ?? "application/zip",
    "content-length": String(to - from),
    "cache-control": "no-store",
    "x-content-type-options": "nosniff",
    // A file inside the page may not load or run anything. The server does the same with others.
    "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'self'",
    "cross-origin-resource-policy": "same-origin",
  });
  headers.set("content-disposition", job.name === undefined ? "inline" : attachment(job.name));
  if (job.type) headers.set("accept-ranges", "bytes");
  if (part) headers.set("content-range", `bytes ${from}-${to - 1}/${size}`);
  return new Response(body, { status: part ? 206 : 200, headers });
}
