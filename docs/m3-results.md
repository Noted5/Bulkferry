# Results of M3: the server core

Tested on 26 December 2026 with the real image in Docker Desktop on a Windows PC (12 threads, NVMe).

**Both goals are met.** A 10 GB upload survives a killed server, and an expired link disappears from the disk.

There is no website yet. Everything here works through the [API](api.md).

## The two goals

| Test | Result |
| --- | --- |
| 10 GB in parts of 64 MiB, 4 at once. The container was killed with `docker kill` after 52 and after 99 of 149 parts | All 10 GB arrived in 101 seconds, both breaks included. 8 tries were lost and sent again. Every byte was compared after downloading |
| Completing the 10 GB | 15 ms, because nothing is copied or read again |
| The download, stopped in the middle and continued | The same bytes |
| The zip of the 10 GB | Exact size known from the start. Python and the `tar` of Windows read it without an error |
| A link for one minute, on the arm64 image | Refused after 60.4 seconds, off the disk after 78.6 seconds. The target is 60 seconds after the end |

## Size and speed

| | Measured | Target |
| --- | --- | --- |
| Image, compressed | 3.9 MB for amd64 | 40 MB |
| Memory, idle | 2.3 MB, or 7.5 MB with the program file | 50 MB |
| Memory, highest during the 10 GB | 16.5 MB | No target |
| 10,000 small files: reserve, send, complete | 1.0 s, 19.2 s, 1.1 s | No target |
| Stopping | 0.6 s, exit code 0 | 10 s, then Docker kills it |

`docker stats` shows far more after large files. That is the file cache of Linux, which gives the memory back when somebody needs it.

## Checked by tests

39 automatic tests, 17 of them against a running server. They cover:

- **Uploads:** any order, damaged parts, overlaps, a changed file, lost and silent connections, a cancelled and an abandoned upload, a killed server.
- **Links:** passwords, expiry at once and after a restart, records without names, live progress, ranges, hostile file names.
- **Accounts:** setup code, invitations that work once, limits, the last admin, the shares of others, the reset of an admin login.
- **Second step:** authenticator codes and recovery codes that work once, and a passkey with a pretend device, also a copied one and one from another website.
- **Protection:** forged requests from other websites, forged addresses, limits against guessing, passwords without HTTPS from the internet, blocked addresses, files held back, API keys without the right.
- **Log:** no passwords, tokens, links or file names in it.
- **Backup:** encrypted, a wrong passphrase, a new server, a running server.

In the container: read-only, without extra rights, as user 1000 and as user 99 like on Unraid, a folder with wrong rights, the commands for reset, backup and restore.

## Different from the specification

- `CF-Connecting-IP` is not used, because visitors could fake it behind other proxies. See [decision 0011](decisions/0011-server-core.md).
- Only the first of the five compose files exists. The ones for the internet come with M5, where they can be tested.
- Pairing with PC apps comes with M5, like the rest of `/api/v1/device`.
- CI has no scan of the image. It contains one program and nothing else, and `cargo audit` and `cargo deny` check every library in it.

## Not tested

- A real arm64 computer. The arm64 image ran in an emulator.
- Unraid, a NAS, and Docker on a plain Linux computer.
- A real phone or security key as a passkey, and a real authenticator app. Both need the website or HTTPS.
- A real proxy in front of the server, and the relay.
- A power failure. The program was killed, but the computer kept running.
