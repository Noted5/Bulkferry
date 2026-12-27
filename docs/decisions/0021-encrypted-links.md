# 0021: End-to-end encrypted links

**Status:** decided with the third round of ideas (F33). The format is described in [Encrypted links](../encrypted-links.md).

## What it protects

| Who | Can read the files |
| --- | --- |
| Somebody with the whole link | Yes |
| Somebody who gets the disk, a copy of it, or the S3 storage | No |
| An admin who looks into the files or the database | No |
| Somebody who changes files on the disk | No, and it is noticed |
| **An admin who changes the program of the server** | **Yes, if somebody opens the link after that** |

The last line is true for every website that encrypts in the browser: the page comes from the same server. The guide says so. Making a link in the app is safer than on the website, but whoever opens it still uses the page.

**The server still knows** who made the link and when, how many files there are, how large they are, and who downloads them when.

## How

- **The key stands behind the `#` of the link.** Nobody has to remember or exchange anything else. A password and an end date work as with every link and are checked by the server.
- **Only what browsers and the app have already:** AES-256-GCM and HKDF. No library for encryption.
- **Names, title and message are encrypted too.** A name often says as much as the file. The server refuses anything readable, so a mistake in a program cannot give names away.
- **Random numbers for every piece, and a key for every file.** So sending a part twice is never dangerous, and the server cannot pass off one file as another.
- Pieces of 1 MiB fit to the parts of an upload. So encrypted uploads go on after a break like all others, and a film can be played from the middle.

## Downloads

- A small helper (a service worker) stands between the page and the browser. The browser thinks that it loads a normal file, and saves it straight to the disk. So a file can be larger than the memory.
- The helper keeps no key. It asks the open page for every file. So the page has to stay open, and it says so.
- The page wakes the helper every ten seconds. Browsers end it otherwise.
- "Download all" makes the zip in the browser, because the server cannot. It is not compressed, like the one of the server.
- Without a helper, for example in some private windows, files up to 1 GB are put together in the memory.

## What does not work, and why

| | Reason |
| --- | --- |
| Adding files, changing the title | The list of names would have to be made anew |
| Sending the link by email, collections | The server does not know the whole link |
| Small preview pictures | They would show the server what is in the picture. Pictures up to 3 MB are loaded whole |
| The same file only once (F61) | The same file looks different every time |
| On a page without `https://` | Browsers offer no encryption there |
| Together with a rule for types of files | Nobody could check it, so such servers do not offer it |

An admin can switch encrypted links off, for example on a server for strangers, because nobody can look into them.

## Where the key is kept

- In the browser that made the link, until somebody signs out. The list of links shows names only there.
- In the history of the app, on that computer only.
- If all copies of the link are lost, the files are lost.

## QR codes

The server drew them until now. That would have sent it the key, so the page draws them itself with the small library `uqr`.
