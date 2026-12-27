# BulkShare

Send files to someone on your network, or get a link for everyone else. Right-click, choose BulkShare, done.

> **Early development.** There is no release yet. The Windows app can be built and tried, see below. The first public version is described in the [plan](docs/plan.md).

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

**The Windows app** runs on Windows 11 and Windows 10 (2004 or newer). This builds it and installs it for your user, without administrator rights. The same script with `-Remove` removes it again.

```
cargo build --release --workspace
powershell -ExecutionPolicy Bypass -File packaging\windows\install.ps1
```

This copy does not update itself. The installer that `packaging\windows\release.ps1` makes does, see [how updates work](docs/decisions/0003-sign-updates-ourselves.md).

Then right-click a file and choose **BulkShare**. On Windows 11 it is under **Show more options**.

**The server** runs with Docker, for now only for testing. Then open `http://localhost:8080` and enter the setup code from the log. See [Set up BulkShare Server](docs/setup-server.md).

![The upload page and the page that visitors see while an upload is running](docs/images/website.png)

```
cd docker
docker compose up -d
docker compose logs
```

## More

- [Plan and milestones](docs/plan.md)
- [Results of milestone 1: the transfer engine](docs/m1-results.md)
- [Results of milestone 3: the server core](docs/m3-results.md)
- [Results of milestone 4: the website](docs/m4-results.md)
- [Results of milestone 5: the app and the server together](docs/m5-results.md)
- [API of the server](docs/api.md)
- [Local network protocol](docs/protocol-lan.md)
- [Results of the first experiments](docs/experiments/README.md)
- [Technical decisions](docs/decisions/)
- [Contributing](CONTRIBUTING.md) and [security](SECURITY.md)

Created by Noted5 with Claude. [MIT licence](LICENSE).
