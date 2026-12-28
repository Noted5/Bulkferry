# BulkShare

Send files to someone on your network, or get a link for everyone else. Right-click, choose BulkShare, done.

> **Early development.** There is no release yet. The apps for Windows, Linux and macOS can be built and tried, see below. The first public version is described in the [plan](docs/plan.md).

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

**The Linux app** runs on Ubuntu 22.04, Debian 12 and newer systems. With Docker, this builds a `.deb` and an AppImage into `target/linux`, on any computer:

```
docker build -f packaging/linux/Dockerfile --output target/linux .
sudo apt install ./target/linux/bulkshare_0.1.0_amd64.deb
```

Then open BulkShare from the list of apps once. After that, right-click a file in Files, Dolphin, Nemo or Thunar and choose **BulkShare**. GNOME Files shows the entry after the next sign-in. The AppImage is for all other systems: make it executable and start it. It needs WebKitGTK 4.1, and says so if it is missing.

![BulkShare on GNOME and on KDE](docs/images/linux.png)

**The macOS app** runs on macOS 13 and newer, with Liquid Glass on macOS 26 and newer. On a Mac with Rust and Xcode, this builds `BulkShare.app` and a disk image into `target/macos`:

```
bash packaging/macos/build.sh
```

Open the disk image, drag BulkShare to Applications and open it. A copy that was downloaded is blocked the first time, because BulkShare has no paid certificate of Apple. Then open System Settings, **Privacy & Security**, scroll down and choose **Open Anyway**. After that, right-click a file in the Finder and choose **BulkShare**, under **Quick Actions** or **Services**.

![The main page, an offer and a transfer in the macOS app](docs/images/macos.png)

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
- [Results of milestone 6: the Linux app](docs/m6-results.md)
- [Results of milestone 7: the macOS app](docs/m7-results.md)
- [API of the server](docs/api.md)
- [Local network protocol](docs/protocol-lan.md)
- [Results of the first experiments](docs/experiments/README.md)
- [Technical decisions](docs/decisions/)
- [Contributing](CONTRIBUTING.md) and [security](SECURITY.md)

Created by Noted5 with Claude. [MIT licence](LICENSE).
