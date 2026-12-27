# Set up BulkShare Server

The server runs on any computer with Docker, on amd64 and arm64. There is no release yet, so for now you build it yourself, and this guide is for testing.

## Start

```
git clone https://github.com/Noted5/BulkShare.git
cd BulkShare/docker
docker compose up -d
docker compose logs
```

Open `http://localhost:8080`, or the address of that computer with `:8080`. The website asks for a **setup code**, which stands in the log. Whoever has it becomes the admin, so a stranger cannot claim a new server. A new code comes with every start until an admin exists.

Everything that differs between computers goes into a file `docker/.env`. [`docker/.env.example`](../docker/.env.example) explains each line: port, folders, user, addresses.

## Folders of your own

By default, Docker volumes hold the data. With folders of your own, set `DATA_FOLDER` and `FILES_FOLDER`, and give them to the user in `PUID` and `PGID`:

```
mkdir -p /srv/bulkshare/data /srv/bulkshare/files
chown -R 1000:1000 /srv/bulkshare
```

If the rights are wrong, the server does not start, and the log says which folder it is about. On Unraid, use folders in `appdata` with `PUID=99` and `PGID=100`.

`data` holds the database and `server.key`. Never share this folder. `files` holds the uploads.

## Without HTTPS only at home

The simple start above has no encryption. Everybody in the same network could read passwords. That is why the server
- warns about it,
- lets people sign in without HTTPS only from private addresses,
- accepts only an `https://` address as its public address.

## Online

First stop the simple version with `docker compose down`. Your data stays. Then fill in `.env` and start one of these files instead. You can change to another way later, also without losing anything.

| Way | File | You need | Good to know |
| --- | --- | --- | --- |
| Own relay | `compose.relay.yml` | A small server with a public address, such as Oracle Cloud Always Free | Works behind every router, and only you can read the files. See [the guide](setup-oracle-relay.md) |
| Direct | `compose.direct.yml` | A public address on your router, and the ports 80 and 443 forwarded | The fastest way. Shows your home address. A free name from DuckDNS is enough |
| Tailscale Funnel | `compose.tailscale.yml` | A free Tailscale account | No domain and no open port. Tailscale limits the speed |
| Cloudflare Tunnel | `compose.cloudflare.yml` | A domain at Cloudflare | For small files only. Their free plans restrict large ones |

**The relay and the direct way were tested on one computer with a replacement for the internet. The other two are untested.** They count as experimental.

```
cp .env.example .env
docker compose -f compose.relay.yml up -d
```

- `SHARE_DOMAIN` is the address that people open. If you have a domain, use a name of your own, such as `share.example.com`. Then links stay the same when the way changes. Changing it later breaks old links and passkeys.
- Set `BULKSHARE_LAN_URL` to the address at home, such as `http://192.168.1.10:8080`. The app uses it at home, and uploads skip the tunnel.
- **"Pool overlaps with other one on this address space":** your network already uses `172.30.50.0/24`. Change it everywhere in the compose file, and in `Caddyfile.relay`.

**With a proxy of your own,** use `compose.yml` and set `BULKSHARE_TRUSTED_PROXIES` to the address of that proxy. Otherwise all visitors look like one, and the limits against guessing count them together.

## Connect the app

1. On the website, open **Account** and choose **Connect a computer**.
2. In the app, open **Settings**, then **Server**, and enter the address and the code.

From then on, "Get a link" stands next to "Send to someone nearby", and the website can send files to this computer.

## Screenshots from ShareX, and scripts

On the website, open **Account** and create an API key that may upload files. Then choose **Save file for ShareX** and open that file with ShareX. From then on, a screenshot becomes a link. The file contains the key, so do not pass it on.

A script can do the same with one line. It prints the link:

```
curl -H "Authorization: Bearer bsk_..." --data-binary @photo.jpg "https://share.example.com/api/v1/files?name=photo.jpg"
```

Use this for small files. Large ones go on after a break only on the website and in the app.

## When something breaks

**Settings, Health** shows problems with the disk, the way from the internet, the certificate and DuckDNS, with the likely reasons. A dot on **Settings** tells you to look there. It also shows how fast visitors can download, once somebody did.

**Settings, Messages** sends the same warnings to Discord, Slack, ntfy, Gotify or a program of your own. If you like, also when a link is ready, when somebody sent you files, or when a new version is out. Messages never contain passwords, links or names of files.

For a service in your own network, switch on **Runs in my home network**. Otherwise the server refuses such addresses.

## Update

The website tells admins when a new version is out. The server asks GitHub for that once a day, which you can switch off under **Settings, About**.

1. Save a backup.
2. In the `docker` folder, run these. If you use another compose file, name it with `-f` as before.
   ```
   git pull
   docker compose up -d --build
   ```

## Help with problems

Run these in the `docker` folder.

| | Command |
| --- | --- |
| Lost admin password or second step | `docker compose exec bulkshare /bulkshare-server reset-admin` |
| Save settings, accounts and records | `docker compose exec bulkshare /bulkshare-server backup /data/today.backup` |
| Bring them back | `docker compose exec bulkshare /bulkshare-server restore /data/today.backup`, then `docker compose restart` |
| Is it working? | `docker compose ps` shows `healthy` |

A backup is encrypted with a passphrase that you choose. **It does not contain the uploaded files.** Without the passphrase, nobody can open it. Copy it to another computer, because in the data folder it would be lost together with the data.

In Git Bash on Windows, write `MSYS_NO_PATHCONV=1` before these commands, or it changes the paths.

## What the server can read

Files are encrypted on their way when you use HTTPS. On the disk they are not. Whoever runs the server can read them.
