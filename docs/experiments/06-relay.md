# Experiment 6: the relay

**Result: proceed. The files work in a local rehearsal. The real relay is connected and waits for its DNS entry.**

Both halves of `relay/` ran on one PC in Docker, with copies of the files and small overrides for the test.

| Check | Result |
| --- | --- |
| Plain HTTP | Redirected to HTTPS |
| Visitor address | The real address reached the home side |
| Faked `X-Forwarded-For` | Ignored |
| Faked PROXY header from outside | Connection refused |
| 5 GB download | 37 s, 0 wrong blocks |
| 5 GB, relay restarted at 40 % | 77 s, 4 retries, 0 wrong blocks of 4,769 |

The download resumed by asking for the missing range. A browser does the same only if the server supports ranges, which is in the plan for M3.

## Real cloud server, first look

- The relay accepts connections, and the home side is logged in to it.
- Plain HTTP goes from the internet through the relay to Caddy at home, which answers with the redirect to HTTPS.
- HTTPS does not work yet. Let's Encrypt refuses the certificate because the address has no DNS entry (`NXDOMAIN`).

## Not tested

- HTTPS and large downloads through the real relay.
- iPhone and Android.
- Speed next to the home upload speed.
