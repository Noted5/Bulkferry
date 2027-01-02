# The API of Bulkferry Server

Every call starts with `/api/v1` and speaks JSON. [`openapi.yaml`](openapi.yaml) lists all of them. Times are milliseconds since 1970, durations are milliseconds, sizes are bytes.

## Who is asking

| | How | For |
| --- | --- | --- |
| Session | Cookie from `POST /session`. Changing calls also need the `Origin` header, which browsers send by themselves | The website |
| API key | `Authorization: Bearer bsk_…` with the rights `upload`, `read` or `manage` | Scripts. A key never has admin rights |
| Computer | `Authorization: Bearer bsd_…` from `POST /device/pair` | The app. Like its account for links, but never an admin |
| Upload token | `Authorization: Bearer bsu_…` from `POST /shares` | This one upload, also after a restart of the app |

## How an upload works

1. **Reserve.** `POST /shares` with the names and sizes of the files. The answer holds the link, which works from now on and shows the progress. The server has reserved the space.
   ```json
   { "files": [{ "path": "Trip/photo.jpg", "size": 5242880 }], "title": "Trip", "password": "optional", "lifetime": 604800000 }
   ```
2. **Send parts.** `PUT /uploads/{file}/parts/{n}` with the plain bytes and the header `Part-Hash`, the BLAKE3 hash of the part in hex.
   - Part `n` starts at `n` MiB. Every part except the last is a whole number of MiB, and none is larger than 90 MiB.
   - Parts can have different sizes, come in any order and at the same time. Aim for 5 to 20 seconds per part, with 3 to 6 at once.
   - An answer of 200 means that the part is safe on the disk. Sending it again does no harm.
   - A second try for the same place stops the first one.
3. **Complete.** `POST /shares/{id}/complete` checks that nothing is missing. Now the files can be downloaded, and the lifetime starts.

An empty file has no parts.

**A file that is here already** need not be sent. If a file in the answer to step 1 has `known`, the account has another one of the same size. Then send the BLAKE3 hash of the whole file to `POST /uploads/{file}/same`. With `same`, the file is complete. With `pending`, the server still compares, so ask again. Otherwise send the parts as usual.

**After a break,** `GET /shares/{id}/details` lists the files, and `GET /uploads/{file}` the stored parts with their hashes. Send what is missing. An upload without any activity is removed after 24 hours.

## A small file in one request

`POST /files?name=photo.jpg` with the bytes as the body, for ShareX and scripts. The answer holds `url`, the link, and `manage`, the page where the owner can withdraw it. `lifetime` in the address is optional. It cannot go on after a break, so use the steps above for large files.

## Links

| Call | Answer |
| --- | --- |
| `GET /shares/{last part of the link}` | What visitors see. `status` is `uploading`, `stalled` or `ready`. Somebody who may not see it yet gets `locked`, `users_only`, `not_for_you`, or `closed` with `opens_in`, the milliseconds until it opens |
| `GET /shares/{…}/events` | The same as Server-Sent Events: `share` with every change, then `over` if the link ends. With more than 100 files, only the first and the last event list them. A comment every 20 seconds keeps the connection open. Where such events do not get through, ask the call above every few seconds |
| `POST /shares/{…}/unlock` | Takes the password and sets a cookie for this link |
| `GET /s/{…}/file/{id}` | One file, without `/api/v1` |
| `GET /s/{…}/zip` | All files. The size is known from the start, and a download can go on in the middle |

A link that is over answers 410 with the code `expired`, `revoked`, `failed` or `files_gone`. An unknown one answers 404.

**Who and when:** `audience` is `anyone`, `users` for everybody with an account, or `some` together with `guests`, a list of names. `opens` is the time from which on visitors see the files. The lifetime counts from then. The owner sees everything at any time. Everybody else gets 401 `users_only`, 403 `not_for_you` or 403 `not_open` for files, pictures and events.

## Pages with several links

`POST /collections` with a `title` and `links`, the IDs of own links in their order. `GET /collections/{last part of the link}` is what visitors see. A link that asks for a password, an account or some patience has `closed` with the reason, and nothing about its files. Links that are over disappear by themselves.

## Changing a link

`PATCH /shares/{id}` changes texts, password, lifetime and options. For files:

1. `POST /shares/{id}/files` reserves room for more files and returns a new upload token.
2. Send their parts as above, then `POST /shares/{id}/complete`. Until then, visitors see the old state. Files that still miss parts do not appear and stay in `adding`, where they can be finished later. Only if none is whole, the answer is `incomplete`.
3. A new file with the name of an old one replaces it. The old one becomes a version that `POST /shares/{id}/files/{file}/restore` brings back.

`DELETE /shares/{id}` can be undone for 24 hours with `POST /shares/{id}/restore`. With `?now=true` it cannot.

## Receiving files

`POST /requests` makes a link where others send files. They use `POST /requests/{last part of the link}/shares` instead of `POST /shares`, and get an upload token but no link. What they send appears in `GET /shares` of the owner with `received_files`.

## Shared rooms

In a room, several people add files, and everybody sees and loads all of them. `POST /rooms` makes one. All calls below `/rooms/{id}` use the last part of its link, and only `PATCH` and `DELETE` use the `id` of the room.

