# Results of M2

Tested on 25 December 2026 on one Windows 11 PC, with the command line on a Mac as the other side, and on [Windows 10](#windows-10).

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

Tested on 25 December 2026 with a fresh Windows 10 Enterprise 22H2 (build 19045.2006) in a virtual machine, with real mouse clicks. It had no Windows App Runtime and no Visual C++ runtime. The other side was the command line on Windows 11.

| Check | Result |
| --- | --- |
| Install without administrator rights | Works. The loader and the runtime come from Microsoft, about 25 seconds after "Yes" the window opens |
| Answer "No" to the runtime | Nothing is installed. The next start asks again |
| First start and the question of the firewall | Works |
| Receive 10 files, 268.8 MB | Works, all checksums equal |
| Right-click on 5 files and folders, send 268.8 MB to an address | Works, all checksums equal. The entry is directly in the menu |
| Notification: Accept, Decline, Show, Open folder, and a click on the text | All work |
| Tray icon and its menu, dragging a file into the window, settings, light and dark | Work |
| Update while BulkShare runs | Works |
| Start with Windows | Only the agent starts, with 2.9 MB private memory |
| Remove | Nothing of BulkShare stays except the settings and received files. Windows keeps a few entries in its own caches |

Found and fixed there:

- Headings and buttons had the font of Windows, because Windows 10 does not know "Inter Medium" and "Geist Medium" as names of families.
- "Open folder" opened the folder behind the window of BulkShare.
- Microsoft's installer showed an empty black window.
- After a "No" the question for the runtime came a second time.
- The settings spoke of "Show more options", which only Windows 11 has.

Not tested on Windows 10: finding devices by themselves, because the virtual network does not let that through, the sounds, because the machine had none, versions older than 22H2, and an account that is not in the group of administrators.

## The extra features

Tested on 25 December 2026 on the Windows 10 machine with real mouse clicks and keys, with command lines and a browser on Windows 11 as the other side. The new screens were also opened on Windows 11, light and dark.

| Feature | What was done | Result |
| --- | --- | --- |
| F29 Text | Written by hand, and copied and opened with the shortcut | Arrives |
| F30 History | Entries of both directions, "Send again" | Works, also for a device that has to be found first |
| F31 Speed limit | Limits of 7.5, 10 and 50 MB per second with a large file. An own limit typed with a comma, with a point, and wrong | 6.9, 9.8 and 49.7 MB per second. The field is only there for an own limit |
| F32 Several people | Three chosen, one of them away | Two got the files at once, the third one's wait |
| F34 Phones | Page opened in a browser at the size of a phone. One file loaded, three sent back, two of them with the same name | All bytes equal, both names kept |
| F34 QR code | Read back from a picture of the screen | Holds exactly the address |
| F35 Waiting | Receiver switched off, files sent, receiver switched on | They left within 7 seconds. They also wait through an update of BulkShare |
| F36 Shortcut | 12 times, also right after closing the window and after a start | 11 times. The very first try showed no window, and that never happened again |
| F38 Folders | A picture and a document, with a folder for pictures | Each in its place, and the offer says so before |
| F39 Quiet mode | An offer during a full-screen window | Nothing to see until it was closed, then the offer |
| F42 Connection check | Between the machine and the PC | 51 to 62 MB per second there, 87 to 92 back, "cable, 1 Gbit/s" |
| F43 Waking | The signal was caught in the network | Correct, for the right network card, and repeated |

With all of this, the idle agent needs 3.5 MB private and 24 MB working memory, and 0.06 % of one core over 160 seconds.

New automatic tests cover the same things without a window, and what a stranger could try at the page for phones: a wrong code, a second browser, a wrong host name, tricks in file names, too many or too few bytes, and files that nobody accepted.

Found and fixed during the test:

- Files could not find a device again after only one transfer, because its address was not noted.
- A device that does not answer stayed in the list as nearby.
- Speed limits above about 4 MB per second were never reached, because Windows wakes a program later than asked. 7.5 gave only 4.4.
- The connection check gave up too early on a busy computer.
- Files from the right-click menu closed the page for a phone that was connected.

## Movement

Filmed in the real window at about 100 pictures per second, and measured from the pictures. The rules are in [decision 0010](decisions/0010-movement.md).

| Movement | Measured |
| --- | --- |
| New page | Fades in between 130 and 180 ms after the click, slows down gently, and rests after about 330 ms. The window is never empty in between. The same in eight changes, and no problem with twelve changes 40 ms apart |
| Page that pops up | From 91 to 100 % within about 150 ms, without a halt, then still |
| Sign of a failure | Exactly in the middle of its circle, large and small. The one of the icon font was 1 pixel off |
| Switcher over two places (153 pixels) | 5 pixels past the target after 180 ms, at rest after 260 ms |
| Field for an own speed limit | Visible after about 140 ms. The first version, with a transition of Windows, took 570 ms |
| Progress bar at 60 MB per second | About 5 pixels every 60 ms, without stops. The first version moved 18 pixels and then nearly stood still |
| Finish mark | 80, 70 and 72 pixels wide, within 250 ms after it can be seen |
| Mark of a failure | 7 pixels to the left, 6 to the right, 3 to the left, and back |
| Open window without movement | 0.08 % of one core over 20 seconds |
| Animations switched off, on Windows 10 | A page changes in one step |

## Review of everything

On 25 December 2026, all code of the app was read again in one go, with one question: what happens if somebody is quick, late, interrupted, or in an unusual place? That led to more than 20 fixes, listed in the [changelog](../CHANGELOG.md). How they were checked:

| Checked | How |
| --- | --- |
| Two clicks on "Remove" | The old window crashed, the new one goes on |
| Accepting into a folder that cannot be used | Before: nothing to see. Now both sides say why. Also an automatic test |
| "Cancel" while an incoming transfer is paused | Before: no effect. Now it ends at once, and the sender hears it. Also an automatic test |
| An offer while writing a text | After the answer, the text is there again |
| Files added during an offer | They wait and come afterwards |
| People who left, forgotten devices, quiet mode during a transfer, old unfinished files | Automatic tests |
| Own picture: choose, change, remove | In the window, with the dialog of Windows |
| A device: rename, block, ask again, forget | In the window |
| Update with "Start with Windows" switched off in the Task Manager | On Windows 10. It stays off |
| Screen of 1024 by 600 | On Windows 10. All buttons can be seen |

Found by reading only, and not seen in action: the empty tray icon at sign-in, the blurry icon on screens with scaling, a moved Downloads folder, sending after a long sleep, and very low speed limits with many receivers.

Known limit: text fields have the font of Windows, because the library for the window cannot change it.

## Updates

Tested on 26 December 2026 on the Windows 10 machine, with two versions made by `packaging/windows/release.ps1`, throwaway keys and a small web server in place of GitHub.

| Case | Result |
| --- | --- |
| Installer (16.5 MB) | 2.2 seconds, no administrator rights, listed under Windows apps. The firewall asks once, because the folder is a new one |
| No release | "There is no release yet" |
| List changed after signing, or signed with another key | Refused, nothing is loaded |
| Damaged package | Refused after loading, nothing is installed |
| Good release, "Update" in the window | The new version is there after a few seconds, with the window at the same place |
| Automatic look, two minutes after the start | A notification with "Update now" and "Later" |
| "Update now" without a window | Installed in the background, and a notification says so |
| "Start with Windows" switched off before | Stays off |
| Uninstall | Program, menu, autostart and start menu entry are gone. The settings stay |

Not tested: a real release on GitHub, because the repository is still private, and the installer on Windows 11.

## Tried by the owner

On Windows 11, on 25 and 26 December 2026: a real phone, quiet mode, the sounds, the movement, the start with Windows and the profile picture all work.

The right-click menu showed three entries, and all of them opened the program of the [first experiment](experiments/02-windows-menu.md), which was still registered on that computer. After removing it, one entry is left, and it opens the app.

## Not tested

- On Windows 11, by hand: the buttons in a notification, the tray menu and dropping files. All of them work on Windows 10.
- The arrow that lifts while files are above the window, and the breathing sign while nobody is nearby. They are built like the parts that were filmed.
- The page for phones while the phone is locked.
- Waking a real computer. It also has to allow it in its firmware and network card.
- The connection check over Wi-Fi and with the Mac. The Mac does not tell yet whether it uses cable or Wi-Fi, that comes with its app.
- The new parts on Linux, except by the automatic tests on GitHub.
- Using the window with the keyboard alone, and with a screen reader, high contrast or scaling above 100 %.
- Windows on ARM.
