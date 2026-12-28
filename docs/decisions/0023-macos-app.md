# 0023: The parts of the macOS app

**Status:** decided while building M7. AppKit from Rust and Liquid Glass were decided before, in D1 and [0007](0007-native-window-in-arc-style.md).

| Part | Runs | Does |
| --- | --- | --- |
| `bulkshare-agent` | always | The same agent as on the other systems. Only `crates/bs-agent/src/macos` is new: menu bar, notifications, keychain, Finder |
| `bulkshare-macos` | only while the window is open | The window, `crates/bs-ui-macos` |

Both lie in `BulkShare.app`. The specification allows one single program on macOS. Measured, a window that was closed again left about 8 MB behind, so there are two, as everywhere else. The same messages, tests and rules count for all three systems.

## The window has two halves

- **What a page says and does** knows nothing of macOS. A page is plain data: a title, rows, fields and buttons, each with the message that a click sends. These parts are tested on every system, also on GitHub's Windows and Linux.
- **`appkit`** draws that with the controls of macOS, and changes only what is different from before. Glass is where Apple wants it: on buttons and in the title bar, not behind text.

Words that all windows need, the rules for the end of a link and the tree of files moved from the Windows window to `bs-ipc`, so there is one copy of them in Rust.

`cargo run --features pictures --example pages` draws every page with made-up news and saves pictures. A program may always look at its own windows, so this needs no permission.

## Other ways than on Windows and Linux

| Topic | Way | Why |
| --- | --- | --- |
| Icon in the menu bar | AppKit directly instead of `tray-icon` | The app needs AppKit anyway for notifications and the Finder. The icon follows the colour of the menu bar by itself |
| Keys of servers | `/usr/bin/security`, a part of macOS | The keychain remembers a program by its signature. Without a paid certificate it changes with every version, and macOS would ask for a password after each update. The key goes in through the input, where other programs cannot see it |
| Keys for copied files | `RegisterEventHotKey` of Carbon | AppKit has nothing for this that works without a permission |
| Right-click entry | A service in `Info.plist`, as D8 says | It belongs to the app, so there is no switch for it. The settings lead to the place where macOS shows and hides it |
| Quiet mode | Only while an app fills the screen | A program cannot read the focus mode. macOS itself holds notifications back then |
| Cmd+Q | Closes the window | Others could not send anything any more otherwise. "Quit BulkShare" is in the menu of the icon and in the settings |
| Memory | `MallocSpaceEfficient` in `Info.plist` | Without it, macOS kept 28 MB for the agent after an upload instead of 11 MB |
| Open files | The agent asks for 4,096 | macOS starts programs with 256, which a few transfers with small files can use up |

## The icon

`packaging/macos/AppIcon.icon` has the three slabs of the logo in two layers, so macOS 26 and newer show them as glass. Apple's `actool` makes the flat icon for older versions from the same file. It comes with Xcode, which GitHub's Macs have.

## Later

- **Updates** and a build for Intel processors belong to M8. Until then, the settings say that new versions are on GitHub.
