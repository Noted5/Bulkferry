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

For the internet it needs a proxy such as Caddy that adds HTTPS. Set `BULKSHARE_TRUSTED_PROXIES` to the address or network of this proxy. Otherwise all visitors look like one, and the limits against guessing count them together. Ready files for this come with milestone 5.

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
