#!/bin/bash
# Builds Bulkferry for Linux: an AppImage and a .deb, into the folder that is given.
# Run it on the oldest system that Bulkferry should work on (Ubuntu 22.04), or use the Dockerfile next to it.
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
  *) echo "Bulkferry is not made for $arch" >&2; exit 1 ;;
esac

(cd web && npm ci --no-audit --no-fund && npm run build:linux)
cargo build --release --locked -p bf-agent -p bf-ui-linux
built=${CARGO_TARGET_DIR:-target}/release

# What both have in common
root=$work/root
install -D -m755 "$built/bulkferry-agent" "$root/usr/lib/bulkferry/bulkferry-agent"
install -D -m755 "$built/bulkferry-window" "$root/usr/lib/bulkferry/bulkferry-window"
install -D -m644 packaging/linux/bulkferry.desktop "$root/usr/share/applications/bulkferry.desktop"
install -D -m644 web/apps/server/public/icon.svg "$root/usr/share/icons/hicolor/scalable/apps/bulkferry.svg"
install -D -m644 LICENSE "$root/usr/share/doc/bulkferry/copyright"
install -m644 THIRD_PARTY_NOTICES.md THIRD_PARTY_LICENSES.txt "$root/usr/share/doc/bulkferry/"
desktop-file-validate "$root/usr/share/applications/bulkferry.desktop"

# The .deb
deb=$work/deb
mkdir -p "$deb/DEBIAN" "$deb/usr/bin" "$work/debian"
cp -r "$root/usr" "$deb/"
ln -s ../lib/bulkferry/bulkferry-agent "$deb/usr/bin/bulkferry"
# Finds the packages that the programs need, with their versions
touch "$work/debian/control"
needs=$(cd "$work" && dpkg-shlibdeps -O "$root"/usr/lib/bulkferry/* 2>/dev/null | sed 's/^shlibs:Depends=//')
cat > "$deb/DEBIAN/control" <<CONTROL
Package: bulkferry
Version: $version
Architecture: $arch
Maintainer: Noted5 <111707642+Noted5@users.noreply.github.com>
Installed-Size: $(du -sk "$root" | cut -f1)
Depends: $needs
Recommends: python3-nautilus, xdg-utils, xdg-desktop-portal, gnome-keyring | kwalletmanager
Section: net
Priority: optional
Homepage: https://github.com/Noted5/Bulkferry
Description: Send files to people nearby, or make a link
 Right-click files, choose Bulkferry, and send them to somebody on the same
 network, or upload them to your own server and share a link.
CONTROL
install -m755 packaging/linux/prerm "$deb/DEBIAN/prerm"
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/bulkferry_${version}_$arch.deb" >/dev/null

# The AppImage: the start program, followed by a compressed folder
app=$work/app
cp -r "$root" "$app"
ln -s usr/lib/bulkferry/bulkferry-agent "$app/AppRun"
ln -s usr/share/applications/bulkferry.desktop "$app/bulkferry.desktop"
ln -s usr/share/icons/hicolor/scalable/apps/bulkferry.svg "$app/bulkferry.svg"
ln -s bulkferry.svg "$app/.DirIcon"
curl -fsSL --retry 3 -o "$work/runtime" "$RUNTIME/runtime-$name"
echo "$sum  $work/runtime" | sha256sum -c --quiet
mksquashfs "$app" "$work/app.squashfs" -root-owned -noappend -comp zstd -Xcompression-level 19 -quiet -no-progress
image=$out/Bulkferry-$version-$name.AppImage
cat "$work/runtime" "$work/app.squashfs" > "$image"
chmod +x "$image"
ls -l "$out"
