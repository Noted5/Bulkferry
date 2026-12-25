#!/usr/bin/env bash
# Connects this home server to the relay. For Linux and Unraid.
# Usage: bash connect.sh RELAY_IP share.example.com
# It asks for the FRP_TOKEN line, or reads it from a pipe.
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
if [ -t 0 ]; then
  read -rsp "Paste the FRP_TOKEN line from the relay (it stays hidden): " line
  echo
else
  read -r line || true
fi
token=$(printf '%s' "$line" | tr -d '\r\n ' | sed 's/^.*FRP_TOKEN=//')
if ! [[ $token =~ ^[0-9a-f]{64}$ ]]; then
  echo "That does not look like the token that setup.sh printed." >&2
  exit 1
fi

[ -f .env ] || cp .env.example .env
umask 077
grep -vE '^(RELAY_IP|FRP_TOKEN|SHARE_DOMAIN)=' .env > .env.new || true
printf 'RELAY_IP=%s\nFRP_TOKEN=%s\nSHARE_DOMAIN=%s\n' "$ip" "$token" "$domain" >> .env.new
mv .env.new .env

docker compose up -d --force-recreate
echo "Started. Open https://$domain on a phone with Wi-Fi turned off."
