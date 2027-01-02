<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/hero-dark.webp">
    <img src="docs/images/readme/hero-light.webp" alt="Bulkferry. Send files across the room, or across the world.">
  </picture>
</p>

<p align="center">
  Right-click a file, choose Bulkferry, done.<br>
  Straight to a computer nearby, or as a link from your own server for everyone else.
</p>

<p align="center">
  <a href="https://github.com/Noted5/Bulkferry/releases/latest"><img src="https://img.shields.io/github/v/release/Noted5/Bulkferry?style=flat-square&label=release&color=297cef" alt="Newest release"></a>
  <a href="https://github.com/Noted5/Bulkferry/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Noted5/Bulkferry/ci.yml?branch=main&style=flat-square&label=checks" alt="State of the checks"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/Noted5/Bulkferry?style=flat-square&label=licence&color=297cef" alt="MIT licence"></a>
  <img src="https://img.shields.io/badge/runs_on-Windows,_macOS,_Linux-297cef?style=flat-square" alt="Runs on Windows, macOS and Linux">
</p>

<p align="center">
  <a href="#install-the-app"><b>Install</b></a> &nbsp;&nbsp;
  <a href="#features"><b>Features</b></a> &nbsp;&nbsp;
  <a href="#your-own-server-in-five-minutes"><b>Your own server</b></a> &nbsp;&nbsp;
  <a href="#docs"><b>Docs</b></a> &nbsp;&nbsp;
  <a href="#feedback"><b>Feedback</b></a>
</p>

---

Bulkferry has two parts, and the second one is optional:

- **The app** for Windows, macOS and Linux sits quietly in the tray. It sends files straight to other computers in your network, and to phones with the free LocalSend app, at full speed and without a server.
- **The server** runs on your own computer or NAS with Docker. It adds links that work anywhere, with a password and an end date, and shared rooms where a group collects files.

Nobody can put a file on your computer without you accepting it. Files are encrypted on their way. There is no account to make, and no statistics about you.

## Send to somebody nearby

