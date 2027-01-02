# Experiment 8: direct over the internet with iroh

**Result: it works between ordinary home connections, but not everywhere, and it costs more than expected. Recommendation: do not build F44 yet.** The owner decided on 2 January 2027 not to build it.

Question: can the app find another computer across the internet with `iroh` 1.7.0, and send files only over a direct way? Measured on 1 January 2027. The code was thrown away.

## Size and memory

The Windows app, release build, without and with `iroh`. It uses the same crypto library as the app.

| | Today | With `iroh` | Smallest variant |
| --- | --- | --- | --- |
| `bulkferry-agent.exe` | 14.8 MB | 24.7 MB | 21.3 MB |
| The same, compressed | 6.0 MB | 9.8 MB | 8.6 MB |
| Components in `Cargo.lock` | 712 | 799 | 799 |

The smallest variant is built for size, and cannot ask the router to open a port.

| The app, idle for 70 seconds | Private memory | One core |
| --- | --- | --- |
| Today | 3.0 MB | 0.000 % |
| With `iroh`, switched off | 3.0 MB | 0.000 % |
| Switched on, without a relay | 4.7 MB | 0.022 % |
| Switched on, connected to a relay | 8.1 MB | 0.067 % |

Our limits are 15 MB and 0.1 %. A receiver alone needed 23 MB at most while 400 MB arrived.

## Which networks find a direct way

Simulated networks in Linux: two computers, each behind its own router, 40 ms apart, with an own relay. Five tries for each pair, each with a fresh start. All five always had the same result.

| | Open port | Home | Home and provider | Strict | Strict with IPv6 | UDP blocked |
| --- | --- | --- | --- | --- | --- | --- |
| **Open port,** by hand or UPnP | yes | yes | yes | yes | yes | no |
| **Home:** the same port for every destination | | yes | yes | no | no | no |
| **Home and provider:** two such routers in a row | | | yes | no | no | no |
| **Strict:** another port for every destination | | | | no | no | no |
| **Strict, with IPv6** | | | | | yes | no |
| **UDP blocked,** as in some companies | | | | | | no |

- If it works, it takes 0.2 seconds. If not, waiting longer does not help.
- "Strict" is usual in companies and with some mobile providers.
- The home connection of the test PC belongs to "Home", as the public relays see it.

**How often is that in real life?** Nobody has published a checked number for `iroh`. The largest study is about `libp2p`, which does the same: [70 % ± 7.1 %](https://arxiv.org/abs/2604.12484) of 4.4 million tries, in cases where the steps before had worked. So about three of ten pairs would need a link instead.

## Nothing through the relay?

A transfer at 100 Mbit/s, with the direct way broken for 25 seconds:

| | Through the relay |
| --- | --- |
| While the direct way works | 0 MB |
| Broken, `iroh` alone | 194 MB. After 15 seconds it takes the relay by itself, and goes back 6 seconds after the direct way works again |
| Broken, and our code stops as soon as the way is not direct | 1.3 MB, which was on its way already |

- The app would have to watch the way all the time. To get to zero, it has to end the connection, which was not tested. `iroh` has a switch for it, but that part is not stable yet.
- The relay cannot read anything. It sees both addresses, the time and the amount.
- Only finding each other costs the relay about 50 KB.

Speed: 92 of 100 Mbit/s, and about 225 Mbit/s without a limit, over one stream.

## What else counts

- **The public relays** of the makers are for [development and hobby use only](https://docs.iroh.computer/iroh-services/relays/public), and only the newest version of `iroh` is supported. An older Bulkferry could stop finding others.
- **An own relay** works, also on another port than 443. It needs a server on the internet, a certificate, one TCP port and one UDP port.
- **Security:** the makers published ten notices from October to December 2026, four of them high, and all are repaired in 1.7.0. None is in the database that our automatic check uses. We would have to watch them by hand and release quickly.
- **Privacy:** `iroh` offers the addresses of all network adapters to the other side, also of VPNs and virtual machines. The app would have to limit that.
- **Licences:** all fit. One small component has BSD-2-Clause, which has to be added to `deny.toml`.

## Recommendation

It is possible, and the memory is no problem. Against it: the app grows by half, the privacy promise becomes harder to keep, and about three of ten pairs still need a link. A link through the own server already works for everybody.

So wait until people ask for it. Then build it as a program of its own, which the app loads and starts only when somebody switches this on. The app stays small, and a mistake in `iroh` stays out of it. This was not tried.

## Not tested

- Two real networks. This needs a phone hotspot or a second home.
- macOS and Linux apps with `iroh`, and real routers with UPnP.
- A receiver behind two routers of which one changes ports.
