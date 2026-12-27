# 0014: Messages, warnings, new versions and ShareX

**Status:** decided while building the extra features of M5 (F11, F21, F51, F52)

## Messages to other services

- **They never contain a password, a link, a title or the name of a file.** They say who did what and how much: "Alex shared 3 files, 12.5 MB". Discord, Slack and public ntfy servers read everything, and a link alone is enough to get the files.
- **Only admins add services.** The server connects to an address that somebody typed in, which could otherwise be used to look around in its network.
- **Addresses in the home network need an extra yes,** for each service. Without it, only real internet addresses work. The server looks up a name once and connects to exactly that address, and it follows no redirects, so a name cannot change its mind in between. Link-local addresses stay closed even with the yes, because cloud servers keep secrets there.
- **Without HTTPS, messages stay in the home network,** because they may carry a token.
- The address and the token are encrypted with `server.key`. The website shows only the host.
- **Messages wait in the database.** If the internet at home is down, "cannot be reached" arrives as soon as it is back. The server tries for one day. A clear no, such as 404, is final. At most 100 messages wait for one service.

There is no message for downloads. That would be F10, which is not ticked.

## Warnings

The server looks at itself once a minute.

| What | How | When it warns |
| --- | --- | --- |
| Disk | Room that is left for new uploads | Below 5 percent of the disk. The warning ends above 7 percent, so a disk at the edge does not send messages all day |
| Way from the internet | It opens its own public address and looks for a random value that only this start of the server knows | After 5 minutes. This covers the tunnel, the name, the router and the proxy |
| Certificate | Read from the same connection | With less than a fifth of its lifetime left. Certificates get shorter every few years, so a fixed number of days would soon be wrong |
| DuckDNS | Its container writes down when it last succeeded | After 30 minutes without success |

**Many routers do not let a computer at home open their public address.** So "cannot be reached" comes only if it worked before. Until then, the website says that it does not know, and how to find out. The certificate is then read from the proxy next door, whose address the server knows from `BULKSHARE_TRUSTED_PROXIES`.

One small question a minute is a watch and not a way to keep an idle cloud server busy.

**The upload speed is measured while visitors download,** and nothing is sent just for measuring. It is the best average over ten seconds, for all visitors from the internet together. The first five seconds of each download do not count. With the real relay, every new download first filled about 15 MB of memory between server and visitor within two seconds, so several of them together looked twice as fast as the line is.

## New versions

The server asks GitHub once a day for the newest release and shows what changed. It installs nothing. The text of the release is shown as plain text, so it cannot bring anything into the page. Admins can switch the question off.

## ShareX and scripts

`POST /files` takes one file as the body of one request. ShareX can send a file like this ("Binary"), and so can `curl`, so the server needs no code for forms with several parts. The file for ShareX is made in the browser when a key is created, because the key is shown only then.

Such an upload cannot go on after a break. If it fails, nothing of it stays.

## Libraries

- The server now uses `bs-client`, the crate of the app, for connections to others. So there is only one place that checks certificates.
- `x509-cert` reads the dates of a certificate. `webauthn-rs` brings it anyway.
- The image contains the list of trusted certificates from Alpine. Without it, the server could not check who it talks to.
