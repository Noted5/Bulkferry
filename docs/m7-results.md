# Results of M7: the macOS app

**The goal is met:** transfers between macOS and Windows and between macOS and Linux work in both directions. All files arrived unchanged, compared by SHA-256.

![The main page, an offer and a transfer in the macOS app](images/macos.png)

## What was tested

A MacBook Pro with M1 Pro and macOS 27.3.1 on Wi-Fi, a Windows 11 PC on a cable, and the Linux package from M6 in a container on that PC. The app was built on the Mac and started from its app folder.

| | Result |
| --- | --- |
| Windows to Mac | 400 MB at 77 MB/s, accepted in the window, then "Open folder": the Finder comes to the front with the folder selected |
| Mac to Windows | Works, from files on the window to "Sent". 219 MB in 11 files, one of them an app |
| Linux to Mac, Mac to Linux | Works in both directions |
| Finding each other | Mac and Windows PC find each other by themselves |
| Names | Spaces, `&`, `ü` and `ß` arrive as they are |
| Safety mark of macOS on received files | Set on every file |
| Server | Connect, an encrypted link, the link in the clipboard, and connected again after a restart |
| Starting | Normally, quietly, a second time, and through the entry of the Finder while BulkShare is not running |
| Ending | From its own menu command, by a request of macOS, and with a signal. Nothing stays behind |
| Dialog for files | Opens over the window |

The window was worked by a helper inside of it, which presses the real buttons, because macOS did not allow clicks from outside. The two directions with Linux and the server were driven through the same messages that the window sends.

All 31 screens were looked at in the light theme, and about half of them also in the dark one. The movement between pages was filmed picture by picture.

## Measured

| | Limit | Measured |
| --- | --- | --- |
| Memory of the agent, idle | 25 MB | 9 MB, and 11 MB after an upload |
| Processor, idle | 0.1 % of a core | 0.0 % |
| From the click to the window | 500 ms | 314 to 388 ms |
| Memory of the open window | | 34 MB. Nothing of it stays when it is closed |
| Size | | App 12 MB, disk image 6.6 MB |

## Mistakes that the tests showed

- After transfers, macOS kept up to 48 MB for the agent. A setting for frugal programs keeps it at 11 MB.
- macOS allows a program 256 open files. Several transfers at once could reach that, so the agent asks for more. This was found by older tests that had never run on a Mac with this limit.
- A page flashed for a moment before its movement began.
- Pages grew out of their corner instead of their middle.

## Test list for the owner

These need a person in front of the Mac.

1. Open `BulkShare-0.1.0.dmg`, drag BulkShare to Applications and open it from there. Allow notifications and the local network when macOS asks.
2. Is the icon in the menu bar, and does its menu open? Does the window open with "Send files..."?
3. Right-click a file in the Finder. Is **BulkShare** there, directly or under Quick Actions or Services? Does the window open with this file?
4. Send something from the PC while the window is closed. Does the window come up with the offer, and does a notification with Accept and Decline appear? Try "Accept" in the notification.
5. Drag a file from the Finder onto the window.
6. Copy a file and press Control + Shift + F9, on most keyboards with fn.
7. Do the sounds and the movement please you?
8. Log out and in again. Is the icon there, without a window?

## Not tested

- Everything on the list above.
- A copy that was downloaded from the internet, and "Open Anyway".
- macOS 13 to 26, which get normal buttons instead of glass before version 26. Only macOS 27 was at hand.
- Macs with Intel processors, several screens, full screen and quiet mode, VoiceOver, and guests with a phone.
- The new checks on GitHub, and the Linux version of the parts that changed. GitHub builds and tests it with every push.

## Known limits

- This version does not update itself. That is part of M8.
- macOS shows two programs, `bulkshare-agent` and `bulkshare-macos`, in its list of processes while the window is open.

## Automatic tests

216 Rust tests pass on the Mac and 238 on Windows. The code check has no warnings on both.

- Twelve tests check what the pages say and do. They need no Mac.
- `crates/bs-agent/tests/macos.rs` starts the real program: a second start hands over its files, the clipboard, and quitting.
- On GitHub's Mac, every page is drawn once, and the app and its disk image are built.
