#!/bin/sh
# Builds the LEAMP macOS installer (.pkg).
#
# Must run on macOS with Xcode command line tools installed:
#   sh packaging/macos/build-pkg.sh
#
# By default the script builds the workspace for the host architecture. To
# package prebuilt binaries (for example universal lipo output), point
# LEAMP_BIN_DIR (or the pre-rename LOCALWEB_BIN_DIR) at the directory that
# holds them:
#   LEAMP_BIN_DIR=target/universal/release sh packaging/macos/build-pkg.sh
#
# The resulting package installs the CLI, daemon, gateway, helper and MCP
# server into /usr/local/libexec/leamp plus a `leamp` symlink, and the
# GUI as /Applications/LEAMP.app. Per-user setup (LaunchAgents, CA, hosts)
# still happens through `leamp setup`.

set -eu

[ "$(uname -s)" = Darwin ] || {
    echo "build-pkg.sh must run on macOS: launchd and pkgbuild are required" >&2
    exit 1
}

workspace=$(cd "$(dirname "$0")/../.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$workspace/Cargo.toml" | head -1)
target_dir=${CARGO_TARGET_DIR:-$workspace/target}
bin_dir=${LEAMP_BIN_DIR:-${LOCALWEB_BIN_DIR:-$target_dir/release}}

if [ ! -x "$bin_dir/leamp" ] || [ ! -x "$bin_dir/leamp-gui" ]; then
    cargo build --release --manifest-path "$workspace/Cargo.toml" --workspace
    bin_dir=$target_dir/release
fi

stage="$target_dir/macos-pkg-root"
rm -rf "$stage"
install -d \
    "$stage/usr/local/libexec/leamp" \
    "$stage/usr/local/bin" \
    "$stage/usr/local/share/doc/leamp" \
    "$stage/Applications/LEAMP.app/Contents/MacOS" \
    "$stage/Applications/LEAMP.app/Contents/Resources"

for binary in leamp leampd leamp-gateway leamp-helper leamp-mcp; do
    install -m 0755 "$bin_dir/$binary" "$stage/usr/local/libexec/leamp/$binary"
done
ln -s ../libexec/leamp/leamp "$stage/usr/local/bin/leamp"
ln -s ../libexec/leamp/leamp-mcp "$stage/usr/local/bin/leamp-mcp"
install -m 0755 "$workspace/packaging/macos/uninstall.sh" "$stage/usr/local/bin/leamp-uninstall"

app="$stage/Applications/LEAMP.app"
install -m 0755 "$bin_dir/leamp-gui" "$app/Contents/MacOS/leamp-gui"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key><string>en</string>
    <key>CFBundleDisplayName</key><string>LEAMP</string>
    <key>CFBundleExecutable</key><string>leamp-gui</string>
    <key>CFBundleIconFile</key><string>leamp</string>
    <key>CFBundleIdentifier</key><string>io.leamp.leamp</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleName</key><string>LEAMP</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

if command -v iconutil >/dev/null && command -v sips >/dev/null; then
    iconset=$(mktemp -d)/leamp.iconset
    mkdir -p "$iconset"
    for size in 16 32 128 256 512; do
        double=$((size * 2))
        sips -z "$size" "$size" "$workspace/assets/brand/leamp-icon.png" \
            --out "$iconset/icon_${size}x${size}.png" >/dev/null
        sips -z "$double" "$double" "$workspace/assets/brand/leamp-icon.png" \
            --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$iconset" -o "$app/Contents/Resources/leamp.icns"
    rm -rf "${iconset%/*}"
fi

for document in README.md ARCHITECTURE.md SECURITY.md; do
    if [ -f "$workspace/$document" ]; then
        install -m 0644 "$workspace/$document" "$stage/usr/local/share/doc/leamp/$document"
    fi
done
install -m 0644 "$workspace/docs/macos-porting.md" "$stage/usr/local/share/doc/leamp/macos-porting.md"

mkdir -p "$workspace/dist"
pkgbuild \
    --root "$stage" \
    --identifier io.leamp.pkg \
    --version "$version" \
    --install-location / \
    "$workspace/dist/leamp-$version-macos-universal.pkg"

pkgutil --payload-files "$workspace/dist/leamp-$version-macos-universal.pkg" |
    grep -q "Applications/LEAMP.app/Contents/MacOS/leamp-gui" || {
    echo "the package payload is missing the LEAMP.app GUI" >&2
    exit 1
}
pkgutil --payload-files "$workspace/dist/leamp-$version-macos-universal.pkg" |
    grep -q "usr/local/bin/leamp-mcp" || {
    echo "the package payload is missing the leamp-mcp command symlink" >&2
    exit 1
}

echo "Built $workspace/dist/leamp-$version-macos-universal.pkg"
echo "Next: sudo installer -pkg \"$workspace/dist/leamp-$version-macos-universal.pkg\" -target /"
echo "Then, as the desktop user: leamp setup && leamp ca install && leamp start"
