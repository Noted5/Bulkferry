# 0030: Shared rooms

**Status:** decided while building F25 for version 1.2

In a room, several people add and load files together. The owner of the project chose the rules:

| Question | Answer |
| --- | --- |
| Who can look and download? | Everybody with the link, and with the password if there is one |
| Who can add files? | The maker of the room chooses: everybody with the link, or only people with an account on the server |
| Who can delete files? | Everybody their own, and the maker of the room all of them |
| Do guests need a name? | Only for adding files |
| When does it end? | Like a link, 7 days at first. Then all files are deleted |

## Every contribution is an ordinary upload

What somebody adds at once is a share, like behind every link, but it belongs to a room. So parts, going on after a break, limits, the virus scan, other disks and S3 work without a second way.

It has no link of its own. If it had one, it would be a way around the password and the end of the room. So these shares cannot be found by their address, are not in the list of links, and everything that would give them a new door is refused (`in_room`).

## The browser is the person

Guests have no account. With the first files, their browser gets a random cookie, and the server keeps only its fingerprint. It is the only proof that somebody may delete a file. It lasts for 400 days, and a lost one cannot be replaced. Then the maker of the room can still delete the file.

A name alone proves nothing. Therefore people with an account have a mark next to theirs.

## Live news in two sizes

All pages in a room keep a connection open. The whole list goes out only when it has changed. While somebody uploads, only the progress goes out, about once in a second. So a room with thousands of files does not send its list to everybody all the time. Where live news are blocked, the page asks by itself.

## Deleted is deleted

Links can be brought back for 24 hours. Files in a room cannot, because they belong to somebody else than the maker of the room. Both places where files are deleted ask first.

## Not chosen

- **End-to-end encryption in rooms:** everybody would need the same key, and the server could not make previews or scan for viruses. It can come later if people ask for it.
- **Folders, comments and chat:** not part of the proposal.
- **The same files only once:** a file that is already in another link is stored again. Otherwise the answer would tell guests which files the server knows.
