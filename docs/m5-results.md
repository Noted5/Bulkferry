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

## Not there yet

- Tailscale Funnel, Cloudflare Tunnel and the direct way with a real public address.
- The setup of the website does not explain the ways to the internet one by one. The guide does.
- The app on Linux and macOS cannot store the key yet. That comes with M6 and M7.
