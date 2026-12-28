#!/bin/bash
# Builds Bulkferry.app and the disk image, into the folder that is given. Needs Xcode for the icon.
#   packaging/macos/build.sh [folder]              for this Mac
#   packaging/macos/build.sh folder universal      for Macs with Apple and with Intel processors, for a release
set -euo pipefail
cd "$(dirname "$0")/../.."
out=$(mkdir -p "${1:-target/macos}" && cd "${1:-target/macos}" && pwd)
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
built=${CARGO_TARGET_DIR:-target}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export MACOSX_DEPLOYMENT_TARGET=13.0

programs=(bulkferry-agent bulkferry-macos)
if [ "${2:-}" = universal ]; then
  targets=(aarch64-apple-darwin x86_64-apple-darwin)
  rustup target add "${targets[@]}"
  cargo build --release --locked -p bf-agent -p bf-ui-macos "${targets[@]/#/--target=}"
  for program in "${programs[@]}"; do
    lipo -create "$built/${targets[0]}/release/$program" "$built/${targets[1]}/release/$program" -output "$work/$program"
  done
else
  cargo build --release --locked -p bf-agent -p bf-ui-macos
  for program in "${programs[@]}"; do cp "$built/release/$program" "$work/"; done
fi

app=$work/image/Bulkferry.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
for program in "${programs[@]}"; do install -m755 "$work/$program" "$app/Contents/MacOS/"; done
sed "s/VERSION/$version/" packaging/macos/Info.plist > "$app/Contents/Info.plist"
plutil -lint -s "$app/Contents/Info.plist"
install -m644 LICENSE THIRD_PARTY_NOTICES.md THIRD_PARTY_LICENSES.txt "$app/Contents/Resources/"
# The icon in layers for macOS 26 and newer, and a flat one for older versions
xcrun actool packaging/macos/AppIcon.icon --compile "$app/Contents/Resources" --app-icon AppIcon --platform macosx \
  --minimum-deployment-target "$MACOSX_DEPLOYMENT_TARGET" --output-partial-info-plist "$work/icon.plist" \
  --errors --warnings --output-format human-readable-text

# There is no paid certificate, so the signature only says that nothing has changed since.
codesign --force --sign - "$app/Contents/MacOS/bulkferry-macos"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"

rm -rf "$out/Bulkferry.app"
cp -R "$app" "$out/"
ln -s /Applications "$work/image/Applications"
hdiutil create -quiet -ov -fs HFS+ -format ULFO -volname Bulkferry -srcfolder "$work/image" "$out/Bulkferry-$version.dmg"
ls -l "$out"
