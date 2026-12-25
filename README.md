# BulkShare

Send files to someone on your network, or get a link for everyone else. Right-click, choose BulkShare, done.

> **Early development.** There is nothing to install yet. The first usable version is described in the [plan](docs/plan.md).

## What it will be

- **An app** for Windows, Linux and macOS that sits quietly in the tray. It sends files directly to other PCs on the local network, at full speed and without a server.
- **An optional server** that you host yourself with Docker. It adds links that work anywhere, with passwords and an end date.

Nobody can put a file on your computer without you accepting it.

## Build it

You need [Rust](https://rustup.rs). The right version is installed by itself.

```
cargo test --workspace
cargo run -p bs-cli -- --help
```

## More

- [Plan and milestones](docs/plan.md)
- [Results of milestone 1: the transfer engine](docs/m1-results.md)
- [Local network protocol](docs/protocol-lan.md)
- [Results of the first experiments](docs/experiments/README.md)
- [Technical decisions](docs/decisions/)
- [Contributing](CONTRIBUTING.md) and [security](SECURITY.md)

Created by Noted5 with Claude. [MIT licence](LICENSE).
