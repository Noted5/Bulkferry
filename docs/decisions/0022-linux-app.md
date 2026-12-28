# 0022: The parts of the Linux app

**Status:** decided while building M6. The owner chose the small AppImage.

| Part | Runs | Does |
| --- | --- | --- |
| `bulkferry-agent` | always | The same agent as on Windows. Only `crates/bf-agent/src/linux` is new: icon, notifications, sounds, keys, file managers |
| `bulkferry-window` | only while the window is open | Tauri 2 around the page in `web/apps/linux`, made of Arc UI v2 |

The page follows `crates/bf-ui-windows` screen by screen, with the same words. It talks to the agent through the program around it, in the same JSON lines as the Windows window. What the tray shows, what the buttons of notifications do, and the sounds are shared code now.

## Other libraries than the specification lists

| Instead of | Bulkferry uses | Why |
| --- | --- | --- |
| `notify-rust` | `zbus` directly | The tray library brings `zbus` anyway. One listener hears all buttons, and a notification can be replaced and taken back |
| `keyring` | The "Secret Service" over `zbus` | `keyring` would add an older `zbus` next to the new one, and encryption libraries for a way that only programs of the same user can listen to |
| `velopack` | Nothing yet | Updates for Linux belong to M8. Until then, the settings say that new versions are on GitHub |

New are `arboard` for the clipboard, because it has to outlive the window, and `rfd` for the file dialogs of the desktop itself.

## The desktop decides

Wayland does not let a program do everything that Windows allows. Bulkferry does not fight that:

- **Place of the window:** the desktop chooses it. There is no "near the icon".
- **Icon:** GNOME shows it only with an extension. If nobody shows it for 20 seconds, Bulkferry explains that once. Everything in its menu is in the window too, also "Quit".
- **Quiet mode:** a program cannot see whether another one fills the screen. The switch "Do not disturb" of the desktop counts instead.
- **Keys for copied files (F36):** a program cannot reserve keys without asking. The keyboard settings of every desktop can start a command, so there is one: `bulkferry --copied`.

## File managers

| File manager | How |
| --- | --- |
| Dolphin | A service menu in `~/.local/share/kio/servicemenus` |
| GNOME Files | An extension if `python3-nautilus` is installed, otherwise a script under "Scripts" |
| Nemo | An action in `~/.local/share/nemo/actions` |
| Thunar | An action in its own list `~/.config/Thunar/uca.xml`. Actions of others stay as they are |

Only file managers that are installed get an entry. All of it belongs to the user, so it can be switched off without an administrator. At every start, Bulkferry brings the entries up to date, because an AppImage can lie somewhere else by then. The extension for GNOME Files hands the selection over without a limit. The others can only start a command with the names of the files, up to about two megabytes of them.

## Two files to install

- **`.deb`** for Ubuntu 22.04, Debian 12 and newer. It installs what it needs. Removing it also removes the entries of every user.
- **AppImage** for everything else, about 10 MB. It uses the WebKitGTK of the system, as most desktops have it. The alternative was to pack it in: about 100 MB, and security updates for it only with a new Bulkferry. If it is missing, a notification names the package to install. Sending by right-click needs the window, but receiving also works without it.

Both are built on Ubuntu 22.04, because a program runs on newer systems, but not on older ones than it was built on.
