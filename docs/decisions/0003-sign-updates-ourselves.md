# 0003: BulkShare checks its own signature on updates

**Status:** accepted after experiment 5, built on 26 December 2026 for Windows

Velopack installed a foreign package once the update feed was replaced. It only compares checksums that come from the same feed.

**Decision:** every release carries a signature made with an Ed25519 key. The public key is built into the app. The app checks the signature of the feed first, and the checksums in the feed then cover the packages.

## How an update works

1. Once a day, and when somebody asks, BulkShare reads `releases.win.json` and `releases.win.json.sig` from `https://github.com/Noted5/BulkShare/releases/latest/download`. GitHub leads that address to the newest finished release. Drafts, previews and builds of GitHub Actions are not there. The daily look can be switched off. It sends nothing about the computer.
2. A list without a valid signature is refused, and so is one without SHA-256 checksums, for another program, or with unusual file names.
3. If the version is newer, BulkShare says so. Nothing is loaded or installed until somebody presses "Update".
4. Velopack loads the package and compares size and checksum with the signed list.
5. The installer starts when no transfer is running. It waits until BulkShare has ended, swaps the files, and starts the new version.

An older version is never installed, even if it is signed. Small steps between versions (deltas) are off, because Velopack does not compare the result with a checksum.

Only a copy from the installer (`BulkShare-win-Setup.exe`) can update itself. One from `install.ps1` says that it cannot.

## Making a release

| Once | `packaging/new-update-key.ps1` makes the key. The public half is `assets/update-key.txt` |
| --- | --- |
| Every time | Raise the version in `Cargo.toml`, then run `packaging/windows/release.ps1`. It builds, packs, signs, and names the four files to upload |

As long as `assets/update-key.txt` is empty, no copy looks for updates.

## Version of Velopack

The library is the preview 1.3.39, pinned exactly. The last finished one, 1.2.161, needs an old zip library with several known weaknesses. The packing tool `vpk` is 1.2.161, and both work together. Change to the next finished version as soon as there is one.

## Consequences

- The secret key stays with the owner, with an offline copy. If it is lost, installed apps cannot update by themselves any more. If it is stolen, somebody could send software to everybody. Later it can become a secret of GitHub Actions, when releases are built there (M8).
- The repository, or at least its releases, must be public. GitHub shows nothing of a private one to an app without a login.
- This works without paid certificates and on every platform.
