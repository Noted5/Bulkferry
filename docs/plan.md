# Bulkferry plan

What gets built, in which order, and how we know a step is finished. The full specification is a private note of the owner, and the documents here quote what matters from it. Work stops after every milestone until the owner says go.

## Where we are

**The name is new:** until 28 December 2026, Bulkferry was called BulkShare. The results of the milestones up to M8 still use the old name. See [decision 0025](decisions/0025-the-name.md).

**M6 is built:** the Linux app with icon, notifications, entries in four file managers, a window made of Arc UI, a .deb and an AppImage. Transfers with Windows work both ways on GNOME and KDE. It was tested in a virtual machine, not on a real computer. See the [results of M6](m6-results.md).

**M5 is built:** the app makes links on a server, uses the home address first, and takes files from the website. It was tested on one PC, also with a rebuilt relay. Its extra features are built too: messages to Discord, Slack, ntfy, Gotify and webhooks (F11), uploads from ShareX (F21), warnings about the server (F51) and the notice about new versions (F52). It was tested with a real relay at Oracle and a real home server: 5 GB arrived unchanged, also with a restart of the relay in the middle. See the [results of M5](m5-results.md).

**M10 is version 1.2:** more previews (F49), the share menu of Android (F9), shared rooms (F25) and a trial for a direct way over the internet (F44), which is not built. See the [results of M10](m10-results.md).

**M9 is version 1.1:** phones with LocalSend (F26), the virus scan (F17), and fixes from a review of everything. The rest of M9 moved to later versions, so the fixes do not have to wait. See the [results of M9](m9-results.md).

**M8, the first release, is published,** as BulkShare 1.0.0. See the [results of M8](m8-results.md). More languages (F53) moved to a later version.

**M7, the macOS app, is built and tested** on a Mac with Apple silicon, together with Windows and Linux. See the [results of M7](m7-results.md).

