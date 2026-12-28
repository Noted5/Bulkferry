# Put a home server online through Oracle Cloud

For home servers that cannot be reached from the internet, for example because the provider shares one address between customers (CGNAT). It is free, needs no open ports on your router, and works with any computer that runs Docker: Linux, Unraid, a NAS, Windows or macOS.

```
Visitor  ->  small Oracle server (public address)  ->  your home server
```

Your home server connects out to the Oracle server. Visitors reach Oracle, and Oracle passes their encrypted traffic home. Files stay at home, and HTTPS ends there, so Oracle cannot read them.

The same files work on any other server with a public IP address and Ubuntu.

> `relay/home` shows a test page, to check the connection first. Step 9 puts Bulkferry in its place.

## Do you need this?

Look up the WAN or internet address in your router and compare it with a "what is my IP" website.

- **They match:** you do not need a relay. Port forwarding with DuckDNS is simpler and faster.
- **The router shows `100.64.x.x` to `100.127.x.x`:** your provider shares the address. Ask if you can get your own public one. If not, use this guide.
- **The router shows `192.168.x.x`, `10.x.x.x` or `172.16.x.x` to `172.31.x.x`:** you may have two routers. Setting one to bridge mode can solve it.

## You need

- A domain name whose DNS records you can edit. This guide uses `share.example.com`.
- A home server with Docker and Docker Compose that stays on.
- A computer with PowerShell or a terminal, and this repository downloaded to it.
- A phone number and a credit card, or a debit card that works like one, for Oracle's identity check. Prepaid and virtual cards are not accepted.

In all commands, replace `RELAY_IP`, `HOME_IP` and `share.example.com` with your own values.

## 1. Create an Oracle account

1. Sign up at https://www.oracle.com/cloud/free/.
2. **Choose the home region carefully. It cannot be changed later**, and free servers only work there. Pick one close to you. Popular regions are often full, so search for recent reports first.
3. A trial credit runs for 30 days. Always Free servers continue after it. Do not upgrade to "Pay As You Go" unless you accept that mistakes can cost money.

## 2. Create a key

Windows (PowerShell):

```powershell
mkdir $env:USERPROFILE\.ssh -Force
ssh-keygen -t ed25519 -f $env:USERPROFILE\.ssh\bulkferry-relay
```

macOS or Linux:

```bash
mkdir -p ~/.ssh
ssh-keygen -t ed25519 -f ~/.ssh/bulkferry-relay
```

`bulkferry-relay.pub` goes to Oracle. `bulkferry-relay` is secret.

## 3. Create the network and the server

**First the network.** Do not create it inside the server form: the switch for the public address often stays greyed out there, with "You must select a public subnet to assign a public IPv4 address".

1. Go to **Menu > Networking > Virtual cloud networks**.
2. Choose **Start VCN Wizard** (it may be under "Actions"), then **Create VCN with Internet Connectivity**. "Create VCN" alone is not enough: it makes a network without a connection to the internet.
3. Name it `bulkferry`, keep the other values, and create it.

**Then the server.** In the Oracle console: **Menu > Compute > Instances > Create instance**.

| Setting | Choose |
| --- | --- |
| Image | Canonical Ubuntu 24.04 (not "Minimal") |
| Shape | Ampere > VM.Standard.A1.Flex, 1 OCPU, 1 GB memory. It must say "Always Free-eligible" |
| Network | Select existing virtual cloud network > `bulkferry` > existing subnet > the one with **public** in its name |
| Public IPv4 address | Turn on "Automatically assign public IPv4 address" |
| SSH keys | Upload `bulkferry-relay.pub` |
| Boot volume | Default |

Write down the **public IP address**. This is your `RELAY_IP`.

- **"Out of capacity"** is common and temporary. It does not mean you did something wrong.
  1. Leave the fault domain empty, and try another availability domain if your region has more than one.
  2. Still full? Use the other free server: **Change shape > Specialty and previous generation (or AMD) > VM.Standard.E2.1.Micro**. Check that the image is still Ubuntu 24.04 and does not say "aarch64". Its internet speed is limited to 50 Mbit/s, about 6 MB per second.
  3. You can switch to an Ampere server later: create it, repeat step 5, and change the IP address in DNS and in `.env`. Then delete the old one. Links stay the same.
  - The Micro server is more likely to be seen as idle, because Oracle does not count memory for it. Only processor and network count.
- **Why only 1 GB?** Oracle may take back servers that look idle. An Ampere server counts as idle only if processor, network and memory all stay below 20% for 7 days. A small server uses a larger share of its memory. This lowers the risk but is no guarantee.

## 4. Open the ports

Go to **Networking > Virtual cloud networks > `bulkferry` > Security > Default Security List for bulkferry > Add Ingress Rules**:

- Source CIDR: `0.0.0.0/0`
- Protocol: TCP
- Destination port range: `80,443,7000`

