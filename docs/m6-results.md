# Results of M6: the Linux app

**The goal is met:** transfers between Linux and Windows work in both directions, on GNOME and on KDE, from the right-click to "Open folder". All files arrived unchanged, compared by SHA-256.

![BulkShare on GNOME and on KDE](images/linux.png)

## What was tested

One virtual machine with Ubuntu 26.04.1, once with GNOME 50 and once with KDE Plasma, both on Wayland. The other side was the Windows app on a PC. Every step was done with mouse and keyboard on the screen of the machine.

| | GNOME | KDE |
| --- | --- | --- |
| Right-click a folder and a file, send to Windows | Works | Works, also as a zip |
| Receive from Windows, accept, "Open folder" | Works | Works |
| Accept from the notification | The buttons are there | Works, up to "Open folder" |
| Starts with the system | Works | Works |
| Icon, its menu, and the dot for a waiting offer | Works | Works, dark on a light panel |
| Light and dark theme | Follows at once | Follows at once |
| An open window comes to the front | Works | Works |
| Files dragged into the window | Works | Works |
| Copy, also after the window has closed | Works | Works |
| Copied files with `bulkshare --copied` | Works, with keys from the keyboard settings | Works, started as a command |
| "Do not disturb" holds everything back | Works | Works |
| Keys for servers | GNOME Keyring | KWallet and GNOME Keyring |
| Connect a server, make a link for a folder, still connected after a restart | Not tested | Works |

The entries in all four file managers were clicked: GNOME Files with the extension and with the script, Dolphin, Nemo and Thunar. A file with quotes, spaces and letters such as `ü` in its name arrived from each kind.

**Installing:** the .deb was installed, started and removed on clean Ubuntu 22.04 and Debian 12 (without a desktop) and on Ubuntu 26.04. After removing it, only the settings of the user are left. The AppImage started with a double click on KDE.

**Special cases:** without a place for the icon, BulkShare explains that once. Without WebKitGTK, a notification names the package to install.

## Measured

| | Limit | Measured |
| --- | --- | --- |
| Memory of the agent, idle | 25 MB | 9.6 MB. With the AppImage 13 MB, and its unpacking helper needs 13 MB more |
| Processor, idle | 0.1 % of a core | Nothing measurable in 30 seconds |
| From the click to the window | 500 ms | 420 to 450 ms without a desktop. About 730 ms in the virtual machine, which has no graphics card |
| Memory of the open window | | About 240 MB, most of it WebKit. Nothing of it stays when it is closed |
| Size | | AppImage 9.4 MB, .deb 6.8 MB |

## Mistakes that the real desktops showed

- The window was 52 pixels too narrow, because Wayland counts the shadow.
- With coloured edges of letters, as Ubuntu uses them, WebKit drew some of them twice.
- A new offer in a window behind others was announced nowhere. Now the notification stays until somebody looks at the window.
- A window that opens by itself gets the keyboard on Wayland. "Accept" no longer has the focus then, so nobody presses it by accident while typing.
- Dropped files were ignored on Wayland.
- KWallet may only answer to its second name.
- Whoever quit BulkShare in the moment its window opened got it back. The Windows app had this too.
- Since M5, the Windows window kept the checks for Linux and macOS from compiling. One line was missing.

## Not tested

- A real computer with Linux, with its graphics card, sound and Wi-Fi. NVIDIA needs a special setting, which is built in but was not tried.
- Finding each other by itself between this machine and Windows, because its network is separate. The other device was found by its address. The search itself was tested in M1.
- Withdrawing links, links for receiving, and guests with a phone in the real Linux window. These pages were tested with a stand-in, and the code behind them is the same as on Windows.
- Fedora, Arch, openSUSE and other systems, X11 with a real desktop, several screens, ARM, and screen readers.

## Known limits

- Updates: this version does not update itself. That is part of M8.
- KDE shows a button to maximise. It only makes the window taller.
- GNOME Files shows a new entry of the extension after the next sign-in.

## Automatic tests

222 Rust tests pass on Linux, 226 on Windows, 49 browser tests of the website and 38 of the Linux window.

- `crates/bs-agent/tests/linux.rs` starts the real program with an own D-Bus and a stand-in for the desktop: icon, entries, receiving a file by a click on the notification, "Open folder", quitting from the menu, and removing everything.
- `web/apps/linux/tests` runs the page of the window in Chrome with a stand-in for the agent: 10 flows, and 14 screens in light and dark with checks for accessibility and for parts that are cut off.
- `docker build -f packaging/linux/Dockerfile --output target/linux .` builds both files on any computer with Docker.

The checks on GitHub had failed since M1 without anybody looking. Most tests that failed depended on the computer: on room on its disk, on an account without extra rights, on its speed, and on what Apple asks of certificates. Nothing in the programs was wrong, apart from the missing line above.
