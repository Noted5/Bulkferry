import { readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, type Page } from "@playwright/test";
import { pictureInside, type Read } from "../src/share/inside";
import { viewerOf } from "../src/share/kinds";
import { choose, file, linkOn, test } from "./server";

// Small files that are built like the real ones

const numbers = (size: 2 | 4, big: boolean, ...values: number[]) => {
  const out = Buffer.alloc(size * values.length);
  for (const [i, value] of values.entries()) {
    if (size === 2) out[big ? "writeUInt16BE" : "writeUInt16LE"](value, i * 2);
    else out[big ? "writeUInt32BE" : "writeUInt32LE"](value, i * 4);
  }
  return out;
};
/** One list of a TIFF file. Each entry is a tag and a number. */
const list = (big: boolean, next: number, ...tags: [number, number][]) =>
  Buffer.concat([numbers(2, big, tags.length), ...tags.flatMap(([tag, value]) => [numbers(2, big, tag, 4), numbers(4, big, 1, value)]), numbers(4, big, next)]);

/** What a sensor stores: looks like a JPEG, but no browser can show it. */
const SENSOR = Buffer.concat([Buffer.from("ffd8ffc3000e0e1000200003", "hex"), Buffer.alloc(3_000_000, 1)]);

/** The sensor data comes first in the lists, the picture hangs below, and the camera was held upright. */
function canon(jpeg: Buffer) {
  const [first, second, data] = [8, 100, 200];
  const lists = Buffer.alloc(data - first);
  list(false, second, [0x111, data + jpeg.length], [0x117, SENSOR.length], [0x112, 6]).copy(lists);
  list(false, 0, [0x201, data], [0x202, jpeg.length]).copy(lists, second - first);
  return Buffer.concat([Buffer.from("II*\0"), numbers(4, false, first), lists, jpeg, SENSOR]);
}
const fuji = (jpeg: Buffer) => Buffer.concat([Buffer.from("FUJIFILMCCD-RAW ".padEnd(84, "0")), numbers(4, true, 100, jpeg.length), Buffer.alloc(8), jpeg, SENSOR]);
/** The place of the picture stands only in notes that nobody else understands. */
const olympus = (jpeg: Buffer) => Buffer.concat([Buffer.from("IIRO"), numbers(4, false, 8), list(false, 0, [0x112, 1]), Buffer.alloc(5000), jpeg, SENSOR]);
const box = (kind: string, ...inside: Buffer[]) => Buffer.concat([numbers(4, true, 8 + inside.reduce((sum, one) => sum + one.length, 0)), Buffer.from(kind), ...inside]);
function canonFilm(jpeg: Buffer) {
  const turned = Buffer.concat([Buffer.from("MM\0*"), numbers(4, true, 8), numbers(2, true, 1, 0x112, 3), numbers(4, true, 1), numbers(2, true, 8, 0), numbers(4, true, 0)]);
  return Buffer.concat([
    box("ftyp", Buffer.from("crx isom")),
    box("moov", box("uuid", Buffer.alloc(16, 5), box("CMT1", turned))),
    box("uuid", Buffer.alloc(24, 6), box("PRVW", Buffer.alloc(6), numbers(2, true, 1, 1700, 1100, 1), numbers(4, true, jpeg.length), jpeg)),
    box("mdat", SENSOR),
  ]);
}

/** Left half red, right half blue, packed or not. `merged`: whether the finished picture is in it. */
function photoshop(packed: boolean, merged = true, [width, height] = [200, 100]) {
  const half = width / 2;
  const note = Buffer.concat([Buffer.from("8BIM"), numbers(2, true, 1057, 0), numbers(4, true, 5), numbers(4, true, 1), Buffer.from([merged ? 1 : 0, 0])]);
  const row = (left: number, right: number) => (packed ? Buffer.from([257 - half, left, 257 - half, right]) : Buffer.concat([Buffer.alloc(half, left), Buffer.alloc(half, right)]));
  const rows = [row(200, 10), row(20, 20), row(10, 200)].flatMap((one) => Array<Buffer>(height).fill(one));
  return Buffer.concat([
    Buffer.from("8BPS\0\x01\0\0\0\0\0\0"), numbers(2, true, 3), numbers(4, true, height, width), numbers(2, true, 8, 3), numbers(4, true, 0),
    numbers(4, true, note.length), note, numbers(4, true, 0), numbers(2, true, packed ? 1 : 0),
    ...(packed ? [numbers(2, true, ...rows.map((one) => one.length))] : []), ...rows,
  ]);
}
const PAPER = `%PDF-1.4
1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj
2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj
3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 200]>>endobj
trailer<</Root 1 0 R>>`;

