# Results of M9

Version 1.1 is built in parts. Nothing of it is released yet.

## Phones with LocalSend (F26)

Phones and computers with the free LocalSend app appear under "Nearby". Files and texts go both ways, through the same question, checks and folders as always. The reasons are in [decision 0026](decisions/0026-localsend.md), and the rules in [section 13 of the protocol](protocol-lan.md#13-devices-with-localsend).

### Tested with the real program

On 30 December 2026, on Windows 11, against the official command-line version of LocalSend 1.19.1 on the same computer:

| What | Result |
| --- | --- |
| LocalSend looks for the name of the computer | Found, with the real name. The whole network only hears "Bulkferry" |
| It sends a folder and an empty file, 31.5 MB | Arrived unchanged, also through the real window |
| Declining, and a text with umlauts | Works |
| Bulkferry finds LocalSend | Yes, by itself |
| Bulkferry sends the same files, and a zip | Arrived unchanged |
| Cancelling in the middle, then sending again | No half file is left, and the next transfer works |
| LocalSend is closed | It left the list after 7 seconds |
| Bulkferry without a window for 45 seconds | 16 ms of processor time, 6 MB of memory |

The test can be repeated: `the_real_program` in `crates/bf-lan/tests/localsend.rs` says how.

### Tested with a real phone

On 30 December 2026 by the owner, over Wi-Fi, with the LocalSend app and the release build on Windows 11:

| What | Result |
| --- | --- |
| The phone appears under "Nearby" | Works |
| A text from the phone | Arrived |
| A picture from the phone | Arrived completely |
| A file of 200 MB to the phone | Sent completely |
| The same file, cancelled at 180 MB | Ended as cancelled |

### Automatic tests

Seven tests use a phone that was written from the description of the protocol. They cover choosing only some files, folders, checksums, forged names and certificates, tricks with paths, older versions without a certificate, a PIN, a full disk, pausing, cancelling on both sides, and a port that is taken.

### Not tested

- A folder to a real phone, and many or very large files from one. Only the command-line version has done this.
- Two computers with LocalSend and a real Wi-Fi between them. Some routers keep such announcements from phones. Then the address can be typed in.
- The running app on Linux and macOS. The code compiles for macOS.
- An older version of LocalSend, except with the phone of the automatic tests.
