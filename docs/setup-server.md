# Set up Bulkferry Server

The server runs on any computer with Docker, on amd64 and arm64: a Linux server, a NAS such as Unraid, or a PC with Docker Desktop.

## Start

To choose where the app and the uploaded files are stored, read [the next section](#choose-where-everything-goes) first.

Make a folder, and put [`compose.yml`](https://github.com/Noted5/Bulkferry/releases/latest/download/compose.yml) from the newest release into it. In a terminal in this folder, run:

```
docker compose up -d
docker compose logs
```

Open `http://localhost:8080`, or the address of that computer with `:8080`. The website asks for a **setup code**, which stands in the log. Whoever has it becomes the admin, so a stranger cannot claim a new server. A new code comes with every start until an admin exists.

Everything that differs between computers goes into a file `.env` next to `compose.yml`. [`.env.example`](../docker/.env.example) explains each line: port, folders, user, addresses. In a release, it is called `env.example`.

## Choose where everything goes

Do this before the first start. Copy `.env.example`, or `env.example` from the release, to `.env`. The first two lines ask for the places:

| | What is in it | Good place |
| --- | --- | --- |
| `APP_FOLDER` | The app itself: database, `server.key`, certificates. Small | An SSD |
| `FILES_FOLDER` | The files that people upload | The disk with the most room |

Leave both empty, and Docker keeps everything in volumes of its own. You can also choose only one of them.

Make the folders, and give them to the user in `PUID` and `PGID`. For example with `APP_FOLDER=/srv/bulkferry` and `FILES_FOLDER=/mnt/storage/bulkferry`:

```
mkdir -p /srv/bulkferry/data /mnt/storage/bulkferry
chown 1000:1000 /srv/bulkferry/data /mnt/storage/bulkferry
```

On Unraid, with `PUID=99` and `PGID=100`:

```
mkdir -p /mnt/user/appdata/bulkferry/data /mnt/user/uploads/bulkferry
chown 99:100 /mnt/user/appdata/bulkferry/data /mnt/user/uploads/bulkferry
```

- **If the rights are wrong,** the server does not start, and the log says which folder it is about.
- **Never share `APP_FOLDER`** in your network. It holds the keys. Do not share `FILES_FOLDER` either, because everybody could open the uploads without a password.
- **With Docker Desktop on Windows or macOS,** leave `APP_FOLDER` empty. A database works more safely in a Docker volume there.
- **Changing it later:** stop the server, move the content to the new folder with its owner, change `.env` and start again. The links stay.

### More disks

`.env` has three more lines, `FILES_FOLDER_2` to `FILES_FOLDER_4`. Make each folder and give it to the same user as above. For example, with a large disk for videos:

```
FILES_FOLDER=/mnt/ssd/bulkferry
FILES_FOLDER_2=/mnt/large/bulkferry
```

Start again with `docker compose up -d`. On the website, **Settings, Storage** then shows every disk and asks where new files go: a disk and a folder for everything, and others for pictures, videos, music, documents, archives or programs.

- **Files that are there already stay where they are,** until you press "Move them" on the same page. Links go on working meanwhile.
- **Do not take a disk away** while it holds files. Their downloads stop until it is back.
- In these folders, files have names made of random letters. Their real names are in the database, so change nothing there by hand.

### S3 storage

If your disks are too small, files can lie at a company such as Backblaze B2, Cloudflare R2 or Amazon S3, or on an own server with Garage. Make a bucket there that is **not public**, and an access key that may only use this bucket. Then enter both under **Settings, Storage, Connect a storage**. The server tests them before it saves anything.

- Choose it afterwards under "Where new files go". Uploads arrive on the first disk and go on from there, so that disk needs room for them.
- Downloads go through your server and use its connection twice.
- The company can read the files, and asks for money by its own prices.
- To stop using it, choose a disk again, press "Move them", and then "Remove".

## Unraid

The template from the **Apps** tab needs no terminal:

1. Search for **Bulkferry** and install it. Choose a folder for the uploaded files, for example `/mnt/user/uploads/bulkferry`. Unraid makes the folders and gives them to the right user.
2. In the **Docker** tab, click the icon of Bulkferry, then **Logs**. The log shows the setup code.
3. Click the icon again, then **WebUI**, and enter the code. This makes you the admin.

- **Online:** the template is for your home, or for a reverse proxy that you have already, such as Nginx Proxy Manager or SWAG. Enter your web address in **Public address**, and the address of the proxy in **Trusted proxy**. The [ways to the internet](#online) below bring their own proxy and use Compose instead.
- **Another disk:** add a path with the container path `/storage/2`, and a variable `BULKFERRY_FILES_2` with the value `/storage/2`. The same works with 3 and 4.
- **Virus scan:** it needs a second container. [ClamAV on Unraid](#clamav-on-unraid) shows how to add it, also to an older installation.
- **Update:** Unraid shows when a new version is there. Save a backup first, under Settings, Backup.

## Without HTTPS only at home

The simple start above has no encryption. Everybody in the same network could read passwords. That is why the server
- warns about it,
- lets people sign in without HTTPS only from private addresses,
- accepts only an `https://` address as its public address.

## Online

These ways need a few more files, so load the whole repository, on the computer with the server:

```
git clone https://github.com/Noted5/Bulkferry.git
cd Bulkferry/docker
```

If the simple version runs already, stop it in its folder with `docker compose down`, and copy its `.env` here. Your data stays. Then fill in `.env` and start one of these files instead. You can change to another way later, also without losing anything.

| Way | File | You need | Good to know |
| --- | --- | --- | --- |
| Own relay | `compose.relay.yml` | A small server with a public address, such as Oracle Cloud Always Free | Works behind every router, and only you can read the files. See [the guide](setup-oracle-relay.md) |
| Direct | `compose.direct.yml` | A public address on your router, and the ports 80 and 443 forwarded | The fastest way. Shows your home address. A free name from DuckDNS is enough |
| Tailscale Funnel | `compose.tailscale.yml` | A free Tailscale account | No domain and no open port. Tailscale limits the speed |
| Cloudflare Tunnel | `compose.cloudflare.yml` | A domain at Cloudflare | For small files only. Their free plans restrict large ones |

**The relay was tested with a real cloud server.** The direct way was only tested on one computer with a replacement for the internet, and the other two are untested. These three count as experimental.

```
cp .env.example .env
docker compose -f compose.relay.yml up -d
```

- `SHARE_DOMAIN` is the address that people open. If you have a domain, use a name of your own, such as `share.example.com`. Then links stay the same when the way changes. Changing it later breaks old links and passkeys.
- Set `BULKFERRY_LAN_URL` to the address at home, such as `http://192.168.1.10:8080`. The app uses it at home, and uploads skip the tunnel.
- **"Pool overlaps with other one on this address space":** your network already uses `172.30.50.0/24`. Change it everywhere in the compose file, and in `Caddyfile.relay`.

**With a proxy of your own,** use `compose.yml` and set `BULKFERRY_TRUSTED_PROXIES` to the address of that proxy. Otherwise all visitors look like one, and the limits against guessing count them together.

## Connect the app

1. On the website, open **Account** and choose **Connect a computer**.
2. In the app, open **Settings**, then **Server**, and enter the address and the code.

From then on, "Get a link" stands next to "Send to someone nearby", and the website can send files to this computer. "My links" and "Receive files" appear on the main page of the app. More servers can be connected in the same place.

## Share from an Android phone

1. Open the `https://` address of your server in Chrome on the phone or tablet, and sign in.
2. On the upload page, choose **Install** under **Bulkferry in the share menu**. The same button is in your **Account**.
3. In any app, share photos, videos or other files, and choose Bulkferry. The upload page opens with them.

- The phone keeps a copy until the upload is done, so it needs as much free storage as the files have.
- It does not work without HTTPS, in Firefox and on iPhones. There, open the website and add the files.
- If something is still uploading in the app, wait before you share the next files. Each share opens the page anew.

## Shared rooms

In a room, several people collect files, for example the photos of a trip. Make one under **Links**, **Rooms**, and send its link to everybody.

- Everybody with the link sees and downloads all files, and can add their own. They need no account, only a name. In a room for people with an account, others can only look and download.
- Everybody can delete their own files, and you can delete all of them. Without an account, the browser counts as the person. On another device or after the cookies are deleted, somebody cannot delete their earlier files any more.
- All files count for your storage. You can set the largest size of a room.
- At the end date, or when you close the room, **all files in it are deleted for everybody and cannot come back.** With an email address in your account, you get a message one day before.
- Names are not checked. Only people with an account have a mark next to their name. For a room that only some people should enter, set a password.
- The server can read the files. Rooms have no end-to-end encryption.

## Screenshots from ShareX, and scripts

On the website, open **Account** and create an API key that may upload files. Then choose **Save file for ShareX** and open that file with ShareX. From then on, a screenshot becomes a link. The file contains the key, so do not pass it on.

A script can do the same with one line. It prints the link:

```
curl -H "Authorization: Bearer bsk_..." --data-binary @photo.jpg "https://share.example.com/api/v1/files?name=photo.jpg"
```

Use this for small files. Large ones go on after a break only on the website and in the app.

## Email

First set `TZ` in `.env` to your time zone, for example `Europe/Berlin`. Emails name the time when a link ends. The backup at night follows it too.

The server does not deliver emails by itself, because most of the internet refuses emails that come straight from a home. It hands them to an email account that you have already.

1. Look up the values for sending ("SMTP") of your email provider: the name of the mail server, the port and the user name. Many providers want a password made only for apps, not your normal one.
2. Open **Settings, Messages** and choose **Set up** next to Email.
3. Enter the values and an address for a test. They are saved only if the test goes out.

After that, **Send by email** stands next to every link, people can add their address under **Account** to hear about links that end, and "Email" can be chosen for the messages of the server.

- Port 465 is encrypted from the start. With all others, the server insists on encryption before it sends the password. Only a mail server in your home network may do without.
- One person can send 100 emails a day. Your provider may allow less.
- Without a public address, a link in an email works only in your home network.

## Who can read the files

- **Normal links:** the way to and from the server is encrypted. On the server, the files lie as they are. Whoever runs it, or gets its disk, can read them.
- **End-to-end encrypted links:** people can switch this on when they make a link. Then only somebody with the whole link can read the files. You cannot look into them as an admin, and nobody can help if the link is lost. It needs the `https://` address of your server.

Even with encrypted links, visitors have to trust the server that shows them the page. The reasons and the limits are in [decision 0021](decisions/0021-encrypted-links.md). **Settings, Access** switches encrypted links off.

## Sign in with Google, Discord and others

Optional. You register your server at the service once, and the website guides you: **Settings, Sign-in services, Add service**. It needs your public address with `https://`.

1. Copy the **return address** from the website.
2. At the service, create a client and enter the return address there:
   - **Google:** [Clients](https://console.developers.google.com/auth/clients), type "Web application", field "Authorized redirect URIs"
   - **Discord:** [Applications](https://discord.com/developers/applications), then OAuth2, Redirects
   - **Others:** every service that speaks OpenID Connect, such as Pocket ID, Authentik, Keycloak or GitLab
3. Copy the client ID and the client secret back to the website.

Everybody then connects the service once under **Account**. If new people should get an account by signing in, switch that on for the service. Names and passwords go on working.

## Virus scan

From version 1.1, [ClamAV](https://www.clamav.net) can check every upload before anybody can load it. It is off at first.

1. Open **Settings, Security** and switch on **Check uploads for viruses**. The website says how much memory is free before that.
2. The first time, the scanner loads about 300 MB of definitions. After that, it renews them every few hours by itself.

- **Memory:** ClamAV needs about 1.5 GB while it is on, and almost nothing while it is off. Do not switch it on if the computer has less than that to spare.
- **Speed:** a fast computer checks about 1 GB in a minute. A small one can need 7 minutes for 400 MB, most of all for archives and installers. Visitors see that the files are being checked, and the page goes on by itself.
- **A virus was found:** nobody can load the file, and its owner sees why. With [messages](#when-something-breaks), you hear about it, at most once in 15 minutes for each account. The log shows all of them. After a false alarm, open the link as an admin and choose **Let it go**.
- **What it cannot check:** files over 2 GB, files that take longer than the [time limit](#time-for-large-files), and links with end-to-end encryption, because the server cannot read them. All of them go through. You can forbid encrypted links under **Settings, Access**.
- **If the scanner does not work,** new files wait until it does. You can let them through instead.

No scanner finds everything. It helps against known viruses, not against new ones.

### If there is no scanner

- **With Compose,** your `compose.yml` is from an older version. Load the new one into the same folder, and run `docker compose up -d`. Your `.env` and your data stay. It brings ClamAV with the right settings.
- **On Unraid,** and with a single container, add ClamAV yourself, as below.

If you never want a scanner, delete the part `scanner:` from `compose.yml`. Everything else works without it.

### ClamAV on Unraid

Here ClamAV runs all the time and keeps its memory, also while the scan is off in Bulkferry.

**1. Install ClamAV.** Search for **ClamAV** in the **Apps** tab, and take the one with the repository `clamav/clamav:latest`. The others only scan folders. Name it `clamav`, and use **Add another Path, Port, Variable, Label or Device** for these:

| Type | Container path or key | Value |
| --- | --- | --- |
| Path | `/var/lib/clamav` | `/mnt/user/appdata/clamav` |
| Variable | `CLAMD_CONF_StreamMaxLength` | `2000M` |
| Variable | `CLAMD_CONF_MaxFileSize` | `2000M` |
| Variable | `CLAMD_CONF_MaxScanSize` | `2000M` |
| Variable | `CLAMD_CONF_MaxScanTime` | `3000000` |
| Variable | `CLAMD_CONF_AlertExceedsMax` | `yes` |
| Variable | `CLAMD_CONF_ConcurrentDatabaseReload` | `no` |
| Variable | `CLAMD_CONF_EnableShutdownCommand` | `no` |

- The path keeps the definitions, so that an update does not load them again.
- The three sizes let it check files up to 2 GB. Without them, larger files go through without a check from about 100 MB on.
- `AlertExceedsMax` makes ClamAV say when it could not check everything. Without it, such a file counts as clean.
- `ConcurrentDatabaseReload` with `no` needs much less memory each time new definitions arrive. Files wait a moment then.
- `EnableShutdownCommand` with `no` stops others in your network from switching ClamAV off.

Press **Apply**, and wait until the log of ClamAV says `socket found, clamd started`. The first start loads the definitions.

**2. Connect Bulkferry.** Look at **Network Type** in the settings of the Bulkferry container:

- **Bridge,** as in the template: leave ClamAV on **Bridge** with its port 3310. The address is that of your Unraid server, such as `192.168.1.10:3310`. Do not open this port to the internet.
- **A network of your own:** choose the same one for ClamAV, and remove its port. The address is `clamav:3310`, and nobody else reaches it.

Enter that address in the Bulkferry container as **Virus scanner**, under **Show more settings**. An older installation may not have this field: add a variable with the key `BULKFERRY_SCANNER` instead. **Apply** starts Bulkferry again, so do it while nobody is uploading.

**3. Switch it on.** In Bulkferry, open **Settings, Security** and switch on **Check uploads for viruses**. It shows **On** with the date of the definitions as soon as it reaches ClamAV.

**4. Let ClamAV start with Unraid.** Switch on **Autostart** for it in the **Docker** tab. Otherwise new uploads wait for it after a restart.

Any other ClamAV that listens on a port works too. It needs the same settings in its `clamd.conf`, there without `CLAMD_CONF_`.

### Time for large files

ClamAV stops after a while, and Bulkferry then lets the file through as too large to check. The limit is `MaxScanTime`, in milliseconds: `3000000` is 50 minutes. Do not go over that, because Bulkferry itself waits for one hour.

A `compose.yml` from version 1.1.0 still has `600000`, so 10 minutes. Load the new one, or change the number there, and run `docker compose up -d`. Updating only the image does not change it.

A higher limit means that links with large files can open later on a slow computer.

## When something breaks

**Settings, Health** shows problems with the disk, the way from the internet, the certificate and DuckDNS, with the likely reasons. A dot on **Settings** tells you to look there. It also shows how fast visitors can download, once somebody did.

**Settings, Messages** sends the same warnings to Discord, Telegram, Slack, ntfy, Gotify, a program of your own or by email. If you like, also when a link is ready, when somebody sent you files, or when a new version is out. Messages never contain passwords, links or names of files.

For a service in your own network, switch on **Runs in my home network**. Otherwise the server refuses such addresses.

## Update

The website tells admins when a new version is out. The server asks GitHub for that once a day, which you can switch off under **Settings, About**.

1. Save a backup.
2. If you have loaded the whole repository, run `git pull` there.
3. In the folder with your compose file, run these. If you use another file than `compose.yml`, name it with `-f` as before.
   ```
   docker compose pull
   docker compose up -d
   ```

To build the server from the source code instead, run `docker compose up -d --build` in the folder `docker` of the repository.

## Help with problems

Run these in the folder with your compose file.

| | Command |
| --- | --- |
| Cannot sign in as an admin | Choose **I cannot sign in** on the website. A code then stands at the end of the log: `docker compose logs bulkferry` |
| The same, without the website | `docker compose exec bulkferry /bulkferry-server reset-admin` |
| Save settings, accounts and records | `docker compose exec bulkferry /bulkferry-server backup /data/today.backup` |
| Bring them back | `docker compose exec bulkferry /bulkferry-server restore /data/today.backup`, then `docker compose restart` |
| Somebody else cannot sign in | On the website: **Settings, Users**, choose the person, **Make link** |
| Is it working? | `docker compose ps` shows `healthy` |

**Every night by itself:** choose a disk and a passphrase under Settings, Backup. The backups lie there in the folder `Bulkferry backups`, and the server warns when one fails.

A backup is encrypted with a passphrase that you choose. **It does not contain the uploaded files.** Without the passphrase, nobody can open it. Copy it to another computer, because in the data folder it would be lost together with the data.

In Git Bash on Windows, write `MSYS_NO_PATHCONV=1` before these commands, or it changes the paths.

## What the server can read

Files are encrypted on their way when you use HTTPS. On the disk they are not. Whoever runs the server can read them.
