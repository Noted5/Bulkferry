// Reads a form with files piece by piece. The browser could do it in one go, but it then holds everything in its memory,
// and hands out files above about one gigabyte empty, without an error.

export type Target = { write: (bytes: Uint8Array<ArrayBuffer>) => Promise<void>; close: () => Promise<void> };

/** A head with names is short. */
const LONGEST_HEAD = 64 << 10;
const utf8 = new TextEncoder();
const GAP = utf8.encode("\r\n\r\n");

function find(bytes: Uint8Array, wanted: Uint8Array): number {
  for (let at = bytes.indexOf(wanted[0]); at >= 0 && at + wanted.length <= bytes.length; at = bytes.indexOf(wanted[0], at + 1)) {
    let same = 1;
    while (same < wanted.length && bytes[at + same] === wanted[same]) same++;
    if (same === wanted.length) return at;
  }
  return -1;
}

function join(a: Uint8Array, b: Uint8Array): Uint8Array<ArrayBuffer> {
  const all = new Uint8Array(a.length + b.length);
  all.set(a);
  all.set(b, a.length);
  return all;
}

/** Browsers write these three signs in a name this way, and nothing else. */
const readable = (name: string) => name.replace(/%22/g, '"').replace(/%0D/gi, "").replace(/%0A/gi, "");

/** Calls `open` for every file. What it returns gets the content. Everything that is no file is left out. */
export async function receive(body: ReadableStream<Uint8Array<ArrayBuffer>>, kind: string, open: (name: string, type: string) => Promise<Target>) {
  const mark = /boundary="?([^";]+)/.exec(kind)?.[1];
  if (!mark) throw new Error("no form");
  const border = utf8.encode(`\r\n--${mark}`);
  const reader = body.getReader();
  // The first border has no line before it.
  let rest: Uint8Array<ArrayBuffer> = utf8.encode("\r\n");
  const more = async () => {
    const { value, done } = await reader.read();
    if (done) throw new Error("broken off");
    rest = join(rest, value);
  };
  let target: Target | undefined;
  for (;;) {
    const at = find(rest, border);
    if (at < 0) {
      // The end can be the beginning of a border.
      const safe = Math.max(0, rest.length - border.length);
      if (safe) await target?.write(rest.slice(0, safe));
      rest = rest.slice(safe);
      await more();
      continue;
    }
    if (at) await target?.write(rest.slice(0, at));
    await target?.close();
    target = undefined;
    rest = rest.slice(at + border.length);
    while (rest.length < 2) await more();
    if (rest[0] === 0x2d && rest[1] === 0x2d) return;
    let end = find(rest, GAP);
    while (end < 0) {
      if (rest.length > LONGEST_HEAD) throw new Error("no form");
      await more();
      end = find(rest, GAP);
    }
    const head = new TextDecoder().decode(rest.subarray(0, end));
    rest = rest.slice(end + GAP.length);
    const name = /^content-disposition:.*?;\s*filename="([^"\r\n]*)"/im.exec(head)?.[1];
    if (name) target = await open(readable(name), /^content-type:\s*([^\r\n]+)/im.exec(head)?.[1].trim() ?? "");
  }
}
