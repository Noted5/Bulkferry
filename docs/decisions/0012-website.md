# 0012: How the website is built

**Status:** accepted, built in M4

- **Two pages, not one.** Visitors of a link get `share.html`, everybody else `index.html`. So visitors do not load the settings, and their page stays below 200 KB of compressed JavaScript.
- **The website is part of the program.** `build.rs` puts the built files into it. Without them, the server still builds and says what is missing. Rust tests need no Node.
- **Parts are sent by a worker.** Hashing in the page itself would make it stutter. It uses `XMLHttpRequest`, because `fetch` does not say how much was sent. The size of a part follows the speed, so that one takes about 10 seconds.
- **"One zip" is only a mark on the link.** The server makes zips while they are downloaded, so nothing has to be packed in the browser.
- **To continue after a reload,** the browser keeps the ID and the token of the upload. It cannot keep the files, so people choose them again. Name, size and date have to fit.
- **The content policy stays strict.** Animations and dialogs add style elements of their own. Every page gets a random number for them (nonce). WebAssembly is allowed for the checksums.
- **The panel lies on a stack of sheets,** one for every file, up to three. This is the mark of Bulkferry. Pages change sideways, in the order of the dock, and the old one fades while the new one appears, as in the Windows app ([0010](0010-movement.md)).
- **No drop-down for the actions of a link.** A click opens a dialog, which becomes a sheet at the lower edge on phones.
- **All texts are in `web/packages/ui/src/lang/en.ts`.** Answers of the server carry a code, so they can be translated there too.

## Smooth corners

The owner asked for corners like on an iPhone. There, an edge begins to bend about 1.5 radii before the corner.

- CSS has `corner-shape` for this. `squircle` alone makes corners look smaller. A superellipse of 1.74 with a radius 1.528 times as large follows Apple's curve to about 0.2 pixels at 24 pixels. This was calculated from the known points of that curve.
- Buttons and fields are too low for the whole curve. As on the iPhone, they are smoothed less: 1.5 with a factor of 1.33.
- A step of the build ([`smooth-corners.ts`](../../web/packages/ui/smooth-corners.ts)) does this for every radius, also in the files of Arc, which stay unchanged. Circles and pills stay round.
- It works in Chrome and Edge from 139 and in Safari from 27.3. Firefox and older versions show the round corners of before. Clipping the elements into shape there would cut off their borders and shadows, so it was left out.

## Previews

- **The sender's browser makes the small pictures.** Programs that open pictures often have security holes, and this way the server never opens one. Uploads without a browser have no small pictures. Then the page shows pictures below 3 MB themselves.
- **Files come with a type from our own list,** never with one that the sender chose. Such a page may not load or run anything. HTML and SVG count as text.
- **A PDF is not in a sandbox,** because Chrome refuses to show it there. Its viewer is separate from the page, and the file comes as `application/pdf` only. On phones it opens in a tab of its own.
- The viewer and the charts are loaded with their first use.

## Arc UI

The files come unchanged from the free registry. The blue of the dark theme is a little darker than in Arc, because white text on it had less contrast than WCAG AA asks for. The drop area of Arc gets no files, because it builds a row for each of them, and 10,000 files took 12 seconds.
