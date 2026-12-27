# Results of M5: the app and the server together

**The core works: links from the app, home address first, and files from the website to a computer.** Tested on 26 December 2026 on one Windows PC, with the server in Docker on the same PC.

![Four windows: choosing, options of a link, uploading, and an offer from the website](images/app-and-server.png)

## The goal

| The milestone asks for | Result |
| --- | --- |
| A 5 GB link over the local network | Works. 5 GB in 26.5 seconds, 189 MB per second. The link carries the public address, although the upload went through the home address |
| A 5 GB link through the relay | Works through the whole chain of relay, tunnel, Caddy and server, **rebuilt on this PC**. 94 MB per second with the break below. The downloaded file is identical |
| Restarting the relay only pauses it | Yes. It paused at 41 % and went on by itself about 9 seconds later |
| Files from the website to a computer | Works with Chrome and the real app: asked first, two of three files accepted, and nothing stayed on the server |
| Direct way | The compose file starts, with HTTPS and the redirect. Not tested with a real public address |
| Tailscale Funnel, Cloudflare Tunnel | **Untested.** The compose files are only checked for mistakes. They need accounts |

The speeds above show what the programs can do, not what an internet line allows.

## With the real relay

On 27 December 2026, with the server on a real Unraid machine at home and the relay on a free Oracle server, whose internet speed is limited to 50 Mbit per second.

| | Result |
| --- | --- |
| 5 GB from the app to the server | 57 seconds, 88 MB per second. The app used the address at home and skipped the relay |
| 5 GB back through the relay, on a PC | The downloaded file is identical |
| Relay program restarted in the middle | The download paused for about 3 seconds and went on at the same place |
| Speed of one download alone | 6.0 MB per second, which is the limit of that Oracle server. Two downloads share it fairly, with 3 each |
| Phone in the mobile network | Download works. Its real address arrives at the server |
| Health page | The way from the internet is recognized as working |
| Memory at home | 3 MB for the server while idle, 22 MB together with the proxy and the tunnel |

**Found there and fixed:** the measured speed was far too high when several downloads started together.

## Checked by tests

- **Connecting:** a code works once, only the newest one counts, and guessing becomes slow. A removed computer hears about it at once.
- **The right server:** the key goes nowhere before the server has proven itself. Another server at the same address is passed over. A question that came through a proxy gets no answer.
- **Certificates:** one that Windows does not trust is refused, with a clear message.
- **Uploads:** a broken way, a restart of the app in the middle, a cancelled upload, and a file that changes meanwhile.
- **Offers:** nothing can be uploaded before "yes". Another computer cannot see or answer them. They survive a restart of the app.
- 156 Rust tests and 19 browser tests pass on Windows. The parts without a window also pass on Linux.

| The app while idle, connected to a server | Result | Target |
| --- | --- | --- |
| Memory | 5.3 MB | 15 MB |
| Processor over 10 minutes | 0.03 % of one core | 0.1 % |

## Found and fixed on the way

- Offers that the sender took back still counted as waiting.
- In a foreign network, another BulkShare Server at the home address looked as if the computer had been removed.
- Docker gave the fixed address of the proxy to another container, so the server did not start.
- Closing the app could throw away files that were accepted but not here yet. After the first fix it still happened in 3 of 30 runs under load, after the second in none of 60.
- Whoever sends from the website could have claimed another name.
- Outside of Windows, a second start took over from the running app instead of noticing it.

## Extra features

Built on 27 December 2026: messages to other services (F11), uploads from ShareX (F21), warnings about the server (F51) and the notice about new versions (F52). The reasons behind them are in [decision 0014](decisions/0014-messages-and-health.md).

![Health with a warning, the list of services, and adding one](images/messages-and-health.png)

| Checked in Docker | Result |
| --- | --- |
| Relay switched off | Warning on the website and to a webhook 5 to 6 minutes later, with the likely reasons. After switching it on, "can be reached again" within a minute |
| Relay on for the first time | "Works" about half a minute after the start, with the end date of the certificate |
| DuckDNS container | Writes down each success where the server can read it. A small replacement took the place of DuckDNS |
| Question to GitHub from the empty image | Works, so the certificates in the image are fine. There is no release yet, so the notice itself was tested with a replacement for GitHub |
| Measured speed | 8.4 MB per second for two visitors with 4.2 each, while a third one at home downloaded faster and did not count |

By tests: messages without secrets, private addresses refused without the extra yes, waiting while a service or the internet is down, an old certificate, a full disk, one message per problem and per version, and an upload in one request that breaks off.

After the extra features, 169 Rust tests and 22 browser tests pass on Windows. The tests of the server and of the way to it also pass on Linux.

**Not tested:** the real Discord, Slack, ntfy and Gotify, and the ShareX program. The messages follow the documentation of the services. The file for ShareX follows its documentation and source code, and a test sends exactly the request that it describes.

## After the first days with a real server

The owner used the server and asked for changes. Built on 27 December 2026, the reasons are in [decision 0015](decisions/0015-signing-in-and-look.md).

