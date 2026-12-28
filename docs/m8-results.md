# Results of milestone 8: release 1.0

Tested on 28 December 2026, before the first release. Nothing was published for these tests. A server on the test computer took the place of GitHub, and test copies had a key of their own.

## Installing like a new user

| System | Steps | Result |
| --- | --- | --- |
| Windows 10 22H2, fresh | `BulkShare-win-Setup.exe`, marked as loaded from the internet | The warning of Windows as in [the guide](install.md), then one question about the Windows App Runtime. The welcome page was there within 45 seconds after "Yes" |
| Clean Ubuntu 24.04 in a container | `apt install ./bulkshare_….deb` | Installs with everything it needs, and starts |
| The same | AppImage | Starts. A system without any desktop lacks `libwayland-client` and `libasound` |
| Clean Linux server | `compose.yml` in a folder, `docker compose up -d` | The website is there, the setup code works, and the first link opens for a visitor |
| Docker Desktop on Windows | The same | The website is there |

For the server, a registry with the name `ghcr.io` ran next to it, so the image was really loaded and not built.

**The rest of the server guide,** on the clean Linux server: own folders for the app and the files, folders with wrong rights (the log says what to do), a new image with `docker compose pull` (the data stays), and no connection to the registry (the error says so).

## Updates

From 0.1.0 to 0.1.1, both built for the test:

| Copy | Time from "Update" to the new version |
| --- | --- |
| Windows, installed | Under 15 seconds. The window opens again on the same page |
| macOS, in Applications | 3.3 seconds |
| .deb | 3.7 seconds, plus the password |
| AppImage | 0.7 seconds |

**Refused, and the old version stayed,** on Linux and macOS: a list that somebody changed, a file that somebody changed, and a list without a signature. On Linux also an update without the password. On Windows, automatic tests cover the list, and [M2](m2-results.md) tested the rest.

## Removing

| Copy | What stays |
| --- | --- |
| Windows | Nothing of the program after 9 seconds |
| AppImage, `--uninstall` | Nothing except the file itself |

The settings and received files always stay.

## The relay shows who it is

With real containers: the right certificate connects and a page opens through the relay. With the certificate of somebody else, the home server refuses the connection. Without `RELAY_CERT`, it works as before.

## Security review

- No library has a known weakness, checked with `cargo deny` and `npm audit`. All licences are allowed ones.
- The way of an update was read again from the address to the installed file, and so was the new code for Linux and macOS.
- **Repaired:** on Linux, BulkShare believed the variable `APPIMAGE`, which every program inherits from an AppImage that started it. An update would have replaced that other program.
- **Repaired:** the home server did not check who answers at the address of the relay.
- **Repaired:** a part for Windows 10 that was only half written would have counted as complete.
- All older versions in Git were searched for private values, keys and tokens. There are none.

## Automatic tests

| Where | Passed |
| --- | --- |
| Windows, all parts | 238 |
| macOS, all parts | 235 |
| Linux, the agent and its messages | 32 |
| Website of the server, in Chrome | 76 |
| Pages of the Linux window, in Chrome | 38 |

None failed, and the code check has no warnings.

## Not tested

- The steps on GitHub themselves: `release.yml` and `published.yml` were only checked for mistakes with `actionlint`. They run for the first time with the first tag.
- Loading from the real `ghcr.io` and from a real release.
- A copy on macOS that was loaded from the internet, with "Open Anyway".
- A real Intel Mac. The Intel part of the app was only started through the translation of Apple.
- The packages for Linux on ARM. They were not built yet.
- Unraid with the published image. The server runs there already, but built from the source code.
- Smart App Control of Windows 11.
