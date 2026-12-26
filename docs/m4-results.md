# Results of M4: the website

**The core is finished.** Its extra features (F1, F4, F6, F7, F8, F13, F22, F24, F46, F48) come next. Tested on 26 December 2026 with Chrome on a Windows PC, on desktop and phone sizes.

![Four pages: choose files, uploading, what visitors see meanwhile, and ready](images/website.png)

## The goal

Milestone 4 asks for the way from choosing files to downloading them, on desktop and phone, with the live page and the reminder in between.

| Test | Result |
| --- | --- |
| The whole way, in a desktop window and as a phone | Works. The visitor's page changes from "still uploading" to the downloads by itself |
| Reminder | The title changes and the sound is started. Whether it can be heard, and the notification, need a person |
| 3 GB in Chrome, and the container killed at 1.3 GB | Finished by itself in 31 seconds, with 119 MB per second before the break. The downloaded file is the same |
| Connection cut for a while | "No connection. It goes on by itself", and it did |
| Page reloaded in the middle | The same files continue the upload. Others are refused |
| 10,000 files chosen at once | Shown in less than 2 seconds |

## Checked by 12 browser tests

- Setup, also with a wrong code and an address without `https://`.
- Folders, one zip, a password, withdrawing a link, unknown and withdrawn links.
- An invitation, limits for a person, the password again before sensitive changes, uploads without an account.
- A passkey over HTTPS, with the virtual security key of Chrome.
- **Accessibility:** 17 pages in the light and the dark theme against the automatic rules for WCAG 2.2 AA, and all 8 accent colours for contrast. No violation is left. These rules find only a part of all problems.
- **Sizes:** no page is too wide at 360, 390, 768, 1024 and 1440 pixels.

| Measured | Result | Target |
| --- | --- | --- |
| JavaScript for visitors, compressed | About 135 KB | 200 KB |
| Image with the website, compressed | 5.0 MB | 40 MB |

## Found and fixed on the way

- On phones, the button of a sheet was below the edge of the screen, and the dock covered "Create link".
- Choosing 10,000 files took 12 seconds.
- Animations were blocked by our own content policy.
- White text on the blue of the dark theme was too faint.
- The highlight in the dock slid over the names of the pages.

Chrome has a fault of its own: if its developer tools slow down the network, requests from background workers fail. The tests use a really slow connection instead.

## Not part of the core

- Pages for connected PCs, and sending from the website to a PC (M5).
- The guided choice between the ways online, with a test from a phone (M5). The setup asks for a public address already.

## Not tested

- **Real phones.** Above all Safari on an iPhone: downloads, uploads from the camera roll, and the reminder.
- Firefox and Safari.
- Screen readers and use by keyboard alone, by a person.
- A real authenticator app and a real passkey.
- The website through the relay.
