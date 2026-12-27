# 0017: Who opens a link and when, collections, and a backup every night

**Status:** decided with the third round of ideas

## Who and when

- **One check for every door.** The page, single files, the zip, previews, small pictures and live events all ask the same function: may this account open it, was the password entered, is it time already. A new way to a file cannot forget one of them.
- **The order is account, password, time.** So nobody learns the title or the opening time of a link that is not for them.
- **The owner sees everything at any time,** to check that all is right. A password counts for them too, as before.
- **The lifetime counts from the opening.** Otherwise a link for next month would be over before it opens. If the server has a longest lifetime, the opening cannot be further away than that, or it would be a way around the limit.
- **The countdown counts what the server says is left.** The clock of a visitor may be wrong.
- **Names of accounts are typed,** not chosen from a list. A list would show every member the names of all others.
- After signing in, people come back to the link. The address waits in the storage of the tab and may only be a link of this server, so it cannot lead anywhere else.

## The look of one link

- An accent and one picture. Title and message were there already. The picture lies next to the database and goes together with the link. A backup does not contain it, like the pictures of the server.
- The accent is part of the page from the first moment, so nothing changes its colour while loading.

## Collections

- A collection only points to links. Every link keeps its own password, people and times, so adding one never opens it further. The page shows the title of a protected link, because the owner put it there, and nothing about its files.
- Only links of the owner fit in. An admin can help with a collection, but cannot add links of others.

## Cleaning up

- Links go like any withdrawn link and can come back for a day. The room is free after that. A switch deletes them at once, for a disk that is full now.

## A backup every night

- **The passphrase is stored nowhere.** The server keeps only the key that was made from it, encrypted with its own key. Whoever restores a backup needs the passphrase.
- **Switching it on makes the first backup at once,** so that a wrong disk shows now and not when somebody needs a backup.
- Each backup is read again and opened before the oldest one goes. The server deletes only files with its own kind of name.
- It starts after three o'clock at night, or as soon as the server is on. The line `TZ` in `.env` says in which time zone. Without it, that is UTC. If it fails, it tries again every hour and says so, like with a full disk.

## Signed-in browsers

- The server remembers "Firefox on Windows" and not the whole description that a browser sends, and no address.
