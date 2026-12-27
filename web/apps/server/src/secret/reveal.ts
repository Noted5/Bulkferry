import { get, type Share, type SharedFile } from "@/api";
import { type Info, openInfo } from "./format";

/** The same list as `viewer` in `downloads.rs`. The server cannot see the names. */
const KINDS: [SharedFile["view"], string, string][] = [
  ["image", "image/jpeg", "jpg jpeg"],
  ["image", "image/png", "png"],
  ["image", "image/gif", "gif"],
  ["image", "image/webp", "webp"],
  ["image", "image/avif", "avif"],
  ["image", "image/bmp", "bmp"],
  ["video", "video/mp4", "mp4 m4v mov"],
  ["video", "video/webm", "webm"],
  ["audio", "audio/mpeg", "mp3"],
  ["audio", "audio/mp4", "m4a"],
  ["audio", "audio/aac", "aac"],
  ["audio", "audio/ogg", "ogg oga opus"],
  ["audio", "audio/wav", "wav"],
  ["audio", "audio/flac", "flac"],
  ["pdf", "application/pdf", "pdf"],
  ["text", "text/plain; charset=utf-8", "txt md log csv json xml yml yaml toml ini conf srt html htm svg css js ts py rs c h cpp cs java go php rb sh sql"],
];

export function viewerOf(path: string) {
  const ending = path.slice(path.lastIndexOf(".") + 1).toLowerCase();
  return KINDS.find(([, , endings]) => path.includes(".") && endings.split(" ").includes(ending));
}

/** Puts the names, sizes and texts back that the server does not know. */
export function reveal<T extends Share>(share: T, info: Info, looks: boolean): T {
  let whole = 0;
  let received = 0;
  const files = share.files.flatMap((file) => {
    const real = info.files[Number(file.path) - 1];
    if (!real) return [];
    const some = file.received === undefined ? undefined : Math.min(real.size, Math.round((file.received / Math.max(1, file.size)) * real.size));
    whole += real.size;
    received += some ?? 0;
    return [{ ...file, n: Number(file.path), path: real.path, size: real.size, modified: real.modified, received: some, view: looks ? viewerOf(real.path)?.[0] : undefined }];
  });
  return { ...share, title: info.title, message: info.message, files, size: whole, ...(share.received !== undefined && { received }) };
}

/** `id`: for visitors the last part of the link, for the owner the ID */
export async function loadInfo(id: string, secret: string, headers?: HeadersInit): Promise<Info> {
  const sealed = headers
    ? ((await (await fetch(`/api/v1/shares/${id}/sealed`, { headers })).json()) as { sealed: string }).sealed
    : (await get<{ sealed: string }>(`/shares/${id}/sealed`)).sealed;
  return openInfo(secret, sealed);
}
