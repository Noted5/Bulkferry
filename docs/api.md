# The API of BulkShare Server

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

**After a break,** `GET /shares/{id}/details` lists the files, and `GET /uploads/{file}` the stored parts with their hashes. Send what is missing. An upload without any activity is removed after 24 hours.

## A small file in one request

`POST /files?name=photo.jpg` with the bytes as the body, for ShareX and scripts. The answer holds `url`, the link, and `manage`, the page where the owner can withdraw it. `lifetime` in the address is optional. It cannot go on after a break, so use the steps above for large files.

## Links

| Call | Answer |
| --- | --- |
| `GET /shares/{last part of the link}` | What visitors see. `status` is `locked`, `uploading`, `stalled` or `ready` |
| `GET /shares/{…}/events` | The same as Server-Sent Events: `share` with every change, then `over` if the link ends. With more than 100 files, only the first and the last event list them. A comment every 20 seconds keeps the connection open. Where such events do not get through, ask the call above every few seconds |
| `POST /shares/{…}/unlock` | Takes the password and sets a cookie for this link |
| `GET /s/{…}/file/{id}` | One file, without `/api/v1` |
| `GET /s/{…}/zip` | All files. The size is known from the start, and a download can go on in the middle |

A link that is over answers 410 with the code `expired`, `revoked`, `failed` or `files_gone`. An unknown one answers 404.

## Changing a link

`PATCH /shares/{id}` changes texts, password, lifetime and options. For files:

1. `POST /shares/{id}/files` reserves room for more files and returns a new upload token.
2. Send their parts as above, then `POST /shares/{id}/complete`. Until then, visitors see the old state.
3. A new file with the name of an old one replaces it. The old one becomes a version that `POST /shares/{id}/files/{file}/restore` brings back.

`DELETE /shares/{id}` can be undone for 24 hours with `POST /shares/{id}/restore`. With `?now=true` it cannot.

## Receiving files

`POST /requests` makes a link where others send files. They use `POST /requests/{last part of the link}/shares` instead of `POST /shares`, and get an upload token but no link. What they send appears in `GET /shares` of the owner with `received_files`.

## Computers

**Connecting:** a signed-in person gets a code from `POST /devices/codes`. The app sends it to `POST /device/pair` with a name and `os`, and gets its key.

**News:** `POST /device/wait` with `name`, `receiving` and the `version` of the last answer as `seen`. The server answers when something is new, or after 50 seconds without `server` and `offers`. `receiving: false` means that nobody can send files to it.

**Before sending a key to an `http://` address,** ask `GET /device/hello?id=…&nonce=…`. `proof` must be the BLAKE3 hash of `BulkShare hello 1`, the host with port and the nonce, one per line, keyed with the BLAKE3 hash of the key. Only the right server can answer that.

**Files from the website to a computer:**

1. `POST /shares` with `device`. There is no link. `offer` in `GET /shares/{id}/details` says how it goes on: `waiting`, `accepted`, `declined`, `expired`, `taken` or `failed`.
2. The computer sees the offer in its news and answers with `POST /device/offers/{id}`: `accept`, `decline`, `expire` or `fail`. With `files` it takes only some of them. Before `accept`, parts are refused with `not_accepted`.
3. The sender uploads as usual. With `ready` in the news, the computer loads `GET /device/offers/{id}/files/{file}/pieces/{n}`, 8 MiB each, with the hash in `Part-Hash`.
4. `POST /device/offers/{id}/taken` deletes the files on the server.

## Previews

- `PUT /uploads/{file}/thumb` takes a small picture that the sender made. The server never opens pictures itself.
- `GET /s/{…}/view/{id}` shows a file in the page. `view` in the list of files says how: `image`, `video`, `audio`, `pdf` or `text`. HTML and SVG come as plain text.

## Messages to a program of your own

A webhook gets a `POST` with JSON. The token, if there is one, comes as `Authorization: Bearer …`. Answer with any status from 200 to 299. With 408, 429 and 500 or higher, the server tries again for one day, and it respects `Retry-After`.

```json
{ "event": "health", "title": "The disk is almost full", "text": "There is room for 8.1 GB more. …", "server": "BulkShare", "time": 1798329600000 }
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
