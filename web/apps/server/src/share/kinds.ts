import type { SharedFile } from "@/api";

/** The same list as `viewer` in `downloads.rs`. The server cannot see the names. */
const KINDS: [SharedFile["view"], string, string][] = [
  ["image", "image/jpeg", "jpg jpeg"],
  ["image", "image/png", "png"],
  ["image", "image/gif", "gif"],
  ["image", "image/webp", "webp"],
  ["image", "image/avif", "avif"],
  ["image", "image/bmp", "bmp"],
  ["heic", "image/heic", "heic heif"],
  ["raw", "application/octet-stream", "cr2 cr3 nef arw raf orf rw2 rwl pef srw dng"],
  ["psd", "application/octet-stream", "psd psb"],
  ["ai", "application/pdf", "ai"],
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
