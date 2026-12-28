#!/usr/bin/env bash
# Prepares a fresh Ubuntu server on Oracle Cloud as the BulkShare relay.
# Safe to run again.
set -euo pipefail
cd "$(dirname "$0")"

echo "1/4 Opening ports 80, 443 and 7000 in the server's own firewall"
# Oracle's Ubuntu images block everything except SSH. New rules must come
# before the REJECT rule, otherwise they have no effect.
for port in 80 443 7000; do
  if ! sudo iptables -C INPUT -p tcp --dport "$port" -m conntrack --ctstate NEW -j ACCEPT 2>/dev/null; then
    line=$(sudo iptables -L INPUT -n --line-numbers | awk '$2 == "REJECT" || $2 == "DROP" {print $1; exit}')
    if [ -n "$line" ]; then
      sudo iptables -I INPUT "$line" -p tcp --dport "$port" -m conntrack --ctstate NEW -j ACCEPT
    else
      sudo iptables -A INPUT -p tcp --dport "$port" -m conntrack --ctstate NEW -j ACCEPT
    fi
  fi
done
if command -v netfilter-persistent >/dev/null; then
  sudo netfilter-persistent save
else
  echo "   Note: these rules will be lost after a restart (netfilter-persistent is missing)."
fi

echo "2/4 Installing Docker"
if ! command -v docker >/dev/null || ! sudo docker compose version >/dev/null 2>&1; then
  sudo apt-get update -qq
  sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -qq docker.io docker-compose-v2
fi

echo "3/4 Creating the secret and the certificate"
if [ ! -f .env ]; then
  (umask 077 && printf 'FRP_TOKEN=%s\n' "$(openssl rand -hex 32)" > .env)
fi
# By this certificate, the home server knows that it talks to this relay and to nobody in between.
if [ ! -f tls/relay.crt ]; then
  mkdir -p tls
  (umask 077 && openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 36500 \
    -subj /CN=bulkshare-relay -addext subjectAltName=DNS:bulkshare-relay -keyout tls/relay.key -out tls/relay.crt 2>/dev/null)
fi

echo "4/4 Starting the relay"
sudo docker compose up -d --force-recreate

echo
echo "Done. Your home server needs these two lines:"
cat .env
echo "RELAY_CERT=$(grep -v -- ----- tls/relay.crt | tr -d '\n')"
