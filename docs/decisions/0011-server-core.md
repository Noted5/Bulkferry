# 0011: How the server stores uploads and accounts

**Status:** accepted, built in M3

## Uploads

- **Part `n` starts at `n` MiB.** So parts can have different sizes, as the specification asks, and the number alone says where a part belongs.
- **A part counts when its hash fits and the disk confirms it** (`fdatasync`). Then it goes into the database. A killed server or a power failure can cost parts that were on their way, never one that was confirmed.
- **Files are not read again at the end.** Every part was checked when it arrived. The checksums for zip files are combined from those of the parts, so finishing 50 GB takes no longer than finishing 5 MB.
- **Clean-up works from the database.** A link is first marked as over, then its folder is deleted, then its names. A crash in between only delays it until the next start. Folders that the database does not know are never deleted, because after restoring an older backup they may still be needed.
- A download that is running when its link expires may finish. If somebody withdraws the link, it stops at once.
- **A withdrawn link keeps its files for 24 hours,** so that it can come back. "Delete now" and cancelled uploads do not wait.
- **Replaced and removed files stay as old versions,** 7 days if the admin changes nothing. They count toward the storage of the owner.
- **Copies of a link are hard links on the disk.** They count fully toward the limits, because each of them can outlive the other.

## Accounts

- **A passkey or an authenticator app protects the password too.** With either of them, the password alone no longer signs in.
- **An API key never has admin rights,** even if it belongs to an admin.
- **Only the last addresses in `X-Forwarded-For` count,** those that our own proxies added. `CF-Connecting-IP` from the specification is not used: other proxies pass it on unchecked, so visitors could fake it. Cloudflare sends the same address in `X-Forwarded-For`.
- Secrets of authenticator apps are encrypted with `server.key`, which lies next to the database.

## Libraries

- **`webauthn-rs` for passkeys.** It is widely used and no longer needs OpenSSL. Its Mozilla licence allows this use, because its files stay unchanged.
- **Our own code for authenticator codes and zip files.** Both are short, tested against the standard or another program, and no library offers zips with a known place for every byte.
- **The container is empty** except for the program. It has no shell, so the health check and the reset of an admin login are commands of the program itself.
