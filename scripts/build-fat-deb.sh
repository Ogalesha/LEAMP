#!/bin/sh
set -eu

workspace=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
runtime_root=${LEAMP_RUNTIME_ROOT:-${LOCALWEB_RUNTIME_ROOT:-$workspace/packaging/runtime-root}}
version=${LEAMP_VERSION:-${LOCALWEB_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$workspace/Cargo.toml" | head -1)}}
[ -n "$version" ] || {
    echo "Could not determine the LEAMP version from Cargo.toml" >&2
    exit 2
}
architecture=$(dpkg --print-architecture)
[ "$architecture" = amd64 ] || {
    echo "The initial LEAMP package supports amd64 only" >&2
    exit 2
}

for required in \
    runtime-manifest.json \
    nginx/sbin/nginx \
    nginx/conf/mime.types \
    apache/bin/apache2 \
    node/bin/node \
    node/npm/bin/npm-cli.js \
    node/npm/bin/npx-cli.js \
    php/8.5/bin/php \
    php/8.5/sbin/php-fpm \
    php/8.5/lib/extensions/imagick.so \
    php/8.5/lib/extensions/xdebug.so \
    composer/2/composer.phar \
    imagemagick/config/colors.xml \
    imagemagick/config/delegates.xml \
    imagemagick/config/policy.xml \
    imagemagick/config/type.xml \
    imagemagick/modules/coders/png.so \
    imagemagick/modules/coders/png.la \
    imagemagick/modules/coders/jpeg.so \
    imagemagick/modules/coders/jpeg.la \
    mariadb/bin/mariadbd \
    mariadb/bin/mariadb-install-db \
    mariadb/bin/mariadb \
    mariadb/bin/mariadb-dump \
    mariadb/bin/my_print_defaults \
    mariadb/share/mariadb/fill_help_tables.sql \
    mysql/bin/mysqld \
    mysql/bin/mysql \
    mysql/bin/mysqldump \
    postgres/bin/postgres \
    postgres/bin/initdb \
    postgres/bin/psql \
    postgres/bin/pg_dump \
    postgres/bin/pg_restore \
    postgres/share/postgres.bki \
    mailpit/bin/mailpit \
    redis/bin/redis-server \
    redis/bin/redis-cli; do
    [ -f "$runtime_root/$required" ] || {
        echo "Incomplete fat runtime: missing $runtime_root/$required" >&2
        exit 2
    }
done

python3 "$workspace/scripts/verify-runtime.py" "$runtime_root"

cargo build --manifest-path "$workspace/Cargo.toml" --workspace --release --locked

stage=$(mktemp -d /tmp/leamp-deb.XXXXXX)
trap 'rm -rf -- "$stage"' EXIT HUP INT TERM
install -d \
    "$stage/DEBIAN" \
    "$stage/usr/bin" \
    "$stage/usr/lib/leamp" \
    "$stage/usr/lib/systemd/user" \
    "$stage/usr/share/applications" \
    "$stage/usr/share/icons" \
    "$stage/usr/share/polkit-1/actions" \
    "$stage/usr/share/doc/leamp"

for binary in leamp leampd leamp-gateway leamp-helper leamp-gui leamp-mcp; do
    install -m 0755 "$workspace/target/release/$binary" "$stage/usr/lib/leamp/$binary"
    ln -s "../lib/leamp/$binary" "$stage/usr/bin/$binary"
done

cp -a "$runtime_root" "$stage/usr/lib/leamp/runtime"
install -m 0644 "$workspace/packaging/systemd/leampd.service" "$stage/usr/lib/systemd/user/leampd.service"
install -m 0644 "$workspace/packaging/polkit/io.leamp.helper.policy" "$stage/usr/share/polkit-1/actions/io.leamp.helper.policy"
install -m 0644 "$workspace/packaging/desktop/io.leamp.leamp.desktop" "$stage/usr/share/applications/io.leamp.leamp.desktop"
sh "$workspace/scripts/install-hicolor-icons.sh" "$workspace/assets/brand" "$stage/usr/share/icons/hicolor"
install -m 0644 "$workspace/README.md" "$stage/usr/share/doc/leamp/README.md"
install -m 0644 "$workspace/ARCHITECTURE.md" "$stage/usr/share/doc/leamp/ARCHITECTURE.md"
install -m 0644 "$workspace/SECURITY.md" "$stage/usr/share/doc/leamp/SECURITY.md"
install -m 0755 "$workspace/packaging/maintainer/postinst" "$stage/DEBIAN/postinst"
install -m 0755 "$workspace/packaging/maintainer/prerm" "$stage/DEBIAN/prerm"
install -m 0755 "$workspace/packaging/maintainer/postrm" "$stage/DEBIAN/postrm"

installed_size=$(du -sk "$stage/usr" | awk '{print $1}')
cat > "$stage/DEBIAN/control" <<EOF
Package: leamp
Version: $version
Architecture: amd64
Maintainer: LEAMP <maintainers@leamp.invalid>
Section: devel
Priority: optional
Installed-Size: $installed_size
Conflicts: localweb
Replaces: localweb
Depends: libc6 (>= 2.42), libgcc-s1, systemd, polkitd, ca-certificates, libcap2-bin, libnss3-tools, libx11-6, libxcb1, libxkbcommon0, libwayland-client0, libegl1, libgl1, xdg-utils
Description: Native LEAMP development environment
 LEAMP bundles nginx, Apache, PHP, Composer, MariaDB, MySQL, PostgreSQL,
 Redis, Node.js with npm/npx, and Mailpit.
 It runs projects as hardened user services without containers or virtual machines.
EOF

source_date_epoch=${SOURCE_DATE_EPOCH:-0}
find "$stage" -print0 | xargs -0 touch -h -d "@$source_date_epoch"
dist_dir=${LEAMP_DIST_DIR:-${LOCALWEB_DIST_DIR:-$workspace/dist}}
install -d "$dist_dir"
package="$dist_dir/leamp_${version}_amd64.deb"
dpkg-deb --root-owner-group --build "$stage" "$package"
echo "$package"
