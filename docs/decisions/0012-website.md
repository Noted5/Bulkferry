# 0012: How the website is built

**Status:** accepted, built in M4

- **Two pages, not one.** Visitors of a link get `share.html`, everybody else `index.html`. So visitors do not load the settings, and their page stays below 200 KB of compressed JavaScript.
- **The website is part of the program.** `build.rs` puts the built files into it. Without them, the server still builds and says what is missing. Rust tests need no Node.
- **Parts are sent by a worker.** Hashing in the page itself would make it stutter. It uses `XMLHttpRequest`, because `fetch` does not say how much was sent. The size of a part follows the speed, so that one takes about 10 seconds.
- **"One zip" is only a mark on the link.** The server makes zips while they are downloaded, so nothing has to be packed in the browser.
- **To continue after a reload,** the browser keeps the ID and the token of the upload. It cannot keep the files, so people choose them again. Name, size and date have to fit.
- **The content policy stays strict.** Animations and dialogs add style elements of their own. Every page gets a random number for them (nonce). WebAssembly is allowed for the checksums.
- **The panel lies on a stack of sheets,** one for every file, up to three. This is the mark of BulkShare. Pages change sideways, in the order of the dock, and the old one fades while the new one appears, as in the Windows app ([0010](0010-movement.md)).
- **No drop-down for the actions of a link.** A click opens a dialog, which becomes a sheet at the lower edge on phones.
- **All texts are in `web/packages/ui/src/lang/en.ts`.** Answers of the server carry a code, so they can be translated there too.

## Arc UI

The files come unchanged from the free registry. The blue of the dark theme is a little darker than in Arc, because white text on it had less contrast than WCAG AA asks for. The drop area of Arc gets no files, because it builds a row for each of them, and 10,000 files took 12 seconds.
