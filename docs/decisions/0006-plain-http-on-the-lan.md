# 0006: What works without HTTPS

**Status:** accepted by the owner on 26 December 2026, built in M3

The simplest compose file serves plain HTTP in the local network. Browsers switch off passkeys, web push, installing the site as an app and other functions there. A `Secure` cookie is not stored, so signing in would fail with the rule in section 9 of the spec.

**Decision:** keep plain HTTP possible for the local network, because it is the easiest start.
- The cookie is marked `Secure` whenever the page came over HTTPS, and only there.
- Passkeys and other missing functions are hidden, with one sentence that explains why.
- The server refuses a public URL that starts with `http://`.
- Signing in without HTTPS works only from private addresses. A visitor from the internet is sent to the `https://` address.

**Cost:** passwords cross the local network unencrypted in this mode. The setup wizard has to say so.
