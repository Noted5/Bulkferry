# 0003: Bulkferry checks its own signature on updates

**Status:** accepted after experiment 5, built on 26 December 2026 for Windows, and on 28 December 2026 for Linux and macOS

Velopack installed a foreign package once the update feed was replaced. It only compares checksums that come from the same feed.

**Decision:** every release carries a signature made with an Ed25519 key. The public key is built into the app. The app checks the signature of the feed first, and the checksums in the feed then cover the packages.

## How an update works on Windows

1. Once a day, and when somebody asks, Bulkferry reads `releases.win.json` and `releases.win.json.sig` from `https://github.com/Noted5/Bulkferry/releases/latest/download`. GitHub leads that address to the newest finished release. Drafts, previews and builds of GitHub Actions are not there. The daily look can be switched off. It sends nothing about the computer.
2. A list without a valid signature is refused, and so is one without SHA-256 checksums, for another program, or with unusual file names.
3. If the version is newer, Bulkferry says so. Nothing is loaded or installed until somebody presses "Update".
4. Velopack loads the package and compares size and checksum with the signed list.
5. The installer starts when no transfer is running. It waits until Bulkferry has ended, swaps the files, and starts the new version.

An older version is never installed, even if it is signed. Small steps between versions (deltas) are off, because Velopack does not compare the result with a checksum.

Only a copy from the installer (`Bulkferry-win-Setup.exe`) can update itself. One from `install.ps1` says that it cannot.

## Linux and macOS

Velopack is not used there. On macOS its documentation asks for a paid certificate, and on Linux it knows only the AppImage. Bulkferry does the few steps itself, in `crates/bf-agent/src/update.rs`:

1. It reads `SHA256SUMS` and its signature from the same address. The version is part of every file name, so nobody can pass off an old file as a new one.
2. While loading, it computes the checksum. A file that does not fit is deleted.
3. The new version takes the place of the old one:

| Copy | How |
| --- | --- |
| AppImage | The new file is written next to the old one and then takes its name |
| .deb | `pkexec apt-get install`, so the system asks for the password of an administrator |
| macOS | The app is copied out of the disk image, its own signature is checked, and it takes the place of the old one |

If a step fails, the old version stays. An app that was opened straight from the disk image cannot update itself, and says so.

## Making a release

See [Make a release](../releasing.md). As long as `assets/update-key.txt` is empty, no copy looks for updates.

## Version of Velopack

The library is the preview 1.3.39, pinned exactly. The last finished one, 1.2.161, needs an old zip library with several known weaknesses. The packing tool `vpk` is 1.2.161, and both work together. Change to the next finished version as soon as there is one.

## Consequences

- The secret key stays with the owner, with an offline copy. GitHub holds one too, and every single use needs the permission of the owner. If it is lost, installed apps cannot update by themselves any more. If it is stolen, somebody could send software to everybody.
- The repository, or at least its releases, must be public. GitHub shows nothing of a private one to an app without a login.
- This works without paid certificates and on every platform.
