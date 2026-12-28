#!/usr/bin/env bash
# Connects this home server to the relay. For Linux and Unraid.
# Usage: bash connect.sh RELAY_IP share.example.com
# It asks for the two lines that setup.sh printed, or reads them from a pipe.
set -euo pipefail
cd "$(dirname "$0")"

if [ $# -ne 2 ]; then
  echo "Usage: bash connect.sh RELAY_IP share.example.com" >&2
  exit 1
fi
ip=$1
domain=$2
if ! [[ $ip =~ ^[0-9]{1,3}(\.[0-9]{1,3}){3}$ ]]; then
  echo "\"$ip\" is not an IP address like 203.0.113.10" >&2
  exit 1
fi
if ! [[ $domain =~ ^[A-Za-z0-9.-]+\.[A-Za-z]{2,}$ ]]; then
  echo "\"$domain\" is not a domain name like share.example.com" >&2
  exit 1
fi

line=
second=
if [ -t 0 ]; then
  echo "Paste the two lines from the relay, FRP_TOKEN and RELAY_CERT, and press Enter. They stay hidden."
  read -rs line
  read -rs second
else
  read -r line || true
  read -r second || true
fi
token=$(printf '%s' "$line" | tr -d '\r\n ' | sed 's/^.*FRP_TOKEN=//')
if ! [[ $token =~ ^[0-9a-f]{64}$ ]]; then
  echo "That does not look like the token that setup.sh printed." >&2
  exit 1
fi

cert=$(printf '%s' "$second" | tr -d '\r\n ' | sed 's/^.*RELAY_CERT=//')
if [ -z "$cert" ]; then
  echo "Note: without RELAY_CERT, this server cannot check that it talks to your relay."
elif ! [[ $cert =~ ^[A-Za-z0-9+/]{200,}=*$ ]]; then
  echo "That does not look like the certificate that setup.sh printed." >&2
  exit 1
fi

[ -f .env ] || cp .env.example .env
umask 077
grep -vE '^(RELAY_IP|FRP_TOKEN|RELAY_CERT|SHARE_DOMAIN)=' .env > .env.new || true
printf 'RELAY_IP=%s\nFRP_TOKEN=%s\nRELAY_CERT=%s\nSHARE_DOMAIN=%s\n' "$ip" "$token" "$cert" "$domain" >> .env.new
mv .env.new .env

docker compose up -d --force-recreate
echo "Started. Open https://$domain on a phone with Wi-Fi turned off."