- **Fixed:** passkeys needed the exact name, and one that never worked could lock its owner out. Changing the tab made the panel jump by 300 pixels in one picture. Now the largest step is 24.
- **New:** a way back in for admins and members, signing in with Google, Discord and other services (F16, planned for 1.1), Telegram, the place of the page and the menu bar, a note at the bottom, and received files that can be opened, also while they arrive.
- **In the app:** a click on a link copies it, and panels and buttons have smooth corners.

174 Rust tests and 28 browser tests pass on Windows, and the tests of the server also on Linux.

**Not tested:** signing in with a real Google or Discord account and a real Telegram bot, because that needs accounts. The server reads the public descriptions of Google, Discord and Microsoft and sends people to the right page. The way back was tested with a small service of our own.

## Several disks, users, and a review

Built on 27 December 2026, the reasons are in [decision 0016](decisions/0016-disks-users-and-review.md).

- **New:** an accent colour of your own, rules for the background, up to four disks with folders for types of files, a page for every user, and a logo that stays in place.
- **Review:** 5 weak spots in security and 6 other mistakes fixed. The list is in the [changelog](../CHANGELOG.md).

| Checked | Result |
| --- | --- |
| Update from the version before, in Docker | Accounts, links, files and settings are kept |
| Fresh start, in Docker | Works with one disk and with two. A video went to the second disk, a text to the first |
| Disk taken away | Its files say so, the others can still be downloaded, and new videos go to the first disk |
| Accent colour | White, black, yellow, grey and blue can be read in both themes |
| The app | A separate copy started, connected to a server and opened its window with the new check of the account |

181 Rust tests and 33 browser tests pass on Windows, and 106 tests of the server and its parts on Linux.

**Not tested:** two real disks (the tests used two folders and two Docker volumes), a second Windows account that tries to take the place of the app (tested with a pipe that belongs to Windows itself), and Safari and Firefox.

## Third round of ideas, part 1: links and accounts

Built on 27 December 2026, the reasons are in [decision 0017](decisions/0017-links-collections-backup.md): opening time (F47), own look for a link (F50), clean-up (F54), own sign-ins (F55), backup every night (F56), links for accounts (F59) and collections (F63).

| Checked | Result |
| --- | --- |
| A link that opens later | Page, files, zip, preview, small pictures and live events stay closed until then. The page of a visitor opened by itself |
| Links for accounts, or for some of them | The same doors. After signing in, visitors come back to the link. Others learn neither title nor names |
| Look of one link | Colour and picture only there. The picture goes with the link |
| Collection | A protected link shows its title only. A withdrawn one disappears |
| Clean-up | The right order, and nobody can withdraw the links of others |
| Backup every night | One each night, old ones go, foreign files stay, a missing disk is reported, and the backup opens again |
| Update from the version before, in Docker | Account, link, file and settings are kept |

189 Rust tests and 40 browser tests pass on Windows, and 114 tests of the server and its parts on Linux. An automatic check of contrast and names for screen readers found nothing on the new pages.

**Not tested:** a night in real time (the tests choose the hour), a real second disk, Safari and Firefox, where the field for date and time looks different.

## Third round of ideas, part 2: storage

Built on 27 December 2026, the reasons are in [decision 0018](decisions/0018-storage.md): the same file only once (F61), moving files (F60) and S3 (F20).

| Checked | Result |
| --- | --- |
| The same file again | Website and app send nothing of a 20 MB and a 30 MB file. One with the same size but other content is sent |
| What others learn | Nothing, neither with an account nor through a link for receiving. Their files still share the room |
| Moving while somebody downloads a zip | The download gets every byte. Copies share their room at the new place too |
| Crash in the middle of a move | It goes on after the start, and no half file is left |
| A file that has changed on the disk | Stays where it is, the others move, and the server says so |
| S3 with Versity S3 Gateway 1.12, a server by somebody else | Large files in parts, ranges, zip, copies, wrong key, wrong bucket, and back to a disk |
| S3 does not answer | Uploads go on, downloads from there break off instead of pretending to be complete, and everything goes on by itself |
| Update from the version before, in Docker | Everything kept. Then all files went to the second disk, to S3 and back to the first disk, unchanged |
| Speed with 20,000 files | As before: an upload needs 45 % of one core, 5 people watching it 55 % |

197 Rust tests and 43 browser tests pass on Windows, and 122 tests of the server and its parts on Linux.

**Not tested:** Amazon, Backblaze, Cloudflare and Garage themselves, a disk that knows no second names for a file, and the disks of Unraid.

## Third round of ideas, part 3: app

Built on 27 December 2026, the reasons are in [decision 0019](decisions/0019-app-and-servers.md): my links (F64), download alerts (F10), files from phones (F65), pause and order (F66) and several servers (F70).

