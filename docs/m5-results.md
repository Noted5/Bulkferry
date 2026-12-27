# Results of M5: the app and the server together

**The core works: links from the app, home address first, and files from the website to a computer.** Tested on 26 December 2026 on one Windows PC, with the server in Docker on the same PC.

![Four windows: choosing, options of a link, uploading, and an offer from the website](images/app-and-server.png)

## The goal

| The milestone asks for | Result |
| --- | --- |
| A 5 GB link over the local network | Works. 5 GB in 26.5 seconds, 189 MB per second. The link carries the public address, although the upload went through the home address |
| A 5 GB link through the relay | Works through the whole chain of relay, tunnel, Caddy and server, **rebuilt on this PC**. 94 MB per second with the break below. The downloaded file is identical |
| Restarting the relay only pauses it | Yes. It paused at 41 % and went on by itself about 9 seconds later |
| Files from the website to a computer | Works with Chrome and the real app: asked first, two of three files accepted, and nothing stayed on the server |
| Direct way | The compose file starts, with HTTPS and the redirect. Not tested with a real public address |
| Tailscale Funnel, Cloudflare Tunnel | **Untested.** The compose files are only checked for mistakes. They need accounts |

**Still open: the real relay at Oracle and the real home server.** The speeds above show what the programs can do, not what an internet line allows.

## Checked by tests

- **Connecting:** a code works once, only the newest one counts, and guessing becomes slow. A removed computer hears about it at once.
- **The right server:** the key goes nowhere before the server has proven itself. Another server at the same address is passed over. A question that came through a proxy gets no answer.
- **Certificates:** one that Windows does not trust is refused, with a clear message.
- **Uploads:** a broken way, a restart of the app in the middle, a cancelled upload, and a file that changes meanwhile.
- **Offers:** nothing can be uploaded before "yes". Another computer cannot see or answer them. They survive a restart of the app.
- 156 Rust tests and 19 browser tests pass on Windows. The parts without a window also pass on Linux.

| The app while idle, connected to a server | Result | Target |
| --- | --- | --- |
| Memory | 5.3 MB | 15 MB |
| Processor over 10 minutes | 0.03 % of one core | 0.1 % |

## Found and fixed on the way

- Offers that the sender took back still counted as waiting.
- In a foreign network, another BulkShare Server at the home address looked as if the computer had been removed.
- Docker gave the fixed address of the proxy to another container, so the server did not start.
- Closing the app could throw away files that were accepted but not here yet. After the first fix it still happened in 3 of 30 runs under load, after the second in none of 60.
- Whoever sends from the website could have claimed another name.
- Outside of Windows, a second start took over from the running app instead of noticing it.

## Not there yet

- F11 messages to Discord, ntfy and others, ShareX, F51 warnings about the server, and F52 update notices. The watch over the tunnel and the measured upload speed belong to F51.
- The setup of the website does not explain the ways to the internet one by one. The guide does.
- The app on Linux and macOS cannot store the key yet. That comes with M6 and M7.
