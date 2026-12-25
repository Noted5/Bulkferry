# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Repository skeleton with the first three Rust crates, checks for every push, and project documents.
- Local transfers over TLS 1.3 with certificates on both sides: offer, accept all or some files, decline, cancel, and resume after a lost connection or a restart.
- Up to 8 connections per transfer, automatic choice of the fastest network path, and a speed limit.
- Trusted and blocked devices, a warning when a new device uses a known name, text messages, several receivers and a history.
- Folders as one zip that is created while sending.
- Discovery with mDNS that does not reveal the name of the device.
- `bs-cli` with `receive`, `send`, `text`, `nearby`, `history`, `bench` and more.
- Fuzzers for messages, block headers and file names, and checks of all dependencies for security problems and licences.
- **Windows app:** a tray program and a window in the style of Arc, light and dark. Send, receive, accept only some files, zip, cancel, try again, "Open folder", received texts.
- Notifications with buttons, five original sounds with volume, made like a small wooden thumb piano, and an icon in the tray that shows what is going on.
- Right-click entry for any mix of files and folders, under "Show more options".
- Settings for profile, receiving, sounds, notifications, known devices, start with Windows and theme.
- Setup and complete removal for the current user, and the Windows App Runtime from Microsoft if it is missing.
- Send texts and links from the window, and send files or a text to several people at once.
- Files wait for a device that is not there and go out by themselves when it comes. A device that trusts this one can be woken up first.
- A QR code for phones: any browser in the network can get files and send some back, without BulkShare.
- A shortcut that opens the window with copied files or a copied text, Ctrl+Shift+F9 at first.
- History with "Send again" and "Open folder", and a speed limit for sending, also one of your own.
- Own folders for pictures, videos and other types, and for a device.
- Quiet mode: during games, films and presentations everything waits, also the time to answer.
- A connection check that shows the real speed to a device, and whether both ends use cable or Wi-Fi. Also as `bs-cli check`.
- Windows 10, with a script that fetches the small loader from Microsoft that it needs.
- Movement that explains what changed: pages pop up from the main screen or glide in the direction of travel, switches spring, the progress bar glides, and the finish mark lands. None of it if animations are off in Windows.
- Results of the seven M0 experiments, the decision notes and the plan.

### Fixed

- The sign of a failed transfer was pale and not quite in the middle. Now it is as strong as the one for success, also in lists.
- Speed limits above about 4 MB per second sent much slower than the limit.
- A device that does not answer any more stayed in the list of people nearby.
- Somebody still counted as new right after the first transfer.
- Highlights, focus rings and long names at the left and right edge were cut off, and the scrollbar lay on top of the content.
- On Windows 10, headings and buttons had the wrong font.
- "Open folder" opened the folder behind the window.
- Installing the Windows App Runtime showed an empty black window, and after a "No" the question came twice.
- The window could not start on Windows 10, and no program could start without the Visual C++ runtime.
- The speed after a resume counted what was already there.
- Zips from a Mac could contain names that Windows cannot unpack.
- Names from a Mac kept accents as separate characters.
