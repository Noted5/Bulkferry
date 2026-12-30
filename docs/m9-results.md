# Results of M9

What is in version 1.1, and how it was tested.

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

### Tested on a real Mac

On 30 December 2026, with a test copy next to the installed app, over the network at home, against the command-line version of LocalSend on a Windows PC:

| What | Result |
| --- | --- |
| LocalSend finds the Mac and sends a text | 10 of 10 in a row, after the fix below |
| It sends a folder and an empty file, 200 MB | Arrived unchanged in 2 seconds |
| The Mac sends the same files, and as a zip | Arrived unchanged |
| The Mac cancels in the middle | No half file is left |
| The switch in the settings | Is there, and its text fits |

The test showed a mistake: Bulkferry ignored a device for 5 seconds after it had answered it. Somebody who closed LocalSend and opened it again did not find the computer. Now it is one second.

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
- The running app on Linux. Only the automatic tests run there.
- An older version of LocalSend, except with the phone of the automatic tests.

## Virus scan (F17)

ClamAV can check every upload before anybody can load it. The reasons are in [decision 0027](decisions/0027-virus-scan.md), and the [guide](setup-server.md#virus-scan) says how to use it.

### Tested with the real ClamAV

On 30 December 2026 with ClamAV 1.5.5 and the containers of `compose.yml`, in Docker on a Windows PC with 12 threads:

| What | Result |
| --- | --- |
| Memory while the scan is off | 2 MB |
| From the switch to the first check | 19 seconds, with loading the definitions. Later 11 seconds |
| Memory while it is on | 1.05 GB, and 1.10 GB with new definitions. Large files also fill the cache of the system, which it can take back |
| The usual test file for scanners, alone and inside a zip | Found. The download is refused |
| A clean text | Checked in less than 0.1 seconds |
| 400 MB | 13 to 25 seconds |
| 1.9 GB | Clean, after more than 90 seconds |
| 2.1 GB | Not checked, goes through at once |
| A file that comes while new definitions are loaded | Waits 21 seconds |
| The container is stopped | The website says so after 5 seconds, and new files wait. When it is back, they are checked by themselves |
| Only 700 MB of memory for the scanner | The website says that the memory is too small. New files wait, or go through after a minute |
| Another ClamAV that takes only 10 MB | Larger files count as too large and go through |

The test with too little memory showed a mistake: the scanner started again every 30 seconds, and each try reset the clock. So files never went through, and the health page would have said nothing. This is corrected and has a test.

### Automatic tests

Seven tests of the server and three in the browser use a stand-in for ClamAV. They cover waiting, live news for visitors, copies of the same file, files for a computer, a restart, a false alarm, trouble with the scanner, and the email to the owner of infected files.

### Not tested

- Unraid with a ClamAV from its Apps, a small computer such as a Raspberry Pi, and ARM.
- The four ways to the internet together with the scanner. Docker accepts their files.
- Files in the S3 storage. The scanner gets them in pieces from there.
- Encrypted links, which the scan leaves out.
- A whole night with new definitions every 3 hours. Loading them again by hand works.

## Review of everything (30 December 2026)

All libraries, container images, build tools and GitHub actions were compared with the public lists of security problems: [OSV](https://osv.dev), the advisories on GitHub, and `npm audit`. 704 Rust libraries and 151 npm packages have no known hole. One entry says that `chrono` is no longer maintained. It is only in the list of versions, and no program contains it. Caddy, frp, cloudflared, Tailscale, ClamAV and curl are at versions with all published fixes that matter here.

Then the code was read: the server, the network code, the shared background program, updates, the website and all files for Docker, the relay and GitHub. The code that only draws the windows was searched for risky calls, but not read line by line.

| Found | Who could use it | Now |
| --- | --- | --- |
| Every infected file sent an email to the owner and a message to the admins | Anybody with a link for receiving files, with thousands of small files | One in a quarter of an hour for each account. The log still has all of them |
| A computer that accepts files could answer with a list that repeats itself, and fill the memory of the sender | A device that somebody sends files to | Every file counts once |
| Offered files that nobody accepted took memory for their claimed size | A device whose offer is accepted in part | They take none |
| Long lists from LocalSend devices had no common limit | Anybody in the same network | Three at a time, as with Bulkferry devices |
| Two additions to a link at the same time could pass the largest size of a link | Somebody with an account | Checked again at the end |
| Codes for an own email address could go to anybody, 960 a day | Somebody with an account | 20 a day |
| Guessing the password again in an open session had only a limit for each address | Somebody with a stolen session | Also a limit for each account |
| A file was checked for viruses twice if the server found its twin meanwhile | Nobody, it only cost time | Once |

The virus scan and LocalSend were not in any version before 1.1. Everything else in the table was in 1.0.1.

One thing stays as it is: somebody who may upload can send up to 20,000 empty files with one link. They take no room that counts, but every one is a line in the database. The limits for new links slow this down.

## From 1.0.1 to 1.1

- **Server:** data of 1.0.1 was opened with 1.1, after 1.0.1 was killed in the middle. The session, links, a password, an API key, a connected computer, the settings and the content of a file were still there. A backup from 1.0.1 can be restored in 1.1. The other way round, 1.0.1 refuses the newer database and says so.
- **App:** 200 MB went from 1.0.1 to 1.1 and back, unchanged.
- **Updates:** the code for updates is the same as in 1.0.1, and was tested with that. The update to 1.1 itself can only be tried once it is published.
