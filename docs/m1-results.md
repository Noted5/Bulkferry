# M1: local transfer engine, results

Measured on 25 December 2026 with `bs-cli` (release build). It ran on one Windows 11 PC, in Linux containers on it, and between this PC and a MacBook Pro over Wi-Fi.

## Speed

The real network could not be used, so two Linux network spaces were connected with a virtual cable that is limited with `tc`. `iperf3` ran on the same cable just before.

| Cable | `iperf3` | BulkShare | Share | Target |
| --- | --- | --- | --- | --- |
| 1 Gbit/s, 700 MB | 119.8 MB/s | 119.5 MB/s | 99% | 90% |
| 2.5 Gbit/s, 1 GB | 299 MB/s | 298 MB/s | 99% | 90% |
| 10 Gbit/s, 1.5 GB, files in memory | 1.2 GB/s | 1.1 GB/s | about 92% | 70% |

| Test | Result | Target |
| --- | --- | --- |
| 10,000 files of 10 KB, 1 Gbit/s cable, Linux, files in memory | 0.8 s | 60 s |
| 10,000 files of 10 KB, Windows to itself, on the SSD | 18 s | 60 s |
| 2 GB, Windows to itself, both sides on one SSD | 750 to 810 MB/s | |
| 6 GB, Windows to itself, both sides on one SSD | 1.1 GB/s | |
| Private memory during these 6 GB | 11 MB on each side | flat, under 150 MB |
| Private memory for 10,000 files | 27 MB sender, 11 MB receiver | under 150 MB |

A virtual cable has no lost packets and no Wi-Fi, so real numbers can be lower. The memory target speaks of 100 GB. The PC did not have the space for that, and the longest run was 6 GB.

## Behaviour

| What | How it was checked |
| --- | --- |
| Discover | Two Linux containers found each other, and a transfer by device ID worked |
| Offer, accept, decline, accept some files, text, several receivers, trusted, blocked | Automatic tests, and by hand between two programs on Windows |
| Resume | A cut connection at seven places, a restart of both sides with a damaged block, and a killed sender. The content was identical every time |
| Cancel | From both sides. No unfinished file or folder stayed |
| Best path | With 200 Mbit/s and 1 Gbit/s to the same device it chose the fast one, although the slow one was entered |
| Unplugged cable | The transfer went on over the other connection after about 20 seconds |
| Hostile device | Dangerous paths, sizes that overflow, wrong and stolen tokens, damaged, doubled and misplaced blocks, too many offers, 80 silent connections |
| Fuzzing, one minute each | Messages 3.2 million, block headers 7.9 million, file names 1.1 million inputs. It found one harmless flaw in the shortening of names, which is fixed |
| Windows and Linux together | Both directions, with empty files, umlauts, Japanese names, `CON.txt` and `what?.txt` |
| macOS | Works in both directions with Windows, see below |

## PC and Mac

A Windows 11 PC on a 1 Gbit/s cable and a MacBook Pro (M1 Pro, macOS 27.3.1) on Wi-Fi 6. The Mac program was built on the PC and started over SSH. "Plain" is four bare TCP connections on the same network, measured before and after.

| Direction | Plain | BulkShare, 1 GB, two runs | Share | 10,000 files of 10 KB |
| --- | --- | --- | --- | --- |
| PC to Mac | 82 to 84 MB/s | 80 to 81 MB/s | about 96% | 2.2 s |
| Mac to PC | 64 to 65 MB/s | 60 to 62 MB/s | about 94% | 16.7 s |

These worked in both directions, and SHA-256 was the same on both sides wherever files were compared:

- Finding each other, accept all, accept one of several files, decline, zip and text.
- Cancel by the receiver. Cancel by the sender was tried on the Mac only. No unfinished file stayed.
- Resume after the sender was killed and started again. Killing the receiver was tried on the Mac only.
- Umlauts and empty files. Japanese names and empty folders were tried from the PC only, hidden files from the Mac only. `CON.txt` and `what?.txt` from the Mac arrive as `CON_.txt` and `what_.txt`.
- Received files carry the download mark of each system.

Small flaws it showed, not fixed yet:

- After a resume in a new `send`, the reported speed counts the part that was already there, for example 143 MB/s on a network that manages 84.
- A zip made on the Mac keeps names such as `what?.txt` and `CON.txt`, which Windows may refuse to unpack.
- Names that a Mac program stores with a separate accent (`u` and two dots) keep that form on Windows. They look right, but a search for the normal `ü` may miss them.

Still open: a speed test with a cable on the Mac, unplugging the network between PC and Mac, an Intel Mac, and macOS asking for access to the local network, which did not happen over SSH. The automatic tests were not started on this Mac.

## Repeat it with a PC and a Mac

Both need [Rust](https://rustup.rs) and this repository. The Mac also needs `xcode-select --install`. Use the same network, and allow the connection when the system asks.

1. Build it on both: `cargo build --release -p bs-cli`. The program is `target/release/bs-cli`.
2. Give both a name, for example `bs-cli settings --name Mac`.
3. On the Mac: `bs-cli receive`. On the PC: `bs-cli nearby`. The PC should list the Mac with its ID.
4. On the PC: `bs-cli send <some files> --to <ID>`. On the Mac, answer `y`, `n` or file numbers.
5. Cancel: Ctrl+C on the PC, or `c` and Enter on the Mac.
6. Resume: send something large, and unplug the network cable or close the PC window in the middle. Then plug it in again or send the same files again.
7. Speed: `iperf3 -s` on the Mac and `iperf3 -c <address of the Mac>` on the PC, then `bs-cli bench --to <ID> --size 5G --runs 3`. The Mac keeps the received test files in `Downloads/bulkshare-bench`, so delete them afterwards.
8. Small files: `bs-cli bench --to <ID> --files 10000 --size 10K`.
9. The same the other way round, with `receive` on the PC.
