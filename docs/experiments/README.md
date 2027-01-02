# M0: prove the risky parts

Small throwaway experiments. The code is in `experiments/`, is not part of the product, and is deleted when the last open test is done.
Each one stops at its time limit and reports what it knows. Results: [1](01-windows-window.md), [2](02-windows-menu.md), [3](03-tls-speed.md), [4](04-arc-in-docker.md), [5](05-velopack.md), [6](06-relay.md), [7](07-macos-ad-hoc.md), [8](08-iroh.md).

| # | Question | Counts as answered when | Time limit |
| --- | --- | --- | --- |
| 1 | Can a tray agent open a `windows-reactor` window on demand that exits fully? | Memory, CPU and time to a visible window are measured | 3 h |
| 2 | Do both kinds of right-click entry work with many files and folders? | The selection arrives from both entries | 3 h |
| 3 | Does TCP with TLS 1.3 reach at least 90% of `iperf3`? | Measured between a Windows PC and a Mac | 2 h |
| 4 | Can Arc UI v2 be embedded in one small Rust server image? | The page works from the container, sizes are measured | 2 h |
| 5 | Can Velopack install and update without paid signing? | A real update from 1.0.0 to 1.0.1 on Windows and on macOS | 3 h |
| 6 | Does the relay carry large files with resume and the real visitor address? | 5 GB on a PC, an iPhone and an Android phone | 2 h |
| 7 | What works in an ad-hoc signed macOS app? | Notifications, Services, local network and start at login are tried | 2 h |
| 8 | Can the app reach another one across the internet with `iroh`, and send only over a direct way? | Size, memory and the kinds of networks that work are measured. Done for version 1.2 | 1 day |

Not goals: finished UI, full tests, reusable code.
