# Install Bulkferry

All files are in the [newest release](https://github.com/Noted5/Bulkferry/releases/latest). Load them only from there.

## Windows

Windows 11, or Windows 10 from version 2004.

1. Load `Bulkferry-win-Setup.exe` and open it.
2. Windows may show **Windows protected your PC**, because the file has no paid certificate. Choose **More info**, then **Run anyway**.
   ![The two pages of the warning: "More info", then "Run anyway"](images/windows-warning.png)

3. If the Windows App Runtime is missing, Bulkferry asks before it loads it from Microsoft. That is about 125 MB, once.

Bulkferry starts, and its icon is next to the clock. Right-click a file, choose **Show more options**, then **Bulkferry**. On Windows 10, the entry is there at once.

- **Smart App Control** of Windows 11 blocks all programs without a certificate, with no exception for a single one. If it is on, you cannot use Bulkferry for now. We do not recommend switching it off only for this.
- The **firewall** may ask whether Bulkferry may use the network. Allow it for private networks, or nobody can send you files.

**Remove it:** Windows **Settings, Apps, Installed apps, Bulkferry, Uninstall**.

## macOS

macOS 13 or newer, on Macs with Apple or Intel processors.

1. Load the `.dmg`, open it, and drag Bulkferry to **Applications**.
2. Open Bulkferry there. macOS says that it cannot check it, because Bulkferry has no paid certificate of Apple. Choose **Done**.
3. Open **System Settings, Privacy & Security**, scroll down, and choose **Open Anyway** next to Bulkferry.
4. Allow it to find devices in the local network, and to show notifications.

The icon is in the menu bar. Right-click a file in the Finder, then **Quick Actions** or **Services**, then **Bulkferry**.

**Remove it:** choose **Quit** in the menu of the icon, then move Bulkferry from Applications to the Trash.

## Linux

**Ubuntu 22.04, Debian 12 and newer:** load the `.deb` for your processor, `amd64` for most computers and `arm64` for ARM. Then:

```
sudo apt install ./bulkferry_*_amd64.deb
```

**Other systems:** load the AppImage, `x86_64` or `aarch64`, into a folder where it can stay. Then:

```
chmod +x Bulkferry-*.AppImage
./Bulkferry-*.AppImage
```

It needs WebKitGTK 4.1, and says so if it is missing.

Open Bulkferry once from the list of apps. After that, right-click a file in GNOME Files, Dolphin, Nemo or Thunar and choose **Bulkferry**. GNOME Files shows the entry after the next sign-in. GNOME shows the icon in its panel only with an extension.

**Remove it:** `sudo apt remove bulkferry`. For the AppImage, run it once with `--uninstall`, then delete the file.

## Updates

Bulkferry looks for a new version once a day and tells you. It installs only after you press **Update**, and never during a transfer. The search can be switched off in the settings.

Before anything is installed, Bulkferry checks that the new version really comes from this project. See [how that works](decisions/0003-sign-updates-ourselves.md).

## Check the file yourself

If you like, compare the checksum of what you have loaded with the line in `SHA256SUMS` of the same release:

| System | Command |
| --- | --- |
| Windows, in PowerShell | `Get-FileHash .\Bulkferry-win-Setup.exe` |
| macOS | `shasum -a 256 Bulkferry-*.dmg` |
| Linux | `sha256sum Bulkferry-*.AppImage` |

## What stays after removing it

Received files, and the settings with the list of known devices. To delete the settings too, remove this folder:

| System | Folder |
| --- | --- |
| Windows | `%LOCALAPPDATA%\Bulkferry Data` |
| macOS | `~/Library/Application Support/Bulkferry` |
| Linux | `~/.local/share/bulkferry` |

## Phones with LocalSend

From version 1.1, phones can send files to Bulkferry and get them from it, with the free app [LocalSend](https://localsend.org) for Android and iPhone. Bulkferry has no phone app of its own.

1. Install LocalSend on the phone, and connect it to the same Wi-Fi.
2. Open it. The computer appears there under **Send**, and the phone appears in Bulkferry under **Nearby**.
3. Send in either direction. The other side is asked first.

- Encryption has to stay switched on in the settings of LocalSend. That is the standard.
- Both programs use the same port. If you want to use the LocalSend app on this computer too, switch off **Phones with LocalSend** in Bulkferry, under **Settings, General**.
- A phone that sleeps or shows another app may disappear from the list. Open LocalSend again.

## Nobody shows up under "nearby"

- Both computers have to be in the same network. Guest networks often keep devices apart.
- On Windows, the network should be set to **private**.
- A VPN can hide the local network.
- In Bulkferry, you can enter the address of the other computer by hand.
