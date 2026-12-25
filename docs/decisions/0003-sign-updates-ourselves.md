# 0003: BulkShare checks its own signature on updates

**Status:** accepted after experiment 5. The details are decided in M8.

Velopack installed a foreign package once the update feed was replaced. It only compares checksums that come from the same feed.

**Decision:** every release carries a signature made with an Ed25519 key. The public key is built into the app. The app checks the feed's signature first, and the feed's checksums then cover the packages.

**Consequences**
- The private key is a GitHub Actions secret, and the owner keeps an offline copy. If it is lost, installed apps cannot update by themselves any more.
- This works without paid certificates and on every platform.