- `POST /rooms/{id}/shares` reserves an upload, like `POST /shares`. Without an account, it needs a name in `sender`, and sets a cookie. Whoever sends this cookie again can delete these files with `DELETE /rooms/{id}/files/{file}`. Send the parts and call `complete` as usual. The files appear for everybody when all of them are there.
- `GET /rooms/{id}` shows what is in it, and `GET /rooms/{id}/events` every change. The files are at `/room/{id}/file/{file}`, and all of them at `/room/{id}/zip`.
- An upload into a room is a share without a link of its own. Calls that need one, such as `look` or `PATCH`, answer `in_room`.

## Computers

**Encrypted links:** `POST /shares` with `sealed` makes a link that the server cannot read. The files are then called `1`, `2`, `3`, and `title` and `message` stay empty. [Encrypted links](encrypted-links.md) describes the format. Downloads with `?quiet=true` are not counted, for the second and later files of a zip.

**Email:** `POST /shares/{id}/mail` with `to` and `message` sends a link to up to 20 people. It needs a session, because a stolen key must not be good for spam. `GET` on the same address says what became of each one. `mail` in `GET /session` says whether the server can send emails at all.

**Connecting:** a signed-in person gets a code from `POST /devices/codes`. The app sends it to `POST /device/pair` with a name and `os`, and gets its key.

**News:** `POST /device/wait` with `name`, `receiving` and the `version` of the last answer as `seen`. The server answers when something is new, or after 50 seconds without `server` and `offers`. `receiving: false` means that nobody can send files to it.

**Before sending a key to an `http://` address,** ask `GET /device/hello?id=…&nonce=…`. `proof` must be the BLAKE3 hash of `Bulkferry hello 1`, the host with port and the nonce, one per line, keyed with the BLAKE3 hash of the key. Only the right server can answer that.

**Files from the website to a computer:**

1. `POST /shares` with `device`. There is no link. `offer` in `GET /shares/{id}/details` says how it goes on: `waiting`, `accepted`, `declined`, `expired`, `taken` or `failed`.
2. The computer sees the offer in its news and answers with `POST /device/offers/{id}`: `accept`, `decline`, `expire` or `fail`. With `files` it takes only some of them. Before `accept`, parts are refused with `not_accepted`.
3. The sender uploads as usual. With `ready` in the news, the computer loads `GET /device/offers/{id}/files/{file}/pieces/{n}`, 8 MiB each, with the hash in `Part-Hash`.
4. `POST /device/offers/{id}/taken` deletes the files on the server.

**Files from others straight to a computer:** the computer makes a link with `POST /requests` and `"to_me": true`. Whatever comes through it appears in its news as an offer with `expected: true`, as soon as everything is there. Nobody has to accept it, but the computer should check that it really made a link with this title. The computer loads the pieces and calls `taken`. After that, the server keeps the files for one more day. While the computer is off, they wait. With `decline` or `fail` they stay on the server like other received files.

**Downloads:** `downloads` in the news has the last 20 times that somebody else downloaded from links of the account, the newest first. Several downloads from one link within ten minutes count as one. `id` only grows, so remember the largest one.

## Previews

- `PUT /uploads/{file}/thumb` takes a small picture that the sender made. The server never opens pictures itself.
- `GET /s/{…}/view/{id}` shows a file in the page. `view` in the list of files says how: `image`, `heic`, `video`, `audio`, `pdf`, `ai` or `text`. HTML and SVG come as plain text. `raw` and `psd` are files of cameras and Photoshop: the page reads the finished picture out of them, and the server hands them out as they are.

## Messages to a program of your own

A webhook gets a `POST` with JSON. The token, if there is one, comes as `Authorization: Bearer …`. Answer with any status from 200 to 299. With 408, 429 and 500 or higher, the server tries again for one day, and it respects `Retry-After`.

```json
{ "event": "health", "title": "The disk is almost full", "text": "There is room for 8.1 GB more. …", "server": "Bulkferry", "time": 1798329600000 }
```

Telegram and the other services get the same words. `event` is `link`, `received`, `health`, `update` or `test`.

## Errors

```json
{ "error": { "code": "disk_full", "message": "The server has room for 1.2 GB more", "limit": 1200000000 } }
```

`message` is a sentence for people, `code` is for programs. Common ones:

| Status | Code | What to do |
| --- | --- | --- |
| 401 | `sign_in` | Sign in |
| 401 | `second_step` | Send the code of the authenticator app or a recovery code as well, or use a passkey |
| 401 | `locked` | The link needs its password |
| 401 | `bad_device` | The computer was removed. Connect it again |
| 403 | `confirm` | Ask for the password again with `POST /session/confirm`, then repeat |
| 403 | `https_needed` | Passwords from the internet need the `https://` address |
| 409 | `device_away`, `device_busy` | The computer is not there, takes no files, or has too many offers |
| 409 | `incomplete` | `files` names the files that miss parts |
| 409 | `overlaps` | Ask which parts are stored |
| 413 | `too_large`, `storage_full` | `limit` holds the limit |
| 422 | `damaged` | Send the part again |
| 429 | `too_many` | Wait `wait_seconds` |
| 507 | `disk_full` | `limit` holds the space that is left |
