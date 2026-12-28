#!/bin/bash
# Builds BulkShare.app and the disk image, into the folder that is given. Needs Xcode for the icon.
#   packaging/macos/build.sh [folder]
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(mkdir -p "${1:-target/macos}" && cd "${1:-target/macos}" && pwd)
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
built=${CARGO_TARGET_DIR:-target}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export MACOSX_DEPLOYMENT_TARGET=13.0

programs=(bulkshare-agent bulkshare-macos)
cargo build --release --locked -p bs-agent -p bs-ui-macos

app=$work/image/BulkShare.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for program in "${programs[@]}"; do install -m755 "$built/release/$program" "$app/Contents/MacOS/"; done
sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
install -m644 LICENSE THIRD_PARTY_NOTICES.md "$app/Contents/Resources/"
# The icon in layers for macOS 26 and newer, and a flat one for older versions
xcrun actool packaging/macos/AppIcon.icon --compile "$app/Contents/Resources" --app-icon AppIcon --platform macosx \
  --minimum-deployment-target "$MACOSX_DEPLOYMENT_TARGET" --output-partial-info-plist "$work/icon.plist" \
  --errors --warnings --output-format human-readable-text

# There is no paid certificate, so the signature only says that nothing has changed since.
codesign --force --sign - "$app/Contents/MacOS/bulkshare-macos"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"

rm -rf "$out/BulkShare.app"
cp -R "$app" "$out/"
ln -s /Applications "$work/image/Applications"
hdiutil create -quiet -ov -fs HFS+ -format ULFO -volname BulkShare -srcfolder "$work/image" "$out/BulkShare-$version.dmg"
ls -l "$out"