## 5. Install the relay

Run this in the folder of this repository. On Windows, write `$env:USERPROFILE\.ssh\bulkferry-relay` instead of `~/.ssh/bulkferry-relay`.

```
scp -i ~/.ssh/bulkferry-relay -r relay/cloud ubuntu@RELAY_IP:relay
ssh -i ~/.ssh/bulkferry-relay ubuntu@RELAY_IP "bash relay/setup.sh"
```

The script opens the server's own firewall, installs Docker, creates a secret and starts the relay. At the end it prints two lines. `FRP_TOKEN=` is a secret, so treat it like a password. `RELAY_CERT=` tells your home server how to recognise this relay.

## 6. Add the DNS record

| Type | Name | Value |
| --- | --- | --- |
| A | `share` | your `RELAY_IP` |

On Cloudflare, set the proxy status to **DNS only** (grey cloud).

## 7. Connect the home server

Copy the folder `relay/home` to your home server, then follow the part that fits.

**Linux**

In the copied folder, run this and paste the two lines when it asks:

```bash
bash connect.sh RELAY_IP share.example.com
```

**Unraid**

1. If `docker compose version` does not work in the Unraid terminal, install a Docker Compose plugin from the Apps tab.
2. Copy the files into appdata, from your computer:
   ```
   scp -r relay/home root@HOME_IP:/mnt/user/appdata/bulkferry-relay
   ```
3. In the Unraid terminal:
   ```bash
   cd /mnt/user/appdata/bulkferry-relay
   cp .env.example .env
   echo 'CADDY_DATA=./data' >> .env
   bash connect.sh RELAY_IP share.example.com
   ```
   The `CADDY_DATA` line keeps the certificates in appdata instead of inside Docker's own disk image.

**Windows or macOS (Docker Desktop)**

1. Copy `.env.example` to `.env`.
2. Fill in `RELAY_IP`, `FRP_TOKEN`, `RELAY_CERT` and `SHARE_DOMAIN`.
3. Run `docker compose up -d`.

No ports are used on the home server, so this does not clash with the Unraid web page or other containers.

## 8. Test

Turn off Wi-Fi on your phone and open `https://share.example.com`. You should see "The relay works" and the phone's IP address, without a security warning.

## 9. Replace the test page with Bulkferry

You need the whole repository on the home server now, not only `relay/home`.

1. Stop the test page. In its folder, run `docker compose down`.
2. In the folder `docker` of the repository, copy `.env.example` to `.env`. Fill in `SHARE_DOMAIN`, `RELAY_IP`, `FRP_TOKEN` and `RELAY_CERT` with the values from the test page, and `BULKFERRY_LAN_URL` with the address of the server at home, such as `http://HOME_IP:8080`.
3. On Unraid, also set the folders and the user, `APP_FOLDER` for the app in appdata, `FILES_FOLDER` for the uploads, `PUID=99` and `PGID=100`. See [Choose where everything goes](setup-server.md#choose-where-everything-goes). If another container uses port 8080 already, choose another `BULKFERRY_PORT`.
4. Start it, and read the setup code in the log:
   ```bash
   docker compose -f compose.relay.yml up -d
   docker compose -f compose.relay.yml logs bulkferry
   ```
5. Open `https://share.example.com` and set up the server.

## Problems

| What you see | Likely reason |
| --- | --- |
| `ssh` times out | Wrong address, or no public IP was assigned |
| `Permission denied (publickey)` | Wrong key file, or the user name is not `ubuntu` |
| The page never loads | The ingress rules are missing, or DNS is wrong. `nslookup share.example.com` must show `RELAY_IP` |
| A Cloudflare error page | The record is not set to "DNS only" |
| Security warning | The certificate is not ready. See `docker compose logs web` |
| No connection to the relay | See `docker compose logs tunnel`. "token doesn't match" means `FRP_TOKEN` is wrong. "failed to verify certificate" means `RELAY_CERT` belongs to another relay |
| "Pool overlaps with other one on this address space" | Your network already uses `172.30.50.0/24`. Change it to another private range in the compose file and in the Caddyfile |

## Good to know

- Visitors download at your **home upload speed**.
- Oracle's free allowance has a monthly limit for outgoing traffic. It was 10 TB in December 2026.
- Sign in to Oracle about once a month. Accounts left idle for 30 days may be suspended.
- Bulkferry Server looks at this way once a minute. If it is down for more than 5 minutes, the website shows it under Settings, Health, and sends a message if you have set that up.
- Update the relay now and then: `sudo apt update && sudo apt upgrade -y`.
- **A relay from before version 1.0** has no certificate yet, and goes on working. To add it, repeat step 5: the secret stays the same. Then add the new line `RELAY_CERT=` to `.env` at home and start again.
- If the server disappears, repeat steps 3 to 5, and change the IP address in DNS and the values in `.env`. Files and links are not affected.
