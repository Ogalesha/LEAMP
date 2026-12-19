#!/bin/bash
set -euo pipefail
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || {
    echo "Could not determine the LEAMP version from Cargo.toml" >&2
    exit 2
}
export LEAMP_VERSION="$version"
export LOCALWEB_VERSION="$version"
if command -v dpkg >/dev/null; then
    rm -f dist/*.deb
    exec sh scripts/build-fat-deb.sh
fi
python3 scripts/verify-runtime.py packaging/runtime-root --all-php
cargo build --workspace --release --locked
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/usr/bin" "$stage/usr/lib/leamp" "$stage/usr/lib/systemd/user" \
    "$stage/usr/share/applications" "$stage/usr/share/icons" \
    "$stage/usr/share/polkit-1/actions" "$stage/usr/share/doc/leamp" dist
for binary in leamp leampd leamp-gateway leamp-helper leamp-gui leamp-mcp; do
    install -m 0755 "target/release/$binary" "$stage/usr/lib/leamp/$binary"
    ln -s "../lib/leamp/$binary" "$stage/usr/bin/$binary"
done
for link in \
    localweb=leamp \
    localwebd=leampd \
    localweb-gateway=leamp-gateway \
    localweb-helper=leamp-helper \
    localweb-gui=leamp-gui \
    localweb-mcp=leamp-mcp; do
    ln -s "../lib/leamp/${link#*=}" "$stage/usr/bin/${link%%=*}"
done
cp -a packaging/runtime-root "$stage/usr/lib/leamp/runtime"
install -m 0644 packaging/systemd/leampd.service "$stage/usr/lib/systemd/user/"
install -m 0644 packaging/desktop/io.leamp.leamp.desktop "$stage/usr/share/applications/"
sh scripts/install-hicolor-icons.sh assets/brand "$stage/usr/share/icons/hicolor"
install -m 0644 packaging/polkit/io.leamp.helper.policy "$stage/usr/share/polkit-1/actions/"
install -m 0644 README.md ARCHITECTURE.md SECURITY.md "$stage/usr/share/doc/leamp/"
rm -f dist/*.pkg.tar.zst
size=$(du -sk "$stage/usr" | cut -f1)
cat > "$stage/.PKGINFO" <<EOF
pkgname = leamp
pkgbase = leamp
pkgver = ${version}-1
pkgdesc = Native LEAMP development environment
url = https://github.com/Ogalesha/LEAMP
builddate = ${SOURCE_DATE_EPOCH:-0}
packager = LEAMP
size = $((size * 1024))
arch = x86_64
license = MIT
conflicts = localweb
replaces = localweb
depend = glibc
depend = gcc-libs
depend = systemd
depend = polkit
depend = ca-certificates
depend = libcap
depend = nss
depend = libx11
depend = libxcb
depend = libxkbcommon
depend = wayland
depend = mesa
depend = xdg-utils
EOF
cp packaging/arch/leamp.install "$stage/.INSTALL"
tar -C "$stage" --zstd -cf "dist/leamp-${version}-1-x86_64.pkg.tar.zst" .PKGINFO .INSTALL usr