| Checked | Result |
| --- | --- |
| Two servers in the real window | Connected one after the other, chosen for each link, and both in one list of links |
| The connection of the version before | Taken over at the first start |
| Change, withdraw and bring back a link in the app | Works, and visitors see it at once |
| Two files from a browser in the size of a phone | On the computer by themselves, in a folder with the name of the link, byte for byte the same |
| Files sent while the computer is off | Arrive after the start, and nothing arrives twice |
| Alerts | One for a visitor who loads two files. None for the owner, and none again after a restart |
| Pause an upload and a transfer to another computer for 75 seconds | Both go on where they were. The other computer keeps the connection |
| "Send this one first" | The others wait and go on by themselves |
| The app with a server of the version before | Links work. "Receive files" says that the server has to be updated first, and works right after the update |
| Update of the server from the version before, in Docker | Account, links, files and settings kept. 7.5 MB of memory |

204 Rust tests and 44 browser tests pass on Windows, and 124 tests of the server and its parts on Linux. With two servers, the idle app needs 9 MB of memory and less than 0.1 % of one core.

**Not tested:** a real phone, two servers in two different houses, a pause of many hours, and a click on a real notification.

## Third round of ideas, part 4: email

Built on 27 December 2026, the reasons are in [decision 0020](decisions/0020-email.md): email (F12).

| Checked | Result |
| --- | --- |
| A mail server by somebody else (Mailpit 1.35.1), ports 465 and 587, with sign-in | Emails arrive. Encryption is used on both |
| Wrong password, wrong certificate, wrong port, address that is not allowed | Each one is explained in words, and nothing is saved |
| A mail server that hides its encryption | Gets no password |
| A title with umlauts and HTML, a message with an emoji and a line with only a dot | Arrive as written, and nothing of it becomes part of the page or the head of the email |
| A link for three people, of whom one does not exist | Two emails, and the owner sees which address failed |
| The mail server is busy, and the server restarts | The emails wait and go out later. A link that was withdrawn meanwhile is not sent |
| Warning before the end | One email for two links, once, and none after somebody has shortened a link |
| The own address | Counts only with the code that was sent there |
| Time zone in Docker | Emails and the nightly backup used UTC, because the image has no time zones. Now the server brings its own list, and `TZ` in `.env` chooses |
| Update of the server from the version before, in Docker | Account, link, file and settings kept |

211 Rust tests and 45 browser tests pass on Windows, and 131 tests of the server and its parts on Linux.

**Not tested:** real providers such as Gmail, GMX or Outlook, whether emails land in the spam folder, how they look in real mail programs, and a warning after real days of waiting.

## Third round of ideas, part 5: end-to-end encrypted links

Built on 27 December 2026, the reasons are in [decision 0021](decisions/0021-encrypted-links.md) and the format in [Encrypted links](encrypted-links.md): F33.

| Checked | Result |
| --- | --- |
| Files, names, title, message and key on the server | Not found in the stored files, in the database or in any request of the browser |
| Single files, zip, pictures, text and a film in the browser | Decrypted and unchanged. The film also from the middle |
| Chrome, Firefox 162 and WebKit 27.2, the engine of Safari | All tests of encrypted links pass in each of them |
| A zip of 4.6 GB with a file above 4 GB | Saved in 17 seconds on one PC, with 306 MB of memory for the browser. Python, 7-Zip and the tar of Windows unpack it, and the content is the same |
| A slow download of 7 minutes | Complete. Browsers like to stop such helpers after 5 minutes |
| A changed byte on the disk of the server | The browser notices it, saves nothing and says so |
| A link without its key, or with a wrong one | The page explains what is missing |
| A browser without a service worker | Files are put together in the memory, without previews |
| Going on after a reload and after a restart of the app | Same link, same content |
| The app makes a link, a browser opens it over https | All ten files are the same |
| Speed of the app | About 800 MB per second, encrypted, on one PC |
| Update of the server from the version before, in Docker | Everything kept |

While testing, two older mistakes came up. After "Quit", an upload could still run for a moment and withdraw a link that the restarted app had just finished. And the server got every link to draw its QR code, which now happens in the browser.

216 Rust tests and 48 browser tests pass on Windows, and 135 tests of the server and its parts on Linux.

**Not tested:** Safari itself and an iPhone, an encrypted link with thousands of files, and somebody from outside who checks the encryption.

## Second review

On 27 December 2026, the server, the transfers, the background program, the encryption of the website, the Docker files and the scripts were read again. The user interface was only searched for risky spots. 9 mistakes and 9 weak spots were fixed, the list is in the [changelog](../CHANGELOG.md).

- 11 new tests and 5 longer ones look at them. 13 of these were also run against the old code, and 12 failed there. The other one was for a suspicion that was wrong: a part of an upload that is longer than announced was always refused before anything is written.
- All 472 packages of the programs and 133 of the fuzz tests were compared with the public list of known holes (OSV). There is one entry: `chrono` has no maintainer any more. It is only in the list of versions and in none of the programs. `npm audit` finds nothing.

226 Rust tests and 49 browser tests pass on Windows, and 189 tests of the server, the transfers and their parts on Linux.

**Not tested:** what the limit for long lists changes under a real attack, and the fuzz tests, which run on GitHub.

## Not there yet

- Tailscale Funnel, Cloudflare Tunnel and the direct way with a real public address.
- The setup of the website does not explain the ways to the internet one by one. The guide does.
- The app on Linux and macOS cannot store the key yet. That comes with M6 and M7.
