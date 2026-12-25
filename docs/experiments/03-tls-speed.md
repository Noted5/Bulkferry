# Experiment 3: TCP with TLS 1.3 speed

**Result: proceed with TCP and TLS. The PC to Mac measurement is still open.**

Measured on one PC over loopback (Ryzen 5 5600, `rustls` 0.23 with `aws-lc-rs`). This shows the limit of the processor, not of a network.

| Connections | iperf3 | Plain TCP, own tool | TLS 1.3 | TLS 1.3 + BLAKE3 |
| --- | --- | --- | --- | --- |
| 1 | 25.8 Gbit/s | 33.3 | 6.05 | 5.53 |
| 4 | 93.2 Gbit/s | 82.9 | 22.98 | 18.27 |
| 8 | not run | 89.7 | 28.48 | not run |

- 1 and 2.5 GbE: one connection has more than twice the needed speed.
- 10 GbE: one connection is not enough, two or more should be. This supports the plan to add connections while the speed keeps rising.

## Not tested

- PC to Mac. The tool and script are ready in `experiments/bench` and `experiments/mac`.
- A real 10 GbE link. The test PC has a 2.5 GbE card that is connected at 1 Gbit/s, so the 10 GbE target cannot be measured with this hardware.
- Disk speed.
