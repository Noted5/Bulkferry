# Results of M4: the website

**The website and its ten extra features are finished.** Tested on 26 December 2026 with Chrome on a Windows PC, on desktop and phone sizes.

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

## The extra features

| | What it does | Checked in Chrome |
| --- | --- | --- |
| F1 | A link where others send files to you | A stranger sends a picture without an account. No link and no other file is visible to them. A limit of one upload holds |
| F4 | QR code for every link | It appears. Nobody has scanned it with a phone yet |
| F6 | Previews and a gallery | Pictures, a film, a sound, a PDF and text open. HTML with a script stays text. A broken picture says so |
| F7 | Edit, copy and undo | Files added, replaced and removed, a copy made, a withdrawn link brought back |
| F8 | Ctrl+V | A pasted picture gets a name with date and time |
| F13 | Statistics | Numbers, charts, and files that are there twice |
| F22 | Theme, several backgrounds, slideshow | A visitor with a light system sees the dark theme of the admin, and can stop the slideshow |
| F24 | Imprint and privacy | Plain text of the admin. Empty texts have no page |
| F46 | Cards in chats | The data for title and picture are in the page. With a password, or if switched off, they say nothing about the content |
| F48 | Old versions | They come back, count toward the storage, and go by themselves after 7 days |

A database from before these features was upgraded with the real images. Its link, its account and its background picture were all still there.

## Checked by 18 browser tests

- Setup, also with a wrong code and an address without `https://`.
- Folders, one zip, a password, withdrawing a link, unknown and withdrawn links.
- An invitation, limits for a person, the password again before sensitive changes, uploads without an account.
- A passkey over HTTPS, with the virtual security key of Chrome.
- **Accessibility:** 23 pages in the light and the dark theme, and the preview, against the automatic rules for WCAG 2.2 AA, and all 8 accent colours for contrast. No violation is left. These rules find only a part of all problems.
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
- The panel sometimes kept the wrong height, and cut off what was below.
- "Add or replace files" was missing after an upload.

Chrome has a fault of its own: if its developer tools slow down the network, requests from background workers fail. The tests use a really slow connection instead.

## Not part of the core

- Pages for connected PCs, and sending from the website to a PC (M5).
- The guided choice between the ways online, with a test from a phone (M5). The setup asks for a public address already.

## Not tested

- **Real phones.** Above all Safari on an iPhone: downloads, uploads from the camera roll, and the reminder.
- Firefox and Safari.
- Screen readers and use by keyboard alone, by a person.
- A real authenticator app and a real passkey.
- Link cards in Discord, Telegram and others. They need a public address.
- Films from phones. Browsers show only some kinds, and the server does not convert any.
- The website through the relay.
