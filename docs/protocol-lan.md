# BS-LAN v1

How two BulkShare devices send files to each other on a local network. No server is involved.

Words used here: the **sender** offers files, the **receiver** gets them. The sender opens all connections. The receiver only listens, so only one side needs an open firewall port.

## 1. Identity

- On first start a device creates an ECDSA P-256 key and a self-signed certificate. Both stay on the device.
- The **device ID** is the SHA-256 fingerprint of the certificate, written as 64 hex characters. People see the first 16.
- Names and pictures are claims. Trust, blocking and warnings always use the device ID.
- A device is **new** until files or text were accepted once. After that it is **known**. The owner can make it **trusted**, which accepts its offers without asking, or **blocked**. Trust is never given automatically.
- If a device uses the name of a known device but has another ID, both sides show a clear warning.

## 2. Discovery

mDNS service `_bulkshare._tcp.local.`, announced only while the device is Online.

| TXT key | Value |
| --- | --- |
| `v` | `1` |
| `id` | First 16 characters of the device ID. It is also the instance name |
| `os` | `windows`, `linux` or `macos` |

The announcement carries no name and no picture. They are read over TLS afterwards. Devices are searched for only while a list is on screen. An IP address can always be entered by hand.

## 3. Transport

- TCP, port **16979** by default. The port can be changed.
- TLS 1.3 only, with certificates on both sides and ALPN `bulkshare/1`. No session resumption and no early data.
- Certificates are not checked against an authority. The TLS handshake proves that the other side owns its key, and BulkShare then looks at the device ID.
- The TLS handshake and the first message must be finished within 10 seconds.
- The first byte inside TLS says what the connection is for: `1` control, `2` data.

A device accepts at most 64 unfinished connections. Each device ID can have 8 control and 40 data connections. The first message on a control connection is at most 128 KiB, whatever its type.

## 4. Control messages

One message is a 4-byte length (big endian) and a JSON object. Every object has `v` (the number `1`) and `type`. Unknown fields are ignored. An unknown type or another `v` ends the connection with `error`.

| Message | Direction | Fields |
| --- | --- | --- |
| `hello` | both, first | `name`, `os`, `app` (version), `port`, `addresses`, `picture` (optional: JPEG or PNG of up to 64 KB, as Base64) |
| `offer` | sender | `transfer` (32 hex characters), `files` |
| `text` | sender | `body` |
| `accept` | receiver | `token` (64 hex characters), `files`, `have` |
| `decline` | receiver | `reason` |
| `progress` | receiver | `bytes`, twice a second at most |
| `skip` | sender | `file`, `reason`: this file cannot be sent any more |
| `finish` | sender | Everything has been sent |
| `missing` | receiver | `have`: answer to `finish` if blocks are missing |
| `complete` | receiver | `failed`: list of `file` and `reason`. Also the answer to `text` |
| `cancel` | both | |
| `error` | both | `code`, `message` |
| `ping` | both | Sent every 5 seconds. A side that hears nothing for 20 seconds treats the connection as lost |

**Files in an offer.** The position in the list is the file ID.

| Field | Meaning |
| --- | --- |
| `path` | Relative path with `/` between folders |
| `size` | Bytes. Missing for a zip that is created while sending |
| `estimate` | Only without `size`: the upper limit, for the progress bar and the free space check |
| `modified` | Milliseconds since 1970, optional |
| `dir` | `true` for a folder. Only needed for empty folders |

The type of a file is not sent. The receiver shows the real extension, because a type from the sender would only be a claim.

`files` in `accept` lists the accepted IDs as ranges such as `[[0, 11], [14, 20]]`, with the end not included. This is how a receiver takes only some of the files.

**Limits**

| What | Limit |
| --- | --- |
| `offer`, `accept` and `missing` | 32 MiB |
| Every other message | 128 KiB |
| Files in one offer | 100,000 |
| `body` of `text` | 64 KiB |
| Device name | 64 characters. Longer ones are cut |
| Open offers | 3 per device, 20 in total |
| Time to answer an offer | 2 minutes |

**Reasons and codes:** `declined`, `expired`, `busy`, `no_space`, `invalid`, `version`, `failed`. A blocked device gets `declined`, so it cannot find out that it is blocked.

## 5. Data connections

