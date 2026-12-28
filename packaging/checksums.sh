#!/bin/bash
# Writes the list of all files in a folder with their checksums, and signs it with the key for updates.
# Apps on Linux and macOS believe only this list, and those on Windows only releases.win.json. See decision 0003.
#   packaging/checksums.sh folder key.pem
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
key=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
cd "$1"

# The key has to fit, or no installed app could ever load this release.
public=$(openssl pkey -in "$key" -pubout -outform DER | tail -c 32 | od -An -tx1 | tr -d ' \n')
expected=${BULKSHARE_TEST_KEY:-$(tr -d ' \r\n' < "$root/assets/update-key.txt")}
[ "$public" = "$expected" ] || { echo "This key does not fit to assets/update-key.txt" >&2; exit 1; }

sign() {
  openssl pkeyutl -sign -rawin -inkey "$key" -in "$1" -out "$1.sig"
  [ "$(wc -c < "$1.sig")" -eq 64 ] || { echo "The signature of $1 has a wrong length" >&2; exit 1; }
}

rm -f SHA256SUMS ./*.sig
if [ -f releases.win.json ]; then sign releases.win.json; fi
files=(*)
sha256sum -- "${files[@]}" | sed 's/ \*/  /' > SHA256SUMS
sign SHA256SUMS
cat SHA256SUMS
