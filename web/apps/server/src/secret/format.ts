// How the files of an encrypted link are written. The app does the same in `crates/bf-client/src/secret.rs`,
// and docs/encrypted-links.md describes it.

/** One piece of an encrypted file: 12 bytes of chance, the content, and 16 bytes that show every change */
export const PIECE = 1 << 20;
const NONCE = 12;
const EXTRA = NONCE + 16;
/** So much of the file is in one piece. */
export const INSIDE = PIECE - EXTRA;

export type Named = { path: string; size: number; modified: number | null };
export type Info = { title: string; message: string; files: Named[] };

export const sealedSize = (size: number) => size + Math.ceil(size / INSIDE) * EXTRA;
/** How long this piece is, as it lies on the server */
export const pieceSize = (size: number, index: number) => Math.min(PIECE, sealedSize(size) - index * PIECE);

/** Browsers do this only on pages that came encrypted themselves. */
export const canEncrypt = () => typeof crypto !== "undefined" && !!crypto.subtle;

function encode(bytes: Uint8Array): string {
  let text = "";
  for (let at = 0; at < bytes.length; at += 0x6000) text += btoa(String.fromCharCode(...bytes.subarray(at, at + 0x6000)));
  return text.replaceAll("+", "-").replaceAll("/", "_").replace(/=+$/, "");
}

function decode(text: string): Uint8Array<ArrayBuffer> {
  const plain = atob(text.replaceAll("-", "+").replaceAll("_", "/"));
  const bytes = new Uint8Array(plain.length);
  for (let i = 0; i < plain.length; i++) bytes[i] = plain.charCodeAt(i);
  return bytes;
}

/** What stands behind the # of the link */
export const newSecret = () => encode(crypto.getRandomValues(new Uint8Array(16)));

export const isSecret = (text: string) => /^[\w-]{22}$/.test(text);

/** Every file has a key of its own, so the server cannot pass off one as another. */
async function keyFor(secret: string, what: string): Promise<CryptoKey> {
  const base = await crypto.subtle.importKey("raw", decode(secret), "HKDF", false, ["deriveKey"]);
  // The first name of this project. With another word here, no older link could be opened.
  const how = { name: "HKDF", hash: "SHA-256", salt: new Uint8Array(0), info: new TextEncoder().encode(`bulkshare ${what}`) };
  return crypto.subtle.deriveKey(how, base, { name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
}

/** `n`: its name on the server, starting with 1 */
export const fileKey = (secret: string, n: number) => keyFor(secret, `file 1 ${n}`);

/** The place in the file belongs to the seal, so pieces cannot change places. */
function place(index: number) {
  const bytes = new Uint8Array(8);
  new DataView(bytes.buffer).setBigUint64(0, BigInt(index), true);
  return bytes;
}

export async function sealPiece(key: CryptoKey, index: number, plain: BufferSource): Promise<Uint8Array<ArrayBuffer>> {
  const iv = crypto.getRandomValues(new Uint8Array(NONCE));
  const sealed = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: place(index) }, key, plain);
  const all = new Uint8Array(NONCE + sealed.byteLength);
  all.set(iv);
  all.set(new Uint8Array(sealed), NONCE);
  return all;
}

export async function openPiece(key: CryptoKey, index: number, sealed: Uint8Array<ArrayBuffer>): Promise<Uint8Array<ArrayBuffer>> {
  const how = { name: "AES-GCM", iv: sealed.subarray(0, NONCE), additionalData: place(index) };
  return new Uint8Array(await crypto.subtle.decrypt(how, key, sealed.subarray(NONCE)));
}

/** Names, title and message, for the server to keep */
export async function sealInfo(secret: string, { title, message, files }: Info): Promise<string> {
  const plain = JSON.stringify({ v: 1, title, message, files: files.map(({ path, size, modified }) => [path, size, modified]) });
  return encode(await sealPiece(await keyFor(secret, "info 1"), 0, new TextEncoder().encode(plain)));
}

/** Fails if the secret is wrong. Whoever made the link could write anything into the names. */
export async function openInfo(secret: string, sealed: string): Promise<Info> {
  const plain = await openPiece(await keyFor(secret, "info 1"), 0, decode(sealed));
  const { title, message, files } = JSON.parse(new TextDecoder().decode(plain));
  return {
    title: String(title ?? ""),
    message: String(message ?? ""),
    files: (files as [string, number, number | null][]).map(([path, size, modified]) => ({ path: safe(String(path)), size: Number(size), modified })),
  };
}

/** No way out of the folder that somebody unpacks a zip into, and no letters that turn "gpj.exe" around */
function safe(path: string): string {
  const parts = path
    .split(/[/\\]/)
    // oxlint-disable-next-line no-control-regex
    .map((part) => part.replace(/[\u0000-\u001f\u007f<>:"|?*\u061c\u200e\u200f\u202a-\u202e\u2066-\u2069]/g, "_").trim())
    .filter((part) => part && !/^\.+$/.test(part));
  return parts.join("/") || "file";
}
