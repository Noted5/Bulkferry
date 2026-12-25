# 0008: The parts of the Windows app

**Status:** decided while building M2

| Part | Runs | Does |
| --- | --- | --- |
| `bulkshare-agent.exe` | always | Tray icon, network, transfers, notifications, sounds, settings |
| `bulkshare-ui.exe` | only while the window is open | Shows the state of the agent and sends commands |
| `bulkshare_menu.dll` | inside the Explorer | Hands the selected paths to the agent |

The window needs about 90 MB, so it is a program of its own that ends when it is closed. A crash of the window does not stop a transfer.

## How they talk

One line of JSON per message, over a named pipe on Windows and a socket file on Linux and macOS. Only the same user can open it: the pipe has an access list, and the socket lies in a private folder. Its name depends on the data folder, so tests never meet the real agent. The agent sends its whole state whenever something changes, at most four times a second. That is a few kilobytes and leaves no way for the two sides to disagree.

## Fewer libraries than the specification lists

| Instead of | BulkShare uses | Why |
| --- | --- | --- |
| `rodio` for sounds | `PlaySoundW` from Windows | Five short sounds do not need an audio engine that holds the sound device open. The volume is applied to the samples |
| A notification library | The Windows functions directly | About 100 lines, with buttons that work while the agent runs |
| Picture files for icons | `assets/logo.rs` | The mark is drawn in every size, for the tray and for all programs |

`assets/sounds.py` makes the five sounds, so nothing is copied from anywhere.

## How the sounds are made

The owner chose the [PICO sound guidelines](https://developer.picoxr.com/document/spatial-design/audio/) as the direction: light, warm, natural, and one family. So the script imitates a real thing, a soft mallet on a small bar of wood: a quiet tap, overtones that fade before the tone does, and a small room.

- Every melody uses notes of D major and says something. `incoming` stays open like a question, `received` ends in a full chord, `sent` moves up and away, `link-ready` goes one step higher, `failed` is a muted, low knock.
- They last 0.55 to 1.35 seconds. The guidelines name 0.5 to 1 second for tools and more for notifications. Longer than that would be too much for something that happens often.
- All have the same loudness for human ears, -14 LUFS (ITU-R BS.1770). At the standard volume of 70 that is about 6 decibels less.
- 48 kHz and stereo, as the guidelines say, with 16 instead of 24 bits, which nobody can hear here. Together they add 0.7 MB to the agent.

## Offers do not take the keyboard

An offer opens the window by itself, on top but without the keyboard. Windows has no simple switch for this with WinUI, so the window refuses to become active while it opens and gives the keyboard straight back. It stays closed during full-screen programs and presentations, see [0009](0009-waiting-guests-and-shortcut.md).

What the window shows needs no notification, so BulkShare takes that one back. If a second offer arrives, the first one stays on screen until it is answered, and the second waits as a notification. Otherwise a click meant for one person could accept the files of another.
