# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [1.2.0] - 2027-01-02

Shared rooms, more previews, and your website in the share menu of Android. Almost everything new is on the server and its website. The app has three repairs, and otherwise works as before.

**The server:** links, accounts, settings and connected computers stay as they are. Make a backup before the update, because version 1.1.0 cannot open the database any more afterwards.

### Added

- **More previews on the share page:** photos in the raw formats of Canon, Nikon, Sony, Fujifilm, Olympus, Panasonic, Pentax, Leica and Samsung, and DNG files, if the camera has put a finished picture inside. Also files of Photoshop and Illustrator, and HEIC in Safari. The browser of the visitor does it, and loads only the picture instead of the whole file. It works in encrypted links too.
- **The gallery and the card of a link** also show camera and Photoshop files that were sent on the website. For those from the app or from before, only the preview works.
- **Shared rooms:** several people add files to one place, and everybody sees and downloads all of them. New files appear for everybody at once. Guests need only the link and a name, and can delete their own files. A room can have a password, a largest size and an end date, and can be limited to people with an account. Make one under Links, Rooms.
- **Bulkferry in the share menu of Android:** the upload page offers to install the website on a phone or tablet. After that, photos, videos and all other files can be shared from any app straight to it, also large ones. This needs HTTPS and Chrome. iPhones do not allow it.

### Changed

- **Virus scan with `compose.yml`:** ClamAV may now check one file for 50 minutes instead of 10. Before, large files on a slow computer could go through without a complete check. For this, take the new `compose.yml`.

### Fixed

- **Encrypted links:** the next preview after a PDF took five seconds.
- **First start of the app:** if the computer lost power or froze a few seconds later, Bulkferry could not start any more and spoke of an "invalid peer certificate". If you see that, delete `device.crt` and `device.key` in `%LOCALAPPDATA%\Bulkferry Data`. Other devices then see this computer as a new one.
- **Windows 10:** the window did not open if the missing part from Microsoft was there within eight seconds.

### Security

