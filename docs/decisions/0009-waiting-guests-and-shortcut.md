# 0009: Waiting files, guests with a browser, and the shortcut

**Status:** decided while building the extra features of M2

## Files wait where they are

"Send when it comes online" (F35) and "Wake my PC" (F43) are one thing: the files wait, and if the device has told how, Bulkferry wakes it. Only a list is written down (`waiting.json`), so it survives a restart and needs no space.

- Only known devices can be waited for, because only their ID is certain.
- If a file was changed or moved meanwhile, nothing is sent. Bulkferry says so and asks.
- A device tells its hardware address only to devices that it trusts. No extra switch is needed: whoever may put files on a computer without asking may also wake it.

## Guests come through the normal door

The page for a phone (F34) uses the same code for receiving as every other transfer. So the question, safe names, free space, "keep both", history and notifications need no second version. The details and limits are in [section 12 of the protocol](../protocol-lan.md#12-guests-with-a-browser).

| New library | Why |
| --- | --- |
| `hyper` with `hyper-util` | Reads HTTP from strangers safely. Writing that ourselves would be a risk. `axum`, which the server will use, brings more than one page needs |
| `qrcodegen` | Draws the QR code. No further dependencies |

**HTTPS** is not possible here without a warning in every browser. The window says that the connection is not encrypted, and the code works for one browser only.

## The shortcut

Windows reserves shortcuts with the Windows key for itself, and Ctrl+Alt is AltGr on many keyboards, where it writes letters. So the standard is Ctrl+Shift+F9, which hardly any program uses. It can be changed or switched off. A shortcut needs Ctrl or Alt together with a letter, a digit, or F1 to F11.

## Quiet mode holds everything back

During a full-screen program there is no window, no sound and no notification. The tray icon shows a waiting offer. Meanwhile the time to answer stands still, for 3 hours at most, so the sender does not get a "nobody answered" because of a film. Afterwards everything appears with a single sound.

## Rules for folders

A folder per type and a folder per device cover the feature (F38) without a list of rules that somebody has to understand. The device counts more than the type. A folder that somebody sends always stays together.