Choose the files, choose the person. The other side sees what is coming and takes all of it or only some files. Phones with [LocalSend](docs/install.md#phones-with-localsend) show up in the same list.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/nearby-dark.webp">
  <img src="docs/images/readme/nearby-light.webp" alt="Three windows of the app: the chosen files, the people nearby, and the offer on the other computer">
</picture>

## Or send a link

You can pass the link on at once, while the upload is still running. Visitors need only a browser: they see how far it is, get a reminder when it is ready, and look at pictures before they download them, also those of a camera or from Photoshop.

For a group, open a [shared room](docs/setup-server.md#shared-rooms): everybody with the link sees all files and adds their own, for example after a trip.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/links-dark.webp">
  <img src="docs/images/readme/links-light.webp" alt="Making a link with a password in the app, the page that visitors see during the upload, and a gallery of pictures">
</picture>

## Install the app

Load the file for your system from the **[newest release](https://github.com/Noted5/Bulkferry/releases/latest)**.

| System | File | Then |
| --- | --- | --- |
| **Windows** 11, and 10 from version 2004 | [`Bulkferry-win-Setup.exe`](https://github.com/Noted5/Bulkferry/releases/latest/download/Bulkferry-win-Setup.exe) | Open it. No administrator rights are needed |
| **macOS** 13 and newer | `Bulkferry-….dmg` | Open it and drag Bulkferry to Applications |
| **Ubuntu** 22.04, **Debian** 12 and newer | `bulkferry_…_amd64.deb` | `sudo apt install ./bulkferry_*_amd64.deb` |
| Other **Linux** | `Bulkferry-…-x86_64.AppImage` | Make it executable and open it |

> [!NOTE]
> **Windows and macOS warn you the first time,** because Bulkferry has no paid certificate. [Install Bulkferry](docs/install.md) shows what to press, how to check the file, and how to remove everything again.

**Your first files:**

1. Open Bulkferry on both computers. They find each other when they are in the same network.
2. Right-click a file or a folder and choose **Bulkferry**. On Windows 11 it is under **Show more options**, on a Mac under **Quick Actions** or **Services**.
3. Choose **Send to someone nearby** and pick the other computer.
4. On the other one, press **Accept**.

A phone does not need Bulkferry: it appears under "Nearby" with the free [LocalSend](https://localsend.org) app. Or scan a QR code, and any browser in the same network can load the files. With your own server, [Bulkferry can be in the share menu of Android](docs/setup-server.md#share-from-an-android-phone), too.

## Your own server, in five minutes

You need a computer with [Docker](https://docs.docker.com/get-started/get-docker/) that stays on, such as a home server or a NAS. Load [`compose.yml`](https://github.com/Noted5/Bulkferry/releases/latest/download/compose.yml) into a folder of its own, open a terminal there, and run:

```
docker compose up -d
docker compose logs
```

Open `http://localhost:8080`, or the address of that computer with `:8080`, and enter the **setup code** from the log.

This works in your home network. [Set up Bulkferry Server](docs/setup-server.md) explains how to put it online with HTTPS in four ways, how to choose the disks, how to install it on [Unraid](docs/setup-server.md#unraid), how to [check uploads for viruses](docs/setup-server.md#virus-scan), and how to connect the app.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/readme/server-dark.webp">
  <img src="docs/images/readme/server-light.webp" alt="The settings of the server: appearance, access, limits, storage, statistics, health, messages, users, backup and more">
</picture>

## Features

### In the app

| Feature | What it does for you |
| --- | --- |
| **Right-click to send** | Any mix of files and folders, in Windows Explorer, Finder, GNOME Files, Dolphin, Nemo and Thunar |
| **Goes on by itself** | After a lost connection or a restart, a transfer continues where it stopped |
| **Waits for others** | The other computer is off? The files go out when it comes back |
| **Several people at once** | One offer, many receivers. Texts and links work too |
| **Phones with LocalSend** | Android and iPhone with the free [LocalSend](docs/install.md#phones-with-localsend) app send and receive like any other device nearby. Computers with LocalSend work too |
| **Phones without an app** | A QR code opens a page in the browser to get files and to send some back |
| **You decide** | Accept only some files, always accept your own computers, or block somebody |
| **Everything in its place** | Own folders for pictures, videos and other types, or for one device |
| **Copied files** | A keyboard shortcut opens the window with what you have just copied |
| **Pause and order** | Pause a transfer, send another one first, or limit the speed |
| **Does not disturb** | Offers wait during games, films and presentations. On Linux, during "Do not disturb" |
| **Connection check** | Shows the real speed to a device, and whether it uses cable or Wi-Fi |
| **Links from the app** | Make, copy, extend and withdraw links, on several servers if you like |
| **Files from others** | A link where people send files to you. They arrive on your computer by themselves |

### Links

| Feature | What it does for you |
| --- | --- |
| **Password, end and beginning** | A link can need a password, end by itself, and open later with a countdown |
| **End-to-end encryption** | For links that not even the server can read. Visitors still need only their browser |
| **Previews** | Pictures as a gallery, videos, sounds, PDF and text. Also camera raw files, Photoshop and Illustrator, and HEIC in Safari |
| **Change it later** | Add or replace files while the link works, go back to an old version, or undo a withdrawal |
| **Shared rooms** | Several people [add files to one place](docs/setup-server.md#shared-rooms), and everybody sees new ones at once. Guests need only the link and a name |
| **Collections** | One page for several links, for example all albums of a trip |
| **Only for some people** | Links that open only for people with an account, or for some of them |
| **Own look** | A title, a message, a colour and a background for each link, and a QR code |
| **Sent by email** | The server sends the link to others, and reminds you before it ends |
| **From an Android phone** | [Install the website](docs/setup-server.md#share-from-an-android-phone), and share photos and videos from any app straight to it. Needs HTTPS and Chrome |
| **Files to you** | Anybody with the link can send files to you, without an account and within your limits |

### On the server

| Feature | What it does for you |
| --- | --- |
| **Small** | A download of less than 10 MB, for amd64 and arm64 |
| **People** | Accounts with roles, limits and invitations |
| **Safe sign-in** | Passkeys, authenticator apps, or Google, Discord and any other service with OpenID Connect |
| **Storage** | Up to four disks, folders for each type of file, or S3 storage. The same file is kept only once |
| **Virus scan** | [ClamAV](docs/setup-server.md#virus-scan) can check every upload before anybody can load it. You switch it on, because it needs about 1.5 GB of memory |
| **Your design** | Name, logo, colours, light and dark, and background pictures, also as a slideshow |
| **Messages** | To Discord, Telegram, Slack, ntfy, Gotify, email or a program of your own |
| **Takes care of itself** | Encrypted backups every night, and a warning when the disk is almost full or the internet cannot reach it |
| **Control** | Statistics, a log, limits for size and file types, and blocked addresses |
| **For scripts** | API keys, an [API](docs/api.md), and a ready file for ShareX |
| **Online in four ways** | Your own relay, direct, Tailscale Funnel or Cloudflare Tunnel. The last three are experimental |

### At home on every system

The app is made for each system on its own: a native window on Windows, Liquid Glass on macOS 26 and newer, and a window for GNOME, KDE and other desktops on Linux.

![The app on a Mac: the main page, an offer in dark mode, and a running transfer](docs/images/macos.png)

## Docs

| I want to | Read |
| --- | --- |
| Install, update or remove the app | [Install Bulkferry](docs/install.md) |
| Find out why nobody shows up nearby | [Nobody shows up under "nearby"](docs/install.md#nobody-shows-up-under-nearby) |
| Exchange files with a phone | [Phones with LocalSend](docs/install.md#phones-with-localsend) |
| Run my own server | [Set up Bulkferry Server](docs/setup-server.md) |
| Put it online without a public address at home | [A relay in the Oracle Cloud](docs/setup-oracle-relay.md) |
| Collect files with a group | [Shared rooms](docs/setup-server.md#shared-rooms) |
| Share from an Android phone | [Share from an Android phone](docs/setup-server.md#share-from-an-android-phone) |
| Check uploads for viruses | [Virus scan](docs/setup-server.md#virus-scan), also [on Unraid](docs/setup-server.md#clamav-on-unraid) |
| Fix a problem with the server | [Help with problems](docs/setup-server.md#help-with-problems) |
| Write a script or a program for it | [API of the server](docs/api.md) and its [OpenAPI file](docs/openapi.yaml) |
| Know how it works inside | [Protocol in the local network](docs/protocol-lan.md), [encrypted links](docs/encrypted-links.md) and [technical decisions](docs/decisions/) |
| See what changed, and what comes next | [Changes](CHANGELOG.md) and [the plan](docs/plan.md) |
| Build it or help | [Contributing](CONTRIBUTING.md) |

## Feedback

Bulkferry is young, and what you tell us decides what gets better first.

| What is it? | Where to go |
| --- | --- |
| **Something does not work** | [Report a problem](https://github.com/Noted5/Bulkferry/issues/new?template=bug.yml) |
| **You miss something** | [Suggest an idea](https://github.com/Noted5/Bulkferry/issues/new?template=feature.yml) |
| **A question, or how you like it** | [Write to us](https://github.com/Noted5/Bulkferry/issues/new?template=question.yml) |
| **A security problem** | [Report it privately](https://github.com/Noted5/Bulkferry/security/advisories/new), please not as a public issue |

If you like Bulkferry, a star helps others to find it.

## Code signing policy

Bulkferry plans to apply for free code signing. Until then, the programs for Windows are not signed. Afterwards: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committer, reviewer and approver: [Noted5](https://github.com/Noted5)
- Every release is built by GitHub from the public source code, and a person approves it. See [Make a release](docs/releasing.md).

### Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it, except for the search for updates:

- **Updates:** once a day, the app and the server ask GitHub for the newest version. They send nothing about you or your computer, but GitHub sees your IP address, as with every visit ([privacy statement of GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)). You can switch this off in the settings.
- **In your network:** while Bulkferry is online, other computers there can see that it is running, and on which system. They learn its name only when they ask it directly, as Bulkferry on another computer or LocalSend on a phone does. You can switch LocalSend off in the settings.
- **On Windows,** Bulkferry asks before it loads the Windows App Runtime from Microsoft ([privacy statement of Microsoft](https://www.microsoft.com/en-us/privacy/privacystatement)).
- **The virus scan** of a server loads its definitions from ClamAV, but only after an admin has switched it on. No file leaves the server for it.
- **Servers** get what you send them. Whoever runs a server can read the files there, except in end-to-end encrypted links.

---

<p align="center">
  Created by Noted5 with Claude. <a href="LICENSE">MIT licence</a>, and <a href="THIRD_PARTY_NOTICES.md">licences of others</a>.
</p>
