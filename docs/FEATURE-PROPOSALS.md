# BulkShare: feature proposals

Tick what you want by changing `[ ]` to `[x]` (`[*]` works too). The build prompt only builds ticked features.

"Pick" marks the ones I would add first. Effort: S = small, M = medium, L = large.

Already in your brief, so not listed: passwords, expiry, zip, bulk sending, logs, live upload page with reminder, admin settings, drag and drop. Resumable uploads are in the build prompt too, because large files through Cloudflare need them.

## Best value

| Add | Feature | What it does for you | Seen in | Effort | Pick |
| --- | --- | --- | --- | --- | --- |
| [x] | F1. Request files (reverse share) | Send someone a link where *they* upload files *to you*. With limits for size, count and time | Erugo, Pingvin X, Palmr | M | Yes |
| [ ] | F2. Readable links | `/s/quiet-cloud-shrill-thunder` instead of random characters. Easy to say on a call | Erugo | S | Yes |
| [ ] | F3. Custom link names | `/s/wedding-photos` | Palmr | S | |
| [x] | F4. QR code | Show a code next to the link, scan it with a phone | Pingvin X, Palmr | S | Yes |
| [ ] | F5. Download limit | The link stops after a set number of downloads | Erugo, Pingvin X (visitor limit) | S | Yes |
| [x] | F6. Previews | See images, video, audio, PDF and text on the share page before downloading, with a gallery view | chibisafe, Pingvin X | M | Yes |
| [x] | F7. Edit a live share | Extend the time, add or replace files, copy the share, undo a deletion | Erugo | M | Yes |
| [x] | F8. Paste to upload | Ctrl+V a screenshot or files straight into the WebUI | Pingvin X, chibisafe | S | Yes |
| [x] | F9. Phone share menu | Install the website as an app, then share photos to it from the phone's own share menu (Android; iPhone does not support this for web apps) | Pingvin X | M | Yes |

## Knowing what happens

| Add | Feature | What it does for you | Seen in | Effort | Pick |
| --- | --- | --- | --- | --- | --- |
| [ ] | F10. Download alerts | The PC app tells you when someone downloads your link | Erugo, Pingvin X (both by email) | S | Yes |
| [x] | F11. Discord, ntfy, Gotify, Slack and webhooks | Send events to other services | Erugo | M | |
| [ ] | F12. Email | Send links to people by email, warn before a link expires | Erugo, Pingvin X | M | |
| [x] | F13. Statistics page | Storage, uploads and downloads over time, duplicates | chibisafe, Erugo | M | |

## Accounts and security

| Add | Feature | What it does for you | Seen in | Effort | Pick |
| --- | --- | --- | --- | --- | --- |
| [x] | F14. Several users with limits | Invite friends, give each a storage and size limit | Pingvin X, chibisafe | M | |
| [x] | F15. Passkeys and two-factor login | Safer admin login. Useful once the server is on the internet | Erugo, chibisafe | M | Yes |
| [x] | F16. Single sign-on (OIDC) | Log in with Pocket ID, Authentik, Google or Discord | Pingvin X, Palmr, Erugo | M | |
| [x] | F17. Virus scan | Check uploads with ClamAV. It needs far more memory than BulkShare itself, so keep it optional | Pingvin X | M | |
| [x] | F18. Moderation | Block IP addresses, quarantine a file, limit file types | chibisafe | M | |
| [x] | F19. Audit log | Records which admin changed what, separate from the normal log | chibisafe | S | |

## Server and tools

| Add | Feature | What it does for you | Seen in | Effort | Pick |
| --- | --- | --- | --- | --- | --- |
| [ ] | F20. S3 storage | Keep files on S3-compatible storage instead of the server disk | Pingvin X, Palmr | L | |
| [x] | F21. API keys and ShareX config | Upload screenshots from ShareX or your own scripts | chibisafe, Erugo (API keys) | S | |
| [x] | F22. Themes and background slideshow | Your own look for the share page, several rotating backgrounds | Erugo | S | |
| [x] | F23. Backup and restore | One-click copy of settings and database | Erugo | S | |
| [x] | F24. Legal pages | Imprint and privacy text, useful for a public server in the EU | Pingvin X | S | |
| [x] | F25. Shared rooms | A space where several people add and download files together | Erugo (liveshares) | L | |

## My own ideas for the PC app

None of the four projects has a PC app like this one, so these are not taken from them.