/** As a camera makes it: left half red, right half blue */
const photo = async (page: Page) =>
  Buffer.from(
    await page.evaluate(async () => {
      const canvas = Object.assign(document.createElement("canvas"), { width: 1700, height: 1100 });
      const context = canvas.getContext("2d")!;
      for (const [i, colour] of ["rgb(200 20 10)", "rgb(10 20 200)"].entries()) {
        context.fillStyle = colour;
        context.fillRect(i * 850, 0, 850, 1100);
      }
      const blob = await new Promise<Blob>((resolve) => canvas.toBlob((one) => resolve(one!), "image/jpeg", 0.9));
      return [...new Uint8Array(await blob.arrayBuffer())];
    }),
  );

const named = (name: string, buffer: Buffer<ArrayBuffer>) => ({ ...file(name, 0), buffer });
const RED = [200, 20, 10];
const BLUE = [10, 20, 200];

for (const secret of [false, true]) {
  test(`pictures inside camera, Photoshop and Illustrator files${secret ? ", encrypted" : ""}`, async ({ page, ready }) => {
    const jpeg = await photo(page);
    // What is shown, and the colours in the middle of the upper, right, lower and left edge
    const upright: [string, number[][]] = ["1700x1100", [[], BLUE, [], RED]];
    const shows: [string, Buffer<ArrayBuffer>, string, number[][]?][] = [
      ["a turned.cr2", canon(jpeg), "1100x1700", [RED, [], BLUE, []]],
      ["b.raf", fuji(jpeg), ...upright],
      ["c.orf", olympus(jpeg), ...upright],
      ["d turned.cr3", canonFilm(jpeg), "1100x1700", [BLUE, [], RED, []]],
      ["e.dng", Buffer.concat([Buffer.from("II*\0"), numbers(4, false, 8), list(false, 0, [0x112, 1]), Buffer.alloc(900)]), "There is no finished picture inside this file."],
      ["f drawing.ai", Buffer.from(PAPER), "paper"],
      ["g packed.psd", photoshop(true), "200x100", [[], BLUE, [], RED]],
      ["h large.psd", photoshop(false, true, [5000, 60]), "1667x20", [[], BLUE, [], RED]],
      ["i.psd", photoshop(true, false), "There is no finished picture inside this file."],
      ["j old.ai", Buffer.from("%!PS-Adobe-3.0"), "There is no finished picture inside this file."],
      ["k.heic", Buffer.from("not for Chrome"), "Only Safari can show HEIC pictures."],
    ];
    await choose(page, ...shows.map(([name, data]) => named(name, data)));
    if (secret) await page.getByRole("switch", { name: "End-to-end encryption" }).click();
    await page.getByRole("button", { name: "Create link" }).click();
    await expect(page.getByRole("heading", { name: "Your link is ready" })).toBeVisible();
    const link = await linkOn(page);
    const loaded = new Map<string, number>();
    page.on("response", (answer) => {
      const id = new URL(answer.url()).pathname;
      if (/\/(view|file)\//.test(id)) loaded.set(id, (loaded.get(id) ?? 0) + Number(answer.headers()["content-length"]));
    });
    await page.goto(link);
    const viewer = page.getByRole("dialog");
    for (const [i, [name, , what, colours]] of shows.entries()) {
      const start = Date.now();
      if (i) await page.keyboard.press("ArrowRight");
      else await page.getByRole("button", { name: `Look at ${name}` }).click();
      await expect(viewer.getByRole("heading", { name })).toBeVisible();
      if (what === "paper") {
        await expect(viewer.locator("iframe")).toBeVisible();
        continue;
      }
      if (!colours) {
        // The one before can have said the same.
        await expect(viewer.getByText(what)).toHaveCount(1);
        continue;
      }
      const picture = viewer.getByRole("img", { name });
      await expect(picture).toBeVisible();
      // The one after a PDF did not wait for the window of the PDF.
      expect(Date.now() - start, name).toBeLessThan(4000);
      const seen = await picture.evaluate((img: HTMLImageElement) => {
        const [width, height] = [img.naturalWidth, img.naturalHeight];
        const context = Object.assign(document.createElement("canvas"), { width, height }).getContext("2d")!;
        context.drawImage(img, 0, 0);
        const at = (x: number, y: number) => [...context.getImageData(Math.floor(x * (width - 1)), Math.floor(y * (height - 1)), 1, 1).data.slice(0, 3)];
        return { size: `${width}x${height}`, colours: [at(0.3, 0.03), at(0.97, 0.5), at(0.3, 0.97), at(0.03, 0.5)] };
      });
      expect(seen.size, name).toBe(what);
      for (const [k, colour] of colours.entries()) for (const [c, value] of colour.entries()) expect(Math.abs(seen.colours[k][c] - value), `${name} ${k}`).toBeLessThan(12);
    }
    if (secret) return;
    // Nobody loads the 3 MB of the sensor to see the picture.
    expect(Math.max(...[...loaded.values()].slice(0, 2))).toBeLessThan(500_000);

    // The browser of the sender has made small ones, also for the card of the link.
    await page.keyboard.press("Escape");
    await page.getByRole("radio", { name: "Pictures" }).or(page.getByRole("button", { name: "Pictures" })).first().click();
    const small = page.getByRole("list", { name: "Pictures" }).locator("img");
    await expect(small).toHaveCount(6);
    await expect.poll(() => small.first().evaluate((img: HTMLImageElement) => `${img.naturalWidth}x${img.naturalHeight}`)).toBe("414x640");
    expect(await (await page.request.get(link)).text()).toMatch(/property="og:image" content="http[^"]+\/thumb\/\w+"/);
    void ready;
  });
}

test("files that lie about themselves are refused at once", async () => {
  const look = async (view: string, data: Buffer<ArrayBuffer>) => {
    let asked = 0;
    const read: Read = async (from, to) => {
      asked++;
      return new Uint8Array(data.subarray(from, Math.max(from, to)));
    };
    const why = await pictureInside(view, read, data.length).then(
      () => "shown",
      (error) => error.why ?? String(error),
    );
    expect(asked).toBeLessThan(40);
    return why;
  };
  const huge = photoshop(true);
  huge.writeUInt32BE(0xffffffff, 14);
  huge.writeUInt32BE(0xffffffff, 18);
  expect(await look("psd", huge)).toBe("large");
  expect(await look("psd", photoshop(false).subarray(0, 5000))).toBe("none");
  // Lists that point at themselves, at each other, or out of the file
  for (const next of [8, 26, 0xfffffff0]) {
    const loop = Buffer.concat([Buffer.from("II*\0"), numbers(4, false, 8), list(false, next, [0x14a, 26]), list(false, 8, [0x14a, 8]), Buffer.alloc(200_000, 0xff)]);
    expect(await look("raw", loop)).toBe("none");
  }
  for (const data of ["", "II", "FUJIFILM", "II*\0", "\0\0\0\x08ftypcrx "]) expect(await look("raw", Buffer.from(data.padEnd(data ? 120 : 0, "\xff"), "latin1")), data).toBe("none");
  // Nothing but beginnings of pictures
  expect(await look("raw", Buffer.concat([Buffer.from("II*\0"), Buffer.alloc(3_000_000, Buffer.from("ffd8ffe0", "hex"))]))).toBe("none");
});

test("the server and the page know the same types", () => {
  const rust = readFileSync(join(import.meta.dirname, "../../../../crates/bf-server/src/downloads.rs"), "utf8");
  const lines = [...rust.slice(rust.indexOf("pub fn viewer"), rust.indexOf("_ => return None")).matchAll(/((?:"\w+"[\s|]*)+)=> \{?\s*\("(\w+)", "([^"]+)"\)/g)];
  expect(lines.length).toBeGreaterThan(15);
  for (const [, endings, view, type] of lines) for (const [, ending] of endings.matchAll(/"(\w+)"/g)) expect(viewerOf(`a.${ending}`)?.slice(0, 2), ending).toEqual([view, type]);
});
