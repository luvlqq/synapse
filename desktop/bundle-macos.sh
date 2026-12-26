#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
# Rust's panic locations include absolute paths into the local Cargo registry.
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=${HOME:?}=/home/build" \
    cargo build --locked --release -p synapse-desktop -p synapse-core -p synapse-server --bins
out="${CARGO_TARGET_DIR:-target}/release"
version=$(plutil -extract CFBundleShortVersionString raw desktop/Info.plist)
arch=$(lipo -archs "$out/synapse-desktop")
name="Synapse-$version-macos-$arch"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
bundle="$tmp/$name"
app="$bundle/Synapse.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp desktop/Info.plist "$app/Contents/"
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
install -m 755 "$out/synapse-desktop" "$app/Contents/MacOS/"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"

for tool in synapse-server synapse-check synapse-mcp; do
    install -m 755 "$out/$tool" "$bundle/"
    codesign --force --sign - "$bundle/$tool"
    codesign --verify --strict "$bundle/$tool"
done
for binary in "$app/Contents/MacOS/synapse-desktop" "$bundle"/synapse-*; do
    test "$(lipo -archs "$binary")" = "$arch"
    if LC_ALL=C grep -aFq "$HOME/" "$binary"; then
        echo "Local home directory found in $(basename "$binary")" >&2
        exit 1
    fi
done
install -m 755 "server/Synapse Portal.command" "$bundle/"
"$bundle/synapse-server" --help >/dev/null

repo="https://github.com/luvlqq/synapse/blob/v$version"
server_guide() {
    sed -e 's|(README\.|(SERVER.|g' \
        -e "s|(\.\./README|($repo/README|g" "$1"
}
server_guide server/README.md > "$bundle/SERVER.md"
server_guide server/README.ru.md > "$bundle/SERVER.ru.md"
cat > "$bundle/START HERE.md" <<EOF
# Synapse $version for macOS

Extract the entire archive and keep its files together. The interface is in Russian.

* **Desktop** — open **Synapse.app** to explore service dependencies and review changes offline.
* **Team portal** — open **Synapse Portal.command**. Choose **1** for an empty catalog or **2** for sample data.
  Save the admin token shown once, then open the address printed by the server. Press Ctrl+C to stop.
* **Automation** — use **synapse-check** in CI and **synapse-mcp** with an MCP client.

[Portal setup](SERVER.md) · [Настройка портала](SERVER.ru.md) · [Desktop, CI and MCP]($repo/docs/guide.en.md)

This build uses an ad hoc signature and has not been notarized by Apple.
EOF

(cd "$tmp" && zip -qrX -T "$name.zip" "$name")
mkdir -p "$out/gpui"
ditto "$app" "$out/gpui/Synapse.app"
install -m 755 "$bundle/Synapse Portal.command" "$out/"
mv "$tmp/$name.zip" "$out/gpui/$name.zip"
(cd "$out/gpui" && shasum -a 256 "$name.zip" > "$name.zip.sha256")
echo "$out/gpui/Synapse.app"
echo "$out/gpui/$name.zip"
