# 0016: Several disks, users, the look, and a review

**Status:** decided after further wishes of the owner

## Where files go

- **Whoever starts the server gives it the disks, and the website chooses between them.** A container sees only the folders that it was given, so a website that asks for any path would mostly offer mistakes. A path typed there could also lead into the data of the server.
- **Every file remembers its disk and folder.** Changing the settings moves nothing, so no link breaks and nothing is copied for hours. A copy of a link stays on the disk of the original, because only there both can share the room.
- **On the disk, files keep names made of random letters,** in a folder for each link. The real names are in the database. So two files never get in each other's way, and nobody who sees the folder learns what is in a link. The price: the folder is not meant for looking around in it.
- **Folders on one disk share its room.** On Linux, the number and the size of the disk tell whether two folders lie on the same one.
- **If a disk is gone,** its files say so, everything else works, new files go to the first disk, and nothing is deleted from the list.

## Users

- Only admins see the page, and the server checks that for every question, not the website.
- "Last here" is written at most every 15 minutes, so reading a page does not write to the disk each time.
- Adding an account directly is for somebody who sits next to the admin. The invitation stays the better way, because then nobody else ever knows the password.
- "Sign out" ends sessions in browsers. Computers with the app stay connected, and their owner can remove them.

## Look

- **The colour picker is our own,** a field, a bar and a text field. All three work with a mouse, a finger and the keyboard.
- **The tones are calculated from the chosen colour** before the first picture of the page. If it would be too close to the page, it gets darker or lighter until text on it can be read. Tests look at white, black, yellow, grey and blue in both themes.
- **The logo** hides where it would lie on the page. The browser reports when both meet, so nothing is calculated while scrolling.
- Whoever asks the system for less movement gets one background per visit, whatever the admin chose.

## Review of the server and the app

Most code of the server was read again, except the zip writer, the update notice and part of the health checks and messages. In the app, it was the background program and most of what talks to the network, to other programs and to the server, but not the window. What was found and fixed stands in the [changelog](../../CHANGELOG.md).

| Upload of 20,000 files | Before | After |
| --- | --- | --- |
| Processor with 5 people watching | 209 % of a core | 52 % of a core |
| Of that, the upload alone | not measured | 49 % |

Known, and left as they are:

- Somebody with many addresses can slow down password sign-ins for one name, 100 tries in 15 minutes. That is the price of slowing down guessing. Passkeys go on working.
- Whoever types a name on the sign-in page can see whether it has a passkey. Old security keys need that.
- `chrono`, which comes with another library, has no maintainer any more. No hole is known in it.