**Second round of wishes:** own accent colour, rules for the background, several disks and folders for types of files, a page for every user, and a review of security, mistakes and speed. See the [results](m5-results.md#several-disks-users-and-a-review).

**Third round of ideas, before M6:** 17 ideas in five parts, with a stop after each.

| Part | Ideas | State |
| --- | --- | --- |
| 1. Links and accounts | F47, F50, F54, F55, F56, F59, F63 | Built, see the [results](m5-results.md#third-round-of-ideas-part-1-links-and-accounts) |
| 2. Storage | F61, F60, F20 | Built, see the [results](m5-results.md#third-round-of-ideas-part-2-storage) |
| 3. App | F64, F10, F65, F66, F70 | Built, see the [results](m5-results.md#third-round-of-ideas-part-3-app) |
| 4. Email | F12 | Built, see the [results](m5-results.md#third-round-of-ideas-part-4-email) |
| 5. End-to-end encrypted links | F33. Last, because it changes what previews, zips and F61 can do | Built, see the [results](m5-results.md#third-round-of-ideas-part-5-end-to-end-encrypted-links) |

**After M5, wishes of the owner:** other services for signing in (F16, from M9), a way back in, Telegram, and more ways to change the look. See the [results](m5-results.md#after-the-first-days-with-a-real-server).

**M4, the website, is built.** Setup, upload, the live page for visitors, links, account and settings work in Chrome on desktop and phone sizes. See the [results of M4](m4-results.md). Its extra features are built too: links for receiving files (F1), QR codes (F4), previews (F6), editing (F7), pasting (F8), statistics (F13), themes and slideshow (F22), legal pages (F24), link cards (F46) and file versions (F48).

**M3, the server core, is built and tested in Docker on a PC.** A 10 GB upload survived two kills of the server, and expired links disappear from the disk. See the [results of M3](m3-results.md).

**The core of M2 is built and tested on Windows 11 and Windows 10**: agent, window, right-click entry, notifications, sounds and settings. Transfers with the Mac work in both directions. See the [results of M2](m2-results.md). Its extra features are built too: texts, history, speed limit and several receivers (F29 to F32), guests with a browser (F34), waiting files (F35), the shortcut (F36), rules for folders (F38), quiet mode (F39), the connection check (F42) and waking (F43).

**M1 is built and tested on Windows, Linux and macOS**, also between the PC and the Mac. A speed test with a cable on the Mac is still open. See the [results of M1](m1-results.md).

**M0 is finished except for three tests that need the owner's devices.**

| Experiment | Result | Still open |
| --- | --- | --- |
| [1. Windows window](experiments/01-windows-window.md) | Proceed | 458 to 501 ms to open, target is under 500 |
| [2. Right-click entry](experiments/02-windows-menu.md) | Proceed | A look at the real menu |
| [3. Speed with TLS](experiments/03-tls-speed.md) | Proceed | PC to Mac |
| [4. Arc in Docker](experiments/04-arc-in-docker.md) | Proceed | Nothing before M3 |
| [5. Velopack](experiments/05-velopack.md) | Proceed on Windows | macOS, belongs to M8 |
| [6. Relay](experiments/06-relay.md) | Proceed | Nothing. Tested for real in M5 |
| [7. macOS app](experiments/07-macos-ad-hoc.md) | Proceed | A downloaded copy, before M8 |

## Decisions the owner still has to make

| Question | Proposal | Needed before |
| --- | --- | --- |
| 10 GbE target: no test hardware | Report it as untested | M1 |

## Milestones

| | Goal | Finished when |
| --- | --- | --- |
| **M1** | Local transfer engine | Two command lines on PC and Mac discover, offer, accept, transfer, cancel and resume. Speeds are measured |
| **M2** | Windows app | Right-click to "Open folder" works in both directions with the Mac command line. The idle budget is met |
| **M3** | Server core | A 10 GB upload survives a killed server. An expired share disappears from disk |
| **M4** | WebUI and share page | Browser to link works on desktop and phone, with the live upload page |
| **M5** | App and server together | A 5 GB link works at home and through the relay. A relay restart only pauses it |
| **M6** | Linux app | Transfers with Windows work both ways, on GNOME and KDE |
| **M7** | macOS app | Transfers with Windows and Linux work both ways |
| **M8** | Release 1.0 | A new user installs app and server from the README alone |
| **M9** | Version 1.1 | F26, F17. F16 is done |
| **M10** | Version 1.2 | F49, F9, F25, and a trial for F44 |
| **M11** | Version 1.3 | F53, and anything moved here |

M2 and M4 stop twice: once when the core works, and once when their extra features are done.

## M1 in steps

Every step ends with passing tests on Windows, Linux and macOS.

| # | Step | Crate | Proof |
| --- | --- | --- | --- |
| 1 | Write `docs/protocol-lan.md`: identity, messages, limits, data header, resume, errors | | Owner can read it before code follows |
| 2 | Safe file names: hostile paths, reserved names, overlong paths, hidden direction characters | `bf-core` | Unit tests and fuzzing |
| 3 | Device identity, settings and known devices, trust tied to the fingerprint (F27) | `bf-core` | A changed fingerprint gives a warning |
| 4 | Mutual TLS 1.3 and the control messages, with size limits | `bf-lan` | Tests with broken, slow and oversized input. Fuzzing |
| 5 | Offer, accept, decline, expiry, and accepting only some files (F28) | `bf-lan` | Nothing is written before accepting |
| 6 | One data connection: `.bspart` file, BLAKE3, rename, download mark | `bf-lan` | A killed transfer leaves no finished-looking file |
| 7 | Resume and cancel | `bf-lan` | Tests that drop the connection at random points |
| 8 | Several connections, packed small files, best network path, speed limit (F31) | `bf-lan` | 10,000 small files and speed targets |
| 9 | Streamed zip with ZIP64 | `bf-core` | Opens in Windows, macOS and Linux tools |
| 10 | Discovery with mDNS and manual address | `bf-lan` | PC and Mac find each other |
| 11 | Text messages (F29), several receivers (F32), history (F30) | `bf-core`, `bf-lan` | End-to-end tests |
| 12 | `bf-cli send`, `receive`, `bench`, and the measurements between PC and Mac | `bf-cli` | Report with numbers next to `iperf3` |

With the first dependencies, `cargo audit` and `cargo deny` join the checks.

## Versions 1.2 and 1.3 in steps

Steps 1 to 5 are version 1.2, and step 7 is version 1.3. The server part is then useful early, and the two largest risks do not hold it up. Every step ends with passing tests, real evidence and a stop.

| # | Step | Size | Proof |
| --- | --- | --- | --- |
| 1 | **Repairs.** The time limit of the virus scan in `compose.yml` goes from 10 to 50 minutes. Full tests for the limits of LocalSend lists, email codes and password guesses. Look at all components for new versions and security problems | S | Tests. A file that needs longer than 10 minutes is checked to the end. **Done on 1 January 2027:** in an archive of 420 MB on a very slow scanner, the test virus at the end was found after 16 minutes. With the old limit, the file went through |
| 2 | **Trial for F44,** without building the feature: size and memory of the app with `iroh`, and how often two computers in different networks find a direct way | S | Numbers, and a decision to build it or not. **Done on 1 January 2027:** it works between ordinary homes, but the app grows by half. [Results](experiments/08-iroh.md) |
| 3 | **More previews (F49)** | M | Real files of each type on a computer and a phone, also in encrypted links. **Done on 2 January 2027,** but without an iPhone in the hand. [Results](m10-results.md) |
| 4 | **Phone share menu (F9)** | M | Photos and a large video from the share menu of an Android phone become a link. **Done on 2 January 2027** on an Android tablet. [Results](m10-results.md) |
| 5 | **Shared rooms (F25).** The rules first, then the code | L | Three people add and load files at the same time, and everybody sees it at once. **Done on 2 January 2027** with three browsers on one PC. [Results](m10-results.md) |
| 6 | **Direct over the internet (F44),** if the trial was good | L | **Not built.** The owner decided on 2 January 2027 that it is not needed. Links through the own server cover it |
| 7 | **More languages (F53).** Last, because every other step brings new texts | L | A person who speaks the language has read every text |

### What the steps build on

- **F49 in the browser, not on the server.** The specification wants a separate, limited process for these files. The browser of the visitor is one already, and today the server never opens a picture of a stranger. It should stay like that.
  - Camera RAW: almost every file has a finished JPEG inside. The page loads only that part.
  - PSD: the finished picture that Photoshop stores in the file. Without one, there is no preview.
  - AI: most files are a PDF inside, and are shown as one.
  - HEIC: only Safari can show it. The free decoders have licences that do not fit, or are large C libraries for strangers' files. Other browsers say why there is no preview.
- **F9** needs HTTPS and the website installed as an app. Only Chrome and its relatives on Android can do it, not Firefox and not the iPhone, so the hint shows up only there. The website has no manifest yet. A large video goes through a helper in the browser first. The first thing to find out is how large it may be.
- **F25** reuses links, limits, the virus scan and the live news. The rules are in [0030](decisions/0030-shared-rooms.md). In short: the owner makes a room with a link, a password and an end date. Everybody with the link gives a name, sees everything, and adds files. Everybody can delete only their own files, and the owner can delete all of them. Files count for the storage of the owner. Rooms have no end-to-end encryption at first.
- **F53** is larger than it looks: about 1,000 texts on the website, and several hundred more in the apps, which have no language file yet. That comes first, and then the languages.

### Components, looked at on 1 and 2 January 2027

None of the versions in use has a known security problem. Almost every newer one was only a few days old, so nothing was changed for 1.2 except the image that builds the server. Before the next release, look again:

- **`ksni` 0.4.1:** repairs changes of the tray icon that could get lost on Linux.
- **`motion` 15.1,** `tao`, `wry`, `ureq` and the small updates of the other libraries.
- **`frp` 0.73:** faster and needs less memory, and has no security fix. Both ends of the relay should change together.
- **`flate2` 1.2** brings two libraries that have existed only since October 2026, `sirocco` and `adler32furious`. Look at them closely before taking them.
- **`tonistiigi/xx` 1.10:** only needed for building the image. Nothing in it concerns us.
- **Tailscale 1.106.7** has no Docker image.
- **`chrono`** has no maintainer any more. It is only in `Cargo.lock`, as an unused option of another library, and in none of the programs.

### What the owner decides

| Before step | Question |
| --- | --- |
| 4 | Is there an Android phone for the test? |
| 5 | Are the rules for rooms right? May people without an account add files? **Answered:** yes, and the owner of each room can limit it to people with an account |
| 6 | Build it at all? **Answered on 2 January 2027:** no. [The trial](experiments/08-iroh.md) has the numbers, in case people ask for it later |
| 7 | Which languages, and who reads them? |

## What M0 changed for later milestones

- **M2:** test a clean Windows without the runtime first. Leave Mica off. Hand over the foreground explicitly. Build the window in the style of [decision 0007](decisions/0007-native-window-in-arc-style.md).
- **M4:** load the public page separately from the admin pages. Five Arc components already use 123 of 200 KB.
- **M8:** Bulkferry fetches Microsoft's loader for Windows 10 itself. See [decision 0002](decisions/0002-windows-app-runtime.md).
- **M8:** updates with our own signature, on all systems. See [decision 0003](decisions/0003-sign-updates-ourselves.md).

## Main risks

| Risk | What we do |
| --- | --- |
| `windows-reactor` is a preview and may change | Pin the version. The window only shows state, so replacing it does not touch the engine |
| SignPath may not sign the identity package | The classic menu entry is the normal state and has to be good enough alone |
| macOS updates may need paid signing | They work without it, with our own signature. See [decision 0003](decisions/0003-sign-updates-ourselves.md) |
| 40 extra features are more work than the core | The core of each milestone comes first. Features that threaten it move to a later version |
| Oracle may take back the server | Links use an own address, so a new relay needs only a new DNS entry |

## Folders

Only the crates for M1 exist now. The others from section 4 of the specification are added in the milestone that needs them, so there are no empty shells.

| Milestone | Adds |
| --- | --- |
| M1 | `crates/bf-core`, `bf-lan`, `bf-cli` |
| M2 | `bf-ipc`, `bf-agent`, `bf-ui-windows`, `bf-shell-windows`, `packaging/`, `assets/` |
| M3 | `bf-server`, `docker/` |
| M4 | `web/packages/ui`, `web/apps/server` |
| M5 | `bf-client` |
| M6 | `bf-ui-linux`, `web/apps/linux` |
| M7 | `bf-ui-macos` |
