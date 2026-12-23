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
    php/8.5/sbin/php-fpm \
    composer/2/composer.phar \
    mariadb/bin/mariadbd \
    mariadb/bin/mariadb-install-db \
    mariadb/bin/mariadb \
    mariadb/bin/mariadb-dump \
    mariadb/bin/my_print_defaults \
    mariadb/libexec/mariadbd \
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
    redis/bin/redis-cli \
    imagemagick/config/colors.xml \
    imagemagick/config/delegates.xml \
    imagemagick/config/policy.xml \
    imagemagick/config/type.xml \
    imagemagick/modules/coders/png.so \
    imagemagick/modules/coders/png.la \
    imagemagick/modules/coders/jpeg.so \
    imagemagick/modules/coders/jpeg.la; do
    install -D -m 0755 /bin/true "$fixture/$relative"
done
install -d "$fixture/php/8.5/bin" "$fixture/php/8.5/lib/extensions" "$fixture/php/8.5/etc"
: > "$fixture/php/8.5/lib/extensions/imagick.so"
: > "$fixture/php/8.5/lib/extensions/xdebug.so"
cat > "$fixture/php/8.5/bin/php" <<'EOF'
#!/bin/sh
if [ "${1:-}" = "-n" ] && [ "${2:-}" = "-c" ]; then
    if [ "${4:-}" = "-r" ]; then
        printf '8.5'
    fi
    exit 0
fi
exit 1
EOF
chmod 0755 "$fixture/php/8.5/bin/php"
install -d "$fixture/php/8.5/etc"
printf 'extension_dir=/usr/lib/leamp/runtime/php/8.5/lib/extensions\nextension=redis.so\nextension=imagick.so\nzend_extension=opcache.so\nzend_extension=xdebug.so\n' > "$fixture/php/8.5/etc/php.ini"
python3 - "$fixture" <<'PY'
import hashlib
import json
from pathlib import Path
import sys

root = Path(sys.argv[1])
components = [
    ("nginx", "nginx/sbin/nginx"),
    ("apache", "apache/bin/apache2"),
    ("node", "node/bin/node"),
    ("mysql", "mysql/bin/mysqld"),
    ("mariadb", "mariadb/bin/mariadbd"),
    ("postgres", "postgres/bin/postgres"),
    ("redis", "redis/bin/redis-server"),
    ("php-8.5", "php/8.5/bin/php"),
    ("composer", "composer/2/composer.phar"),
    ("mailpit", "mailpit/bin/mailpit"),
]
manifest = {
    "schema_version": 1,
    "target": "ubuntu-26.04-amd64",
    "built_at": "1970-01-01T00:00:00Z",
    "components": [
        {
            "name": name,
            "version": "fixture",
            "provider": "fixture",
            "source": "fixture",
            "sha256": hashlib.sha256((root / relative).read_bytes()).hexdigest(),
        }
        for name, relative in components
    ],
}
(root / "runtime-manifest.json").write_text(json.dumps(manifest, indent=2) + "\n")
PY

# A runtime root left over from the pre-rename layout must never be packaged.
mkdir "$output/stale-root"
cp -a "$fixture/." "$output/stale-root/"
printf 'extension_dir=/usr/lib/localweb/runtime/php/8.5/lib/extensions\n' > "$output/stale-root/php/8.5/etc/php.ini"
if LEAMP_RUNTIME_ROOT="$output/stale-root" LEAMP_DIST_DIR="$output/stale-dist" SOURCE_DATE_EPOCH=0 \
    "$workspace/scripts/build-fat-deb.sh" >"$output/stale.log" 2>&1; then
    echo "The package build accepted a stale localweb PHP configuration" >&2
    exit 1
fi
if ! grep -q 'Stale PHP 8.5 php.ini' "$output/stale.log"; then
    cat "$output/stale.log" >&2
    exit 1
fi

# A PHP runtime that prints startup warnings must be rejected as well.
mkdir "$output/warning-root"
cp -a "$fixture/." "$output/warning-root/"
cat > "$output/warning-root/php/8.5/bin/php" <<'EOF'
#!/bin/sh
printf '8.5'
printf '%s\n' 'PHP Warning: PHP Startup: Unable to load dynamic library' >&2
exit 0
EOF
chmod 0755 "$output/warning-root/php/8.5/bin/php"
python3 - "$output/warning-root" <<'PY'
import hashlib
import json
from pathlib import Path
import sys
root = Path(sys.argv[1])
manifest_path = root / "runtime-manifest.json"
manifest = json.loads(manifest_path.read_text())
for component in manifest["components"]:
    if component["name"] == "php-8.5":
        component["sha256"] = hashlib.sha256((root / "php/8.5/bin/php").read_bytes()).hexdigest()
manifest_path.write_text(json.dumps(manifest, indent=2) + "\n")
PY
if LEAMP_RUNTIME_ROOT="$output/warning-root" LEAMP_DIST_DIR="$output/warning-dist" SOURCE_DATE_EPOCH=0 \
    "$workspace/scripts/build-fat-deb.sh" >"$output/warning.log" 2>&1; then
    echo "The package build accepted a PHP runtime with startup warnings" >&2
    exit 1
fi
if ! grep -q 'emitted startup warnings' "$output/warning.log"; then
    cat "$output/warning.log" >&2
    exit 1
fi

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
    ./usr/lib/leamp/runtime/php/8.5/etc/php.ini \
    ./usr/lib/leamp/runtime/php/8.5/lib/extensions/imagick.so \
    ./usr/lib/leamp/runtime/php/8.5/lib/extensions/xdebug.so \
    ./usr/lib/leamp/runtime/imagemagick/config/policy.xml \
    ./usr/lib/leamp/runtime/imagemagick/modules/coders/png.so \
    ./usr/lib/leamp/runtime/imagemagick/modules/coders/png.la \
    ./usr/lib/systemd/user/leampd.service \
    ./usr/share/applications/io.leamp.leamp.desktop \
    ./usr/share/polkit-1/actions/io.leamp.helper.policy \
    ./usr/bin/leamp \
    ./usr/bin/leamp-mcp; do
    dpkg-deb --fsys-tarfile "$package" | tar -tf - | grep -Fx "$installed" >/dev/null
done
dpkg-deb --fsys-tarfile "$package" | tar -xO ./usr/lib/leamp/runtime/php/8.5/etc/php.ini |
    grep -Fx 'extension_dir=/usr/lib/leamp/runtime/php/8.5/lib/extensions' >/dev/null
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
