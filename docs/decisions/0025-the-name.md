# 0025: Bulkferry, and what keeps the old name

**Status:** decided by the owner on 28 December 2026

## Why

A paid service for sharing files has the name BulkShare. People would mix the two up, and a search for the name does not lead to this project. Changing it is easiest before anybody uses it.

Bulkferry was free as a web address, on GitHub and in the lists of packages. A ferry carries big loads to the other side.

## What changed

Everything that people see, and also what programs use: file names, settings such as `BULKFERRY_DATA`, the service in the local network, the names in the protocols, and the parts of the source code (`bf-` instead of `bs-`). BulkShare 1.0.0 and Bulkferry do not talk to each other. Carrying both names through every protocol would cost more than installing the app again on the few computers that have it.

The right-click entry of Windows has a new identifier. So removing BulkShare does not take the entry of Bulkferry with it.

## What keeps the old name

| Where | Why |
| --- | --- |
| The text that makes the keys of [encrypted links](../encrypted-links.md) | With another text, no older link could be opened |
| The place in the browser for the secrets of these links | Nobody else has them |
| The first line of a backup | Older backups can still be restored |

The database of the server has a new name. The server takes over the file of 1.0.0 when it starts.
