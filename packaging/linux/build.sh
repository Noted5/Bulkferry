#!/bin/bash
# Builds BulkShare for Linux: an AppImage and a .deb, into the folder that is given.
# Run it on the oldest system that BulkShare should work on (Ubuntu 22.04), or use the Dockerfile next to it.
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(mkdir -p "${1:-target/linux}" && cd "${1:-target/linux}" && pwd)
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
arch=$(dpkg --print-architecture)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The start program of every AppImage, a fixed version
RUNTIME=https://github.com/AppImage/type2-runtime/releases/download/20251108
case $arch in
  amd64) name=x86_64 sum=2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d ;;
  arm64) name=aarch64 sum=00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444 ;;
  *) echo "BulkShare is not made for $arch" >&2; exit 1 ;;
esac

(cd web && npm ci --no-audit --no-fund && npm run build:linux)
cargo build --release --locked -p bs-agent -p bs-ui-linux
built=${CARGO_TARGET_DIR:-target}/release

# What both have in common
root=$work/root
install -D -m755 "$built/bulkshare-agent" "$root/usr/lib/bulkshare/bulkshare-agent"
install -D -m755 "$built/bulkshare-window" "$root/usr/lib/bulkshare/bulkshare-window"
install -D -m644 packaging/linux/bulkshare.desktop "$root/usr/share/applications/bulkshare.desktop"
install -D -m644 web/apps/server/public/icon.svg "$root/usr/share/icons/hicolor/scalable/apps/bulkshare.svg"
install -D -m644 LICENSE "$root/usr/share/doc/bulkshare/copyright"
install -D -m644 THIRD_PARTY_NOTICES.md "$root/usr/share/doc/bulkshare/THIRD_PARTY_NOTICES.md"
desktop-file-validate "$root/usr/share/applications/bulkshare.desktop"

# The .deb
deb=$work/deb
mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$work/debian"
cp -r "$root/usr" "$deb/"
ln -s ../lib/bulkshare/bulkshare-agent "$deb/usr/bin/bulkshare"
# Finds the packages that the programs need, with their versions
touch "$work/debian/control"
needs=$(cd "$work" && dpkg-shlibdeps -O "$root"/usr/lib/bulkshare/* 2>/dev/null | sed 's/^shlibs:Depends=//')
cat > "$deb/DEBIAN/control" <<CONTROL
Package: bulkshare
Version: $version
Architecture: $arch
Maintainer: Noted5 <111707642+Noted5@users.noreply.github.com>
Installed-Size: $(du -sk "$root" | cut -f1)
Depends: $needs
Recommends: python3-nautilus, xdg-utils, xdg-desktop-portal, gnome-keyring | kwalletmanager
Section: net
Priority: optional
Homepage: https://github.com/Noted5/BulkShare
Description: Send files to people nearby, or make a link
 Right-click files, choose BulkShare, and send them to somebody on the same
 network, or upload them to your own server and share a link.
CONTROL
install -m755 packaging/linux/prerm "$deb/DEBIAN/prerm"
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/bulkshare_${version}_$arch.deb" >/dev/null

# The AppImage: the start program, followed by a compressed folder
app=$work/app
cp -r "$root" "$app"
ln -s usr/lib/bulkshare/bulkshare-agent "$app/AppRun"
ln -s usr/share/applications/bulkshare.desktop "$app/bulkshare.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/bulkshare.svg "$app/bulkshare.svg"
ln -s bulkshare.svg "$app/.DirIcon"
curl -fsSL --retry 3 -o "$work/runtime" "$RUNTIME/runtime-$name"
echo "$sum  $work/runtime" | sha256sum -c --quiet
mksquashfs "$app" "$work/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet -no-progress
image=$out/BulkShare-$version-$name.AppImage
cat "$work/runtime" "$work/app.squashfs" > "$image"
chmod +x "$image"
ls -l "$out"