- **Linux app:** a newer `zbus`, the library for messages between programs. With the old one, the icon in the tray could stop answering when it was clicked in an unlucky moment, until Bulkferry started again ([RUSTSEC-2026-0752](https://rustsec.org/advisories/RUSTSEC-2026-0752)).

## [1.1.0] - 2026-12-30

Phones with LocalSend, a virus scan for your server, and fixes from a review of the whole code. Update the app on all your computers: two of the fixes protect it from other devices.

**The server:** links, accounts, settings and connected computers stay as they are. Make a backup before the update, because version 1.0.1 cannot open the database any more afterwards.

### Added

- **Phones with the free [LocalSend](https://localsend.org) app** can send files and texts to Bulkferry, and get them from it. They appear under "Nearby" and go through the same question as everybody else. Computers with LocalSend work too. It can be switched off under Settings, General.
- **Virus scan on the server:** ClamAV can check every upload before anybody can load it. An admin switches it on under Settings, Security. It is off at first, because it needs about 1.5 GB of memory. For this, take the new `compose.yml`. The part `scanner` in it uses 2 MB of memory while the scan is off.

### Security

- **App:** a device that you send files to could fill the memory of your computer with a false answer. At worst, Bulkferry stopped. Nobody got access to files. An offer with false sizes could do the same after you accepted a part of it.
- **Server:** two additions to a link at the same time could pass the largest size that an admin allows. Codes for an own email address are limited to 20 a day, and wrong passwords in an open session also count for the account.
- **Linux app:** a newer `zbus`, the library for messages between programs. With the old one, another program of the same user could use up memory or cut Bulkferry off from the desktop ([RUSTSEC-2026-0740](https://rustsec.org/advisories/RUSTSEC-2026-0740)).

## [1.0.1] - 2026-12-28

**BulkShare is now called Bulkferry,** because a paid service for sharing files already has the old name. Nothing else changed.

### Coming from BulkShare 1.0.0

- **The app:** install Bulkferry, then remove BulkShare. Version 1.0.0 cannot update itself to the new name. Both do not see each other in the network, so change all your computers. Settings and known devices start new.
- **The server:** take the new `compose.yml`. In `.env`, every name that begins with `BULKSHARE_` now begins with `BULKFERRY_`. With your own folders in `APP_FOLDER` and `FILES_FOLDER`, everything is there again after the start. Links, passwords and backups keep working, and everybody signs in again.
- **An own relay:** it can stay as it is. Only if `RELAY_CERT` is in your `.env`, delete the folder `tls` on the relay, run the new `setup.sh` there, and copy the new line.

## [1.0.0] - 2026-12-28

The first public version. Everything below was built before it.

### BulkShare for Windows, Linux and macOS

- Right-click files or folders and send them to somebody in the same network: directly, encrypted, and at full speed. The other side accepts first, all files or some of them.
- Transfers go on after a lost connection or a restart. Files wait for a computer that is not there yet.
- A QR code for phones, texts and links, several receivers, folders as a zip, a speed limit, and a history.
- Links through your own server, with a password and an end date. They can be copied while the upload is still running.
- Updates that carry the signature of this project and install only after a click. New for Linux and macOS.

### BulkShare Server

- A small Docker image for amd64 and arm64, with a website for phones and desktops.
- Links that open later, end by themselves, or let others send files to you. Previews, collections, and end-to-end encrypted links.
- Accounts with passkeys and authenticator apps, or signing in with Google, Discord and others.
- Several disks, S3 storage, backups at night, and messages to Discord, Telegram, email and more.
- Four ways to the internet. New: your home server checks that it talks to your own relay.

### Good to know

- The programs are not signed with a paid certificate, so Windows and macOS warn at the first start. [Install BulkShare](https://github.com/Noted5/BulkShare/blob/main/docs/install.md) shows what to do.
- The ways to the internet "Direct", "Tailscale Funnel" and "Cloudflare Tunnel" are experimental.

## [0.1.0] - before the first release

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
- Updates: BulkShare looks for a new release on GitHub once a day, or when asked. It checks the signature of BulkShare first and installs only after a click, when no transfer is running.
- An installer for Windows, and scripts that make and sign a release.
- Quiet mode: during games, films and presentations everything waits, also the time to answer.
- A connection check that shows the real speed to a device, and whether both ends use cable or Wi-Fi. Also as `bs-cli check`.
- Windows 10, with a script that fetches the small loader from Microsoft that it needs.
- Movement that explains what changed: pages pop up from the main screen or glide in the direction of travel, switches spring, the progress bar glides, and the finish mark lands. None of it if animations are off in Windows.
- **BulkShare Server, the core:** a Docker image for amd64 and arm64 with a website and an API for links.
- **The website of the server,** for phones and desktops, light and dark: setup in three steps, upload files and folders, "Copy link" while the upload is still running, links with password and end date, account, and all settings for admins.
- Smooth corners like on an iPhone in Chrome, Edge and Safari 27.3 or newer. Other browsers show round ones.
- A page for visitors that shows the progress live, says when the files are ready, and reminds with a sound or a notification.
- An upload in the browser goes on after a lost connection, and after a reload once the same files are chosen again.
- Links where others send files to you, without an account, with limits for size, number and time. They never see what is there already.
- Previews of pictures, videos, sounds, PDF and text on the page of a link, and pictures as a gallery.
- Links can be edited while they work: title, message, more files, replaced files. Old versions can come back for some days, and withdrawn links for 24 hours. A link can be copied without using more disk space.
- A QR code for every link, and Ctrl+V to upload a screenshot or files.
- Title and picture of a link in chats such as Discord. Never for links with a password, and it can be switched off.
- Statistics for admins: storage, uploads and downloads over time, and files that are there more than once.
- Name, theme, accent colour, logo and several background pictures of the server, also as a slideshow, and pages for imprint and privacy.
- Uploads in parts that continue after a lost connection, a restart or a crash. The link exists from the start and shows the progress.
- Links with a password and an end date. The files disappear from the disk within a minute after the end. Downloads can be resumed, also for the zip of all files.
- Accounts with roles, limits and invitations, passkeys, authenticator apps with recovery codes, and API keys for scripts.
- Limits for size, storage and file types, blocked addresses, files that an admin holds back, a log and an audit log.
- Encrypted backup and restore of settings, accounts and records.
- **The app and the server together:** connect a computer with a code from the website. "Get a link" then stands next to "Send to someone nearby", with a password and an end date. The link works from the start and is copied when it is ready.
- Uploads from the app go on after a lost connection and after a restart of the app. At home they use the home network and skip the tunnel.
- Send files from the website to a computer with the app. Somebody there accepts first, all files or some of them.
- File lists in the app show files below their folders, with the whole name and the size, on a page of their own. In an offer, a whole folder can be left out with one click.
- The state of the server in the app, with the room that is left, and a list of the connected computers on the website.
- Two lines in the settings of the compose files choose where the app and the uploaded files go, for example on two different disks.
- Compose files for four ways to the internet: own relay, direct, Tailscale Funnel and Cloudflare Tunnel.
- **Links that open later.** Until then, visitors see a countdown, and the page opens by itself.
- **Links only for people with an account,** or only for some of them. Visitors sign in and come back to the link.
- A colour and a background picture for a single link.
- **Collections:** one page with several links, for example all albums of a trip. Links with a password show only their title there.
- Clean up: the largest, the oldest and the never downloaded links, and many of them removed in one go.
- Everybody sees in which browsers they are signed in, and signs out a lost one.
- **A backup every night** to a disk of your choice, encrypted. Each one is read back to check it, old ones go by themselves, and the server says when it fails.
- **The same file only once.** What you have on the server already is not sent again, from the website and from the app. Files with the same content share their room, whoever sent them.
- **Move files** to another disk or folder while their links go on working, also during a download and after a restart.
- **S3 storage** as a place for files, such as Backblaze B2, Cloudflare R2, Amazon S3 or Garage. The server warns when it does not answer.
- **My links in the app:** all links with their downloads and their end. Copy them, change the end, withdraw them, and bring them back within a day.
- **Receive files in the app:** a link and a QR code for phones and for people without BulkShare. What they send arrives on this computer by itself, in a folder of its own. While the computer is off, it waits on the server.
- **Download alerts:** the app says when somebody downloads from your links, once in ten minutes for each link. It can be switched off.
- **Pause** what is being sent, and "Send this one first": everything else waits until it is through. A pause sends nothing twice, however long it is.
- **Several servers** in one app, for example your own and one of a friend. You choose for every link.
- **End-to-end encrypted links,** from the website and from the app. Files, names, title and message are encrypted before they leave the computer, and only the link has the key. Visitors need nothing but their browser, also for large files and for a zip of everything.
- **Email:** the server sends through an email account that you have already. People send a link to others from the website and see who got it. Everybody can hear about their links one day before they end. The messages of the server can go out by email too.
- A line for the time zone in the compose files. Emails and the backup at night follow it.
- **Messages from the server** to Discord, Telegram, Slack, ntfy, Gotify or a program of your own: warnings, new versions, received files and new links. They never contain passwords, links or names of files, and wait if the internet is down.
- The server warns when its disk is almost full, when nobody can reach it from the internet for 5 minutes, when the certificate is not renewed, and when DuckDNS fails. It names the likely reasons.
- The speed that visitors get, measured while they download.
- A notice on the website when a new version of the server is out, with what changed.
- Screenshots from ShareX become links, with a file that the website makes for it. Scripts can upload a file with one request.
- Sign in with Google, Discord, or any other service that speaks OpenID Connect. The admin sets it up, passwords go on working.
- A way back in: admins get a code from the log of the server, and can make a link for others who lost their password or passkey.
- Received files open with a click, with previews and downloads, and uploads of others show how far they are.
- The page and the menu bar of the website can stand on the left, in the middle or on the right, and a note can stand at the bottom.
- An accent colour of your own for the website, with a colour picker that belongs to BulkShare. Text on it stays readable whatever the choice.
- The background can stay, change with every visit, change with every page, or run as a slideshow, in order or not.
- Up to four disks for uploads, and a folder of its own for pictures, videos, music, documents, archives and programs. The server warns when a disk is gone, and the other files go on working.
- A page for every user: what they use, when they were last here, how they sign in, and their links. Admins can add accounts themselves, rename them, and sign somebody out everywhere.
- The logo of the website stays in place while a long page scrolls, and fades where the page runs into it.
- In the app, a click on a link copies it. Panels and buttons have smooth corners like on the website.
- Results of the seven M0 experiments, the decision notes and the plan.
- **Linux app** for GNOME, KDE and other desktops, light and dark: the same screens as on Windows, made of Arc UI, an icon in the panel, notifications with buttons, and sounds.
- "BulkShare" in the right-click menu of GNOME Files, Dolphin, Nemo and Thunar. BulkShare keeps these entries up to date and removes them completely.
- A .deb for Ubuntu 22.04, Debian 12 and newer, and an AppImage of 9 MB for other systems. Both can be built with one command and Docker.
- On Linux, `bulkshare --copied` opens the window with copied files or a copied text. The keyboard settings of the system can give it keys.
- **macOS app** for macOS 13 and newer, with Liquid Glass on macOS 26 and newer: the same screens as on Windows and Linux, an icon in the menu bar, notifications with buttons, sounds, and "BulkShare" for files and folders in the Finder.
- `BulkShare.app` and its disk image of 7 MB can be built with one command on a Mac.

### Security

- One visitor can have at most 200 requests running at once. Before, a single address could take every connection of the server.
- An upload or request that sends nothing for a minute ends. Before, it could hold its connection for ever.
- Long lists of files from strangers are read only after the link, its password and the limit were checked.
- How long a failed sign-in takes no longer tells whether an account has a password.
- The app saves files without a question only if they came through a link for receiving that it made itself. Before, it believed any connected server that said so.
- While the server recognised a file that is there already, a second request at the same moment could have changed the data that several links share.
- Whoever sent files to somebody learned from the server what became of them: how often they were loaded, and which files were added later.
- A new password also ends an open link for setting another one. The live log ends when its admin is signed out.
- Small pictures of files count against the free room of the disk, and several very long lists of files at once no longer fill the memory of the app.
- The warning about a known name also comes if a new device hides letters in it that nobody can see. Names in encrypted links cannot turn their ending around any more.
- The app talks only to a background program of the same Windows account. Before, another account on the same computer could have taken its place and seen paths and passwords of links.

### Fixed

- On Linux, BulkShare took another program for itself if that one was an AppImage and had started it. An update would have replaced that program.

- Files could not be added to a link any more for a day after somebody had broken off an earlier addition.
- After signing in for an encrypted link, its key was lost and the link did not open.
- A link with a password let nobody in for a while after 200 visitors with the right one.
- Searching links did not find titles and names with letters such as Æ, Ø or Ü.
- Somebody new could not sign in with another service if their name had such a letter and was taken.
- Emails about a link counted old versions of its files too.
- A nightly backup that was switched off while it ran switched itself on again.
- Transfers between computers that took longer than a day started again from the beginning after a restart.
- A link with an impossible lifetime could never be finished.
- Names with letters such as Ä or É could not sign in with their password.
- While somebody uploaded thousands of files, every visitor who watched cost a large part of a processor. Five of them now cost almost nothing.
- One file that could not be deleted stopped the whole clean-up of the server.
- After cancelling an upload on the website, the screen did not go to sleep until the page was closed.
- After connecting the app to another server, unfinished uploads of the old one could come back.
- After quitting the app during an upload, the old upload could still withdraw the link that the restarted app had finished.
- Chosen words and marks on the website stayed blue with every accent colour.
- Passkeys work without entering a name first, and one that never worked no longer locks its owner out.
- The website no longer jumps when the tab changes.
- "System" as the own theme was ignored if the admin had chosen a light or dark one.
- A new accent colour went back to the old one until the page was loaded again.

- Outside of Windows, a second start of the agent took over from the running one instead of noticing it.
- A double click on "Remove" could crash the window.
- An accepted transfer that could not be saved ended without a word. Now both sides hear why.
- "Cancel" did nothing while an incoming transfer was paused.
- Offers that waited for the end of a game stayed hidden as long as another transfer was running.
- Choosing a folder for an offer that had just expired changed the normal folder for received files.
- A text that somebody was writing was lost when an offer arrived. Files that are added during an offer wait too.
- An answer that comes late no longer throws anybody out of the page they are on.
- People who had left were still in the list when the window opened again.
- After a long sleep of the computer, sending gave up at once instead of trying again.
- With a very low speed limit and many receivers, transfers broke off again and again.
- Unfinished files of old transfers were only removed if BulkShare started while online.
- Cancelling and trying again while a large folder was being read could send it twice.
- Files kept waiting for a device that was forgotten or blocked. Now that ends it.
- Received files went to the wrong place if the Downloads folder of Windows was moved.
- Updating switched "Start with Windows" and the right-click menu on again. BulkShare also sees now if the Task Manager has switched it off.
- The tray icon could stay empty if BulkShare started before the taskbar, and it was blurry on screens with scaling.
- On small screens, the buttons at the bottom of the window could be cut off.
- A profile picture could not be removed any more.
- "Send again" forgot that the files went as a zip.
- The page for phones closed after a short loss of the network.
- Transfers that you cancel yourself no longer look like an error, and messages no longer contain numbers for programmers.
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
- The checks for Linux and macOS did not compile since links came into the app.
- Whoever quit BulkShare in the moment its window opened got it back.
- The amber label for an almost full disk was too pale on white.
