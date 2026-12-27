# Encrypted links

How files of an end-to-end encrypted link are written, for other programs and for anybody who wants to check it. The website does it in [`secret/format.ts`](../web/apps/server/src/secret/format.ts), the app in [`secret.rs`](../crates/bs-client/src/secret.rs). Both use the same sample in a test.

## The link

`https://share.example.com/s/<name>#<secret>`

The secret is 16 random bytes as base64url without `=`, so 22 characters. Browsers never send the part behind the `#` to a server.

## Keys

HKDF with SHA-256 makes every key out of the secret, without a salt. `info` is one of these texts, and the key is for AES-256-GCM:

| `info` | For |
| --- | --- |
| `bulkshare info 1` | Names, title and message |
| `bulkshare file 1 <n>` | File number `n` of the link, starting with 1 |

The `1` in the middle is the version of this format.

## A file

It is cut into pieces of 1,048,548 bytes, the last one can be shorter. Each one becomes:

| Bytes | |
| --- | --- |
| 12 | Nonce, random for every piece and every try |
| as many as the content | AES-256-GCM |
| 16 | Tag |

The number of the piece, starting with 0, is the additional data: 8 bytes, little endian. A full piece is exactly 1 MiB, so parts of an upload always begin at a piece, and a reader can start anywhere in a file. An empty file has no pieces.

A reader has to compare the length with the size in the list below. Otherwise a missing end would not be noticed.

## Names

This JSON is encrypted like one piece with the number 0, whatever its length, and goes to the server as base64url:

```json
{ "v": 1, "title": "", "message": "", "files": [["Trip/a.jpg", 5, 1700000000000], ["b.txt", 0, null]] }
```

Each file is its path, its size and the time of its last change in milliseconds. The first one is number 1.

The server gets it as `sealed` in `POST /shares`, together with files called `1`, `2`, `3` and their encrypted sizes. It hands it out with `GET /shares/{name}/sealed`.

**Never trust the names.** Whoever made the link can write anything there, such as `../../a`.
