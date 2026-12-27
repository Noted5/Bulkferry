# 0018: The same file only once, moving files, and S3

**Status:** decided with the third round of ideas

## The same file only once

- **Whoever sends a file is told only about their own files.** If the server said "I have this already" about files of others, anybody could find out who has what. So an upload is skipped only if the same account has the file in a link that works. The same is true for links for receiving: a stranger learns nothing.
- **Files of different people still share their room.** The server finds that out by itself after the upload, and nobody sees it.
- **Nothing is compared without a reason.** Only files of the same size can be the same, so only those are read. Files below 1 MiB are sent faster than compared.
- The server trusts only its own hash of what it has stored, never one that somebody sends about their own file.
- On a disk, both files are two names for the same data. Deleting one leaves the other. A disk that knows no second names keeps both, as before.
- The limit for the storage of a person counts every link in full. Otherwise, somebody else who deletes a file would push others over their limit.

## Moving files

- **Copy, change the record, delete the original.** At every moment there is a whole file. What may have to be deleted is written down first, so a crash at any point leaves neither a gap nor a rest.
- **Every copy is compared** with the checksum from the upload. If a file has changed on its disk, it stays where it is, and the server says so.
- A download that runs meanwhile goes on. If a file is gone from its old place, the server looks up the new one.
- Choosing another place in the settings moves nothing. An admin starts it with a button and can stop it.

## S3

- **Uploads arrive on the first disk and go to the storage when they are complete.** Parts of an upload have any size and come in any order, which S3 does not take. The link works from the first moment, and a broken storage never stops an upload. The price: the disk needs room for what is on its way.
- **Downloads go through the server.** So passwords, times and people count as everywhere, and nobody sees the address of the storage. The price: they use the connection of the server twice.
- **Less than 400 lines of our own instead of a library.** The program needs seven kinds of requests. The signature is checked with the examples from the documentation of Amazon.
- Every request carries a checksum of its content, so the storage refuses what was damaged on the way.
- The secret key is encrypted in the database and never shown again. Plain `http://` works only in the home network.
- Small preview pictures stay on the disk, because a page with many of them has to be fast.
- Several files with the same content share one object. It goes together with the last file that uses it.
- **The files are not encrypted there.** Whoever runs the storage can read them. Only [encrypted links](0021-encrypted-links.md) are safe from that.
