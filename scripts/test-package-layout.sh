#!/bin/sh
set -eu

workspace=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
fixture=$(mktemp -d /tmp/leamp-package-fixture.XXXXXX)
output=$(mktemp -d /tmp/leamp-package-output.XXXXXX)
trap 'rm -rf -- "$fixture" "$output"' EXIT HUP INT TERM

for relative in \
    nginx/sbin/nginx \
    nginx/conf/mime.types \
    apache/bin/apache2 \
    node/bin/node \
    node/npm/bin/npm-cli.js \
    node/npm/bin/npx-cli.js \
    php/8.5/bin/php \
    php/8.5/sbin/php-fpm \
    mariadb/bin/mariadbd \
    mariadb/bin/mariadb-install-db \
    mariadb/bin/mariadb \
    mariadb/bin/mariadb-dump \
    mariadb/bin/my_print_defaults \
    mariadb/bin/resolveip \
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
    install -D -m 0755 /bin/true "$fixture/$relative"
done
install -D -m 0644 "$workspace/packaging/runtime-manifest.example.json" "$fixture/runtime-manifest.json"
install -D -m 0644 "$workspace/packaging/runtime-manifest.example.json" "$fixture/composer/2/composer.phar"

LEAMP_RUNTIME_ROOT="$fixture" LEAMP_DIST_DIR="$output" SOURCE_DATE_EPOCH=0 \
    "$workspace/scripts/build-fat-deb.sh" >/dev/null

version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$workspace/Cargo.toml" | head -1)
package="$output/leamp_${version}_amd64.deb"
dpkg-deb --info "$package" >/dev/null
test "$(dpkg-deb -f "$package" Package)" = leamp
test "$(dpkg-deb -f "$package" Conflicts)" = localweb
test "$(dpkg-deb -f "$package" Replaces)" = localweb
for installed in \
    ./usr/lib/leamp/leampd \
    ./usr/lib/leamp/leamp-gui \
    ./usr/lib/leamp/leamp-mcp \
    ./usr/lib/leamp/runtime/php/8.5/bin/php \
    ./usr/lib/systemd/user/leampd.service \
    ./usr/share/applications/io.leamp.leamp.desktop \
    ./usr/share/polkit-1/actions/io.leamp.helper.policy \
    ./usr/bin/leamp \
    ./usr/bin/leamp-mcp; do
    dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -Fx "$installed" >/dev/null
done
if dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -E '^\./usr/bin/localweb' >/dev/null; then
    echo "The package must not install legacy localweb commands" >&2
    exit 1
fi
for icon in "$workspace"/assets/brand/hicolor/*/apps/io.leamp.leamp.png; do
    relative=${icon#"$workspace/assets/brand/hicolor/"}
    dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -Fx "./usr/share/icons/hicolor/$relative" >/dev/null
done
if dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -Fx ./usr/share/icons/hicolor/1024x1024/apps/io.leamp.leamp.png >/dev/null; then
    echo "The unindexed 1024x1024 icon must not be installed" >&2
    exit 1
fi
for maintainer in ./prerm ./postrm; do
    dpkg-deb --ctrl-tarfile "$package" | tar -tf - | grep -Fx "$maintainer" >/dev/null
done

if dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -Ei '(^|/)(PRODUCT\.md|DESIGN\.md|TASKS\.md|AGENTS\.md|Dockerfile|docker-compose[^/]*|\.github)(/|$)'; then
    echo "Unexpected internal or CI file in the installed package" >&2
    exit 1
fi

echo "Package layout test passed"
