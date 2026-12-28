# Install BulkShare

All files are in the [newest release](https://github.com/Noted5/BulkShare/releases/latest). Load them only from there.

## Windows

Windows 11, or Windows 10 from version 2004.

1. Load `BulkShare-win-Setup.exe` and open it.
2. Windows may show **Windows protected your PC**, because the file has no paid certificate. Choose **More info**, then **Run anyway**.
   ![The two pages of the warning: "More info", then "Run anyway"](images/windows-warning.png)

3. If the Windows App Runtime is missing, BulkShare asks before it loads it from Microsoft. That is about 125 MB, once.

BulkShare starts, and its icon is next to the clock. Right-click a file, choose **Show more options**, then **BulkShare**. On Windows 10, the entry is there at once.

- **Smart App Control** of Windows 11 blocks all programs without a certificate, with no exception for a single one. If it is on, you cannot use BulkShare for now. We do not recommend switching it off only for this.
- The **firewall** may ask whether BulkShare may use the network. Allow it for private networks, or nobody can send you files.

**Remove it:** Windows **Settings, Apps, Installed apps, BulkShare, Uninstall**.

## macOS

macOS 13 or newer, on Macs with Apple or Intel processors.

1. Load the `.dmg`, open it, and drag BulkShare to **Applications**.
2. Open BulkShare there. macOS says that it cannot check it, because BulkShare has no paid certificate of Apple. Choose **Done**.
3. Open **System Settings, Privacy & Security**, scroll down, and choose **Open Anyway** next to BulkShare.
4. Allow it to find devices in the local network, and to show notifications.

The icon is in the menu bar. Right-click a file in the Finder, then **Quick Actions** or **Services**, then **BulkShare**.

**Remove it:** choose **Quit** in the menu of the icon, then move BulkShare from Applications to the Trash.

## Linux

**Ubuntu 22.04, Debian 12 and newer:** load the `.deb` for your processor, `amd64` for most computers and `arm64` for ARM. Then:

```
sudo apt install ./bulkshare_*_amd64.deb
```

**Other systems:** load the AppImage, `x86_64` or `aarch64`, into a folder where it can stay. Then:

```
chmod +x BulkShare-*.AppImage
./BulkShare-*.AppImage
```

It needs WebKitGTK 4.1, and says so if it is missing.

Open BulkShare once from the list of apps. After that, right-click a file in GNOME Files, Dolphin, Nemo or Thunar and choose **BulkShare**. GNOME Files shows the entry after the next sign-in. GNOME shows the icon in its panel only with an extension.

**Remove it:** `sudo apt remove bulkshare`. For the AppImage, run it once with `--uninstall`, then delete the file.

## Updates

BulkShare looks for a new version once a day and tells you. It installs only after you press **Update**, and never during a transfer. The search can be switched off in the settings.

Before anything is installed, BulkShare checks that the new version really comes from this project. See [how that works](decisions/0003-sign-updates-ourselves.md).

## Check the file yourself

If you like, compare the checksum of what you have loaded with the line in `SHA256SUMS` of the same release:

| System | Command |
| --- | --- |
| Windows, in PowerShell | `Get-FileHash .\BulkShare-win-Setup.exe` |
| macOS | `shasum -a 256 BulkShare-*.dmg` |
| Linux | `sha256sum BulkShare-*.AppImage` |

## What stays after removing it

Received files, and the settings with the list of known devices. To delete the settings too, remove this folder:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\BulkShare Data` |
| macOS | `~/Library/Application Support/BulkShare` |
| Linux | `~/.local/share/bulkshare` |

## Nobody shows up under "nearby"

- Both computers have to be in the same network. Guest networks often keep devices apart.
- On Windows, the network should be set to **private**.
- A VPN can hide the local network.
- In BulkShare, you can enter the address of the other computer by hand.
