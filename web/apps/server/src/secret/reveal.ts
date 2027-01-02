import { get, type Share } from "@/api";
import { viewerOf } from "~/share/kinds";
import { type Info, openInfo } from "./format";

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
