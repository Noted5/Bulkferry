# Results of M2, core

Tested on 25 December 2026 on one Windows 11 PC, with the command line on a Mac as the other side. The extra features of M2 are not part of this.

## The finish line

| Goal | Result |
| --- | --- |
| Right-click on the PC, send to the Mac | Works. 10 files and folders, 268.8 MB, all checksums equal |
| Mac to PC, up to "Open folder" | Works. 3 files, 300.9 MB, all checksums equal, 57 MB/s |
| Idle: at most 15 MB of memory | 4.8 MB private, 24.9 MB working set |
| Idle: at most 0.1 % of one core | 0.055 % over 10 minutes |

The right-click entry was started through the interface that the Explorer itself uses, not with a mouse. The window appeared 0.37 to 0.55 seconds after the entry returned. The target of 0.5 seconds is not always met.

## Also tested with the Mac

| Case | Result |
| --- | --- |
| Text to the PC, then copy | Works |
| Decline, on either side | The other side is told |
| Cancel on the PC while receiving | The Mac is told, no half file stays in the folder |
| Try again after a decline | Works |
| Receiver killed at about a third, started again | The window says so and goes on by itself. Checksum equal |
| An offer that nobody answers | Stays unanswered. Nothing is accepted by itself |

Between two copies on the PC: accept only some files, zip or as they are, light and dark, all settings pages, first start.

## Found and fixed during the test

- A second offer replaced the first one on screen, so a click could have accepted the wrong files. Now the first one stays.
- An offer that opened the window took the keyboard away from the program in use.
- "People nearby" was pushed out of the window by old transfers. It now comes first.
- After cancelling a received transfer, the window said "Nothing more is sent".

## Windows 10

People will also use BulkShare on Windows 10, but the first version of the window could only start on Windows 11. Two functions of Windows were the reason, see [decision 0002](decisions/0002-windows-app-runtime.md).

| Check, all on Windows 11 | Result |
| --- | --- |
| Window with both functions missing, with Microsoft's loader | Starts, home and settings work |
| The same without the loader | Does not start, so the new way was really used |
| Icons in the older icon font | All 23 are there |
| Visual C++ runtime, which a fresh Windows lacks | No longer needed by any program |
| Final build starts without the two functions | An automatic test checks it, also on GitHub |

**No part has run on a real Windows 10 yet.**

## Not tested

- **The buttons in a notification.** Windows lists the notification, and it goes away when the sender cancels. Pressing its buttons needs a person: Microsoft Defender stopped the test script that would have pressed them, because such a script looks like malware. It reported only the script, no file of BulkShare.
- The right-click menu, the tray icon and its menu, the sounds, and dropping files, by eye, ear and hand.
- Using the window with the keyboard alone, and with a screen reader, high contrast or scaling above 100 %.
- A PC without the Windows App Runtime, so also its download.
- Changing a profile picture, blocking and renaming a device, and entering an address, through the window.
- Windows on ARM.
