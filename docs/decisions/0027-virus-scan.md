# 0027: Virus scan

**Status:** decided while building F17 for version 1.1

An admin can let ClamAV check every upload. It is off by default, because ClamAV needs far more memory than Bulkferry itself.

## A second container that sleeps

ClamAV runs in its own container, the official image without definitions. The compose files start it together with the server, but it only runs a few lines of shell that wait. When the switch on the website is on, they load the definitions and start the scanner. When it is off, they stop it.

- **The sign is a file.** Both containers share one small folder. The server puts the file `on` there, and the other side writes down what it is doing. Nobody gets access to the Docker socket, which would hand over the whole computer.
- The container has no access to uploads, settings or keys, and publishes no port. The server sends it the content of a file over the network between the two containers, and gets back "clean" or the name of a virus.
- Definitions lie in a volume of their own, so they are loaded only once and then renewed every few hours, and only while the switch is on.
- `BULKFERRY_SCANNER` can also be the address of any other ClamAV, such as the one from the Apps of Unraid. Then nothing sleeps, and Bulkferry only uses it.

## A file waits, not the whole server

A new file is stored as always. The link exists at once, but the file cannot be loaded, previewed or sent on until it was checked. Visitors see that, and the page goes on by itself. "Download all" waits until everything in the link was checked, because a zip with missing files would look complete.

| Result | What happens |
| --- | --- |
| Clean | It can be loaded |
| A virus | Nobody can load it. The owner sees why, the admins get a message, and it is in the log. After the first one, more messages for the same account wait a quarter of an hour, because a stranger can send thousands of infected files at once. An admin can let it go, for example after a false alarm |
| Too large | ClamAV cannot check files over 2 GB. They go through, and the link of the owner says so. Holding them for ever would make large links impossible |
| The scanner has a problem | The admin chooses: files wait (default), or they go through and are checked later |

Files with the same content share the result, as they share their room on the disk.

**Encrypted links cannot be checked.** Nobody but the visitor can read them, which is their purpose. The settings say so, and an admin can forbid such links.

Files that were there before the switch was turned on stay available. The admin can have them checked in the background.

## Not done

- No scan in the desktop app. Windows and macOS check downloads themselves, and Bulkferry marks files from others for that.
- No other scanner. ClamAV is the only one that is free and runs everywhere.
- No library for ClamAV. Its protocol is one word and the bytes of the file.
