#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release -p synapse-desktop -p synapse-core -p synapse-server --bins
app=target/release/gpui/Synapse.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp desktop/Info.plist "$app/Contents/"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
icons="$tmp/Synapse.iconset"
mkdir "$icons"
sips -s format png desktop/icon.svg --out "$tmp/master.png" >/dev/null
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        pixels=$((size * scale))
        suffix=""
        if [ "$scale" = 2 ]; then suffix="@2x"; fi
        sips -z "$pixels" "$pixels" "$tmp/master.png" \
            --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Synapse.icns"
rm -f "$app/Contents/Resources/icon.icns"
install -m 755 target/release/synapse-desktop "$app/Contents/MacOS/"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
touch "$app"
echo "$app"

version=$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")
arch=$(lipo -archs "$app/Contents/MacOS/synapse-desktop")
name="Synapse-$version-macos-$arch"
mkdir "$tmp/$name"
install -m 755 "server/Synapse Portal.command" "target/release/Synapse Portal.command"
cp -R "$app" target/release/synapse-mcp target/release/synapse-check target/release/synapse-server "target/release/Synapse Portal.command" "$tmp/$name/"
cp server/README.md "$tmp/$name/SERVER.md"
test -x "$tmp/$name/Synapse Portal.command"
"$tmp/$name/synapse-server" --help >/dev/null
(cd "$tmp" && zip -qr -T "$name.zip" "$name")
mv "$tmp/$name.zip" "target/release/gpui/$name.zip"
echo "target/release/gpui/$name.zip"
