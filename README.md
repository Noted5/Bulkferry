# Bulkferry

Send files to someone on your network, or get a link for everyone else. Right-click, choose Bulkferry, done.

![Sharing files, making a link, uploading, and an offer from somebody else](docs/images/app-and-server.png)

- **An app** for Windows, Linux and macOS that sits quietly in the tray. It sends files straight to other computers in the local network, at full speed and without a server.
- **An optional server** that you host yourself with Docker. It adds links that work anywhere, with a password and an end date.

Nobody can put a file on your computer without you accepting it. Files are encrypted on their way. There is no account to make, and no statistics about you.

## Install the app

Load the file for your system from the **[newest release](https://github.com/Noted5/Bulkferry/releases/latest)**.

| System | File | Then |
| --- | --- | --- |
| Windows 11, and 10 from version 2004 | `Bulkferry-win-Setup.exe` | Open it. No administrator rights are needed |
| macOS 13 and newer | `Bulkferry-….dmg` | Open it and drag Bulkferry to Applications |
| Ubuntu 22.04, Debian 12 and newer | `bulkferry_…_amd64.deb` | `sudo apt install ./bulkferry_*_amd64.deb` |
| Other Linux | `Bulkferry-…-x86_64.AppImage` | Make it executable and open it |

**Windows and macOS warn you the first time,** because Bulkferry has no paid certificate. [Install Bulkferry](docs/install.md) shows what to press, how to check the file, and how to remove everything again.

## Send your first files

1. Open Bulkferry on both computers. They find each other when they are in the same network.
2. Right-click a file or a folder and choose **Bulkferry**. On Windows 11 it is under **Show more options**, on a Mac under **Quick Actions** or **Services**.
3. Choose **Send to someone nearby** and pick the other computer.
4. On the other one, press **Accept**.

A phone does not need the app: Bulkferry shows a QR code, and any browser in the same network can load the files.

## Your own server, in five minutes

You need a computer with [Docker](https://docs.docker.com/get-started/get-docker/) that stays on, such as a home server or a NAS. Load `compose.yml` from the [newest release](https://github.com/Noted5/Bulkferry/releases/latest) into a folder of its own, open a terminal there, and run:

```
docker compose up -d
docker compose logs
```

Open `http://localhost:8080`, or the address of that computer with `:8080`, and enter the **setup code** from the log.

This works in your home network. [Set up Bulkferry Server](docs/setup-server.md) explains how to put it online with HTTPS in four ways, how to choose the disks, and how to connect the app.

![The upload page and the page that visitors see while an upload is running](docs/images/website.png)

## Code signing policy

Bulkferry applies for free code signing. Until then, the programs for Windows are not signed. Afterwards: Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

- Committer, reviewer and approver: [Noted5](https://github.com/Noted5)
- Every release is built by GitHub from the public source code, and a person approves it. See [Make a release](docs/releasing.md).

### Privacy

This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it, except for the search for updates:

- **Updates:** once a day, the app and the server ask GitHub for the newest version. They send nothing about you or your computer, but GitHub sees your IP address, as with every visit ([privacy statement of GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement)). You can switch this off in the settings.
- **In your network:** while Bulkferry is online, other computers there can see that it is running, and on which system. They learn its name only when they ask it directly, as Bulkferry on another computer does.
- **On Windows,** Bulkferry asks before it loads the Windows App Runtime from Microsoft ([privacy statement of Microsoft](https://www.microsoft.com/en-us/privacy/privacystatement)).
- **Servers** get what you send them. Whoever runs a server can read the files there, except in end-to-end encrypted links.

## More

- [Install Bulkferry](docs/install.md), and remove it
- [Set up Bulkferry Server](docs/setup-server.md), and [a relay for homes without a public address](docs/setup-oracle-relay.md)
- [API of the server](docs/api.md) and [the protocol in the local network](docs/protocol-lan.md)
- [Changes](CHANGELOG.md), [plan and results](docs/plan.md), and [technical decisions](docs/decisions/)
- [Contributing](CONTRIBUTING.md), with how to build it, and [security](SECURITY.md)

Created by Noted5 with Claude. [MIT licence](LICENSE), and [licences of others](THIRD_PARTY_NOTICES.md).