| Add | Feature | What it does for you | Effort | Pick |
| --- | --- | --- | --- | --- |
| [x] | F26. LocalSend compatibility | Send to and receive from phones that have the free LocalSend app. You get phone support on the local network without building phone apps | L | Yes |
| [x] | F27. Trusted devices | Accept automatically from your own PCs, still ask for everyone else | S | Yes |
| [x] | F28. Accept only some files | Untick files in an incoming offer | S | Yes |
| [x] | F29. Send text or clipboard | Send a link, a note or copied text to another PC | S | Yes |
| [x] | F30. Transfer history | What was sent and received, with "Send again" | S | |
| [x] | F31. Speed limit | Cap uploads so a call or game does not suffer | S | |
| [x] | F32. Send to several people at once | One offer, several receivers | M | |
| [ ] | F33. End-to-end encrypted links | The server cannot read the files. Makes F6 previews and zip downloads harder | L | |

---

## Round 2: new ideas

Added after your first choices. Nothing here is ticked yet.

### PC app

| Add | Feature | What it does for you | Effort | Pick |
| --- | --- | --- | --- | --- |
| [*] | F34. Browser guests nearby | Someone on your Wi-Fi without BulkShare scans a QR code and sends or gets files in their browser, straight from your PC. No server needed | M | Yes |
| [*] | F35. Send when it comes online | Your Mac is asleep? The files wait and go out when it appears | M | Yes |
| [*] | F36. Send copied files | Copy files, press a keyboard shortcut, and the BulkShare window opens with them | S | Yes |
| [ ] | F37. Favourites in the right-click menu | "BulkShare > My Mac" sends at once, without the window | S | |
| [*] | F38. Receiving rules | Files from your Mac go to one folder, images to another | S | |
| [*] | F39. Quiet mode | No windows or sounds during full-screen games, films and presentations. Offers wait in the tray | S | Yes |
| [ ] | F40. Screenshot to link | Shortcut, select an area, get a link or send it to a device | M | |
| [ ] | F41. Watched folder | Everything you drop into a folder is sent or uploaded automatically | M | |
| [*] | F42. Connection check | Shows the real speed to another PC and whether it uses cable or Wi-Fi. Useful when a transfer feels slow | S | Yes |
| [*] | F43. Wake my PC | Wakes your own sleeping PC before sending, if its network card supports it | S | |
| [*] | F44. Direct over the internet | PC to PC across the internet without storing the file on the server. Both must be online | L | |

### Links and share page

| Add | Feature | What it does for you | Effort | Pick |
| --- | --- | --- | --- | --- |
| [ ] | F45. Feedback on previews | Visitors place a comment on an image or PDF, or press "Approve". You see it in the WebUI | M | Yes |
| [*] | F46. Nice link cards | Links show a title and picture in Discord, Telegram and other chats. Can be hidden for private shares (chibisafe has this) | S | Yes |
| [ ] | F47. Opening time | The link shows a countdown and opens at the time you choose | S | |
| [*] | F48. File versions | Replace a file but keep the older versions for a while. Builds on F7 | M | |
| [*] | F49. More preview types | PSD, AI, HEIC and camera RAW previews. Builds on F6 | M | |
| [ ] | F50. Own look per share | A different title, message and background for one share. Builds on F22 | S | |

### Server

| Add | Feature | What it does for you | Effort | Pick |
| --- | --- | --- | --- | --- |
| [*] | F51. Server health alerts | A message when the disk is almost full, the DuckDNS update fails or the certificate is about to expire. Uses F11 | S | Yes |
| [*] | F52. Update notice | The WebUI shows when a new server version is out and what changed | S | Yes |
| [*] | F53. More languages | App and website in other languages (Erugo and Pingvin X have this) | S per language | |

## Wishes of the owner

Asked for directly, on 27 December 2026.

| Add | Feature |
| --- | --- |
| [*] | Messages to Telegram |
| [*] | Reset a lost password or passkey |
| [*] | Place of the page and the menu bar: left, middle, right |
| [*] | A note at the bottom of the website |
| [*] | Open received files, and see how far an upload is |
| [*] | App: a click on a link copies it, smooth corners |
| [*] | App folder and file folder chosen in the compose setup |

## My short answer

- **Look again at three from round 1:** F2 (readable links), F5 (download limit) and F10 (download alerts). All are small, and F10 is nearly free now that you ticked F11.
- **From round 2:** F34, F35, F36, F39, F45, F46 and F51.
- **Leave F44 for much later.** It is the hardest one here.