After the byte `2` the sender writes the transfer (16 bytes) and the token (32 bytes). The receiver answers `1` and accepts data, or closes. The token is new for every `accept` and works only together with the device ID that made the offer.

Then the sender writes records. All numbers are big endian.

| Bytes | Field |
| --- | --- |
| 4 | File ID |
| 8 | Offset in the file |
| 4 | Length of the data, at most 1 MiB |
| 32 | BLAKE3 hash of the data |
| ... | Data |

- A file is cut into **blocks of 1 MiB**. A record carries exactly one block, and only the last block of a file is shorter. Blocks can arrive in any order and on any connection, so large files use several connections at once.
- Small files are single records that follow each other without waiting.
- Empty files and folders need no record. The receiver creates them when it accepts.
- A file without `size` is sent in order on one connection. A record with length 0 ends it, and its offset is the final size.
- File ID `0xFFFFFFFF` ends the connection. The receiver answers `1` after everything before it is written.
- File ID `0xFFFFFFFE` is a speed test. The receiver throws the data away and answers `2`.

## 6. Sending with all available speed

1. The sender knows several addresses of the receiver: the one it used and the ones from `hello`. For transfers over 64 MiB it opens a data connection on each of them at the same time, runs a short speed test, and uses the fastest. An address that does not answer in time is ignored.
2. It starts with one data connection. It adds another while the measured speed still grows by at least 10 percent, up to 8.
3. Reading, hashing and sending overlap, and so do receiving, checking and writing. Every connection holds at most 4 blocks in memory on each side.
4. A speed limit counts for all connections of the device together.

## 7. Receiving safely

- Nothing is written before the offer is accepted.
- Data goes to a hidden file `.<transfer>-<file>.bspart` next to the final place. The hash of every block is checked before it counts as received. When all blocks are there, the file gets its real name.
- An existing file is never overwritten. The new one becomes `name (2).ext`. The same goes for a folder at the top of the offer.
- Files are marked as coming from another computer (`Zone.Identifier` on Windows, `com.apple.quarantine` on macOS) and are never opened automatically.

**File names.** An offer is refused if one path is empty or absolute, contains `..`, `.`, an empty part, a backslash, a colon or a zero byte, has more than 64 folders or more than 4,096 bytes. A sender replaces backslashes and colons in its own names with `_` first. The receiver then changes what its system cannot store:

- control characters and `< > " | ? *` become `_`
- spaces and dots at the end become `_`
- reserved Windows names such as `CON` or `nul.txt` get a `_` after the name
- characters that change the writing direction become visible, such as `[U+202E]`
- parts that are too long are shortened in the middle, so the extension stays
- letters with a separate accent become one character (Unicode NFC), so a name from a Mac looks the same to a search on Windows

The same rules apply to the names inside a zip that BulkShare creates.

This happens on every system, so a folder can be moved to another one later.

## 8. Interruption and resume

- The transfer ID is a hash of the receiver's ID and the list of files with sizes and times. Sending the same files again gives the same ID, so an interrupted transfer continues even after the sender was restarted. A changed file gives another ID and starts fresh.
- If a connection is lost, the sender connects again after 1, 2, 4 and then every 8 seconds, for 10 minutes without progress. It repeats the same offer. The receiver recognises the ID, the device and the identical list, does not ask again, and answers `accept` with a new token and `have`.
- `have` lists the stored blocks: `[[file, [[from, to], ...]], ...]`, with the end not included. The sender sends only the rest.
- The receiver writes down every stored block with its hash. After a restart it checks these blocks on the disk again before it reports them.
- A zip that is created while sending starts again from the beginning, because its bytes cannot be repeated from the middle.
- Unfinished data is deleted after 24 hours or on `cancel`. Files that were already complete stay.

If a file changes while it is being sent, the sender reports it with `skip`, and only this file fails.

## 9. Several receivers and text

Several receivers are separate transfers that run at the same time. `text` is shown to the person and never opened, run or copied automatically. Blocked devices get `declined`. A device can send 10 texts per minute, and all devices together 30. More are answered with `busy`.

## 10. What a stranger on the network can do

They can see that a BulkShare device exists, its short ID and its system. They can connect, read the name and make an offer, which the owner sees as coming from a new device. They cannot read transfers between other devices, write anything without a yes, or pretend to be a known device.
