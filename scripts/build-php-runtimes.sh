#!/bin/sh
# Build PHP CLI/FPM pairs from checksum-verified official release sources.
# PHP 8.0 and 8.1 remain available for legacy compatibility only; both are EOL.
set -eu
workspace=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
output=${LEAMP_PHP_ROOT:-${LOCALWEB_PHP_ROOT:-$workspace/packaging/php-builds}}
mkdir -p "$output"
sh "$workspace/.github/ci/build-php-deps.sh"
compat="$workspace/packaging/ci-inputs/php-deps"
phpredis_version=6.3.0
phpredis_digest=0d5141f634bd1db6c1ddcda053d25ecf2c4fc1c395430d534fd3f8d51dd7f0b5
phpredis_archive="$output/redis-$phpredis_version.tgz"
phpredis_source="$output/phpredis-$phpredis_version"
imagick_version=3.8.1
imagick_digest=3a3587c0a524c17d0dad9673a160b90cd776e836838474e173b549ed864352ee
imagick_archive="$output/imagick-$imagick_version.tgz"
imagick_source="$output/imagick-$imagick_version"
xdebug_version=3.5.3
xdebug_digest=f073de91bea046106abf4d6071c963ea71e58571df6ce58948ceca89d121cb2d
xdebug_archive="$output/xdebug-$xdebug_version.tgz"
xdebug_source="$output/xdebug-$xdebug_version"
log_dir="$output/logs"
mkdir -p "$log_dir"
if [ ! -f "$phpredis_source/redis-$phpredis_version/config.m4" ]; then
    attempt=1
    while :; do
        if curl --connect-timeout 30 --retry 3 --retry-all-errors --retry-delay 2 \
            -fsSL -o "$phpredis_archive" \
            "https://pecl.php.net/get/redis-$phpredis_version.tgz"; then
            break
        fi
        if [ "$attempt" -ge 8 ]; then
            printf 'error: cannot download phpredis %s after %d attempts\n' \
                "$phpredis_version" "$attempt" >&2
            exit 1
        fi
        delay=$((attempt * 5))
        printf 'warning: download of phpredis %s failed (attempt %d), retrying in %ds\n' \
            "$phpredis_version" "$attempt" "$delay" >&2
        sleep "$delay"
        attempt=$((attempt + 1))
    done
    python3 - "$phpredis_archive" "$phpredis_digest" <<'PY'
import hashlib, pathlib, sys
assert hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest() == sys.argv[2], 'phpredis source checksum mismatch'
PY
    rm -rf "$phpredis_source"
    mkdir -p "$phpredis_source"
    tar -xzf "$phpredis_archive" -C "$phpredis_source"
fi
if [ ! -f "$imagick_source/imagick-$imagick_version/config.m4" ]; then
    attempt=1
    while :; do
        if curl --connect-timeout 30 --retry 3 --retry-all-errors --retry-delay 2 \
            -fsSL -o "$imagick_archive" \
            "https://pecl.php.net/get/imagick-$imagick_version.tgz"; then
            break
        fi
        if [ "$attempt" -ge 8 ]; then
            printf 'error: cannot download imagick %s after %d attempts\n' \
                "$imagick_version" "$attempt" >&2
            exit 1
        fi
        delay=$((attempt * 5))
        printf 'warning: download of imagick %s failed (attempt %d), retrying in %ds\n' \
            "$imagick_version" "$attempt" "$delay" >&2
        sleep "$delay"
        attempt=$((attempt + 1))
    done
    python3 - "$imagick_archive" "$imagick_digest" <<'PY'
import hashlib, pathlib, sys
assert hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest() == sys.argv[2], 'imagick source checksum mismatch'
PY
    rm -rf "$imagick_source"
    mkdir -p "$imagick_source"
    tar -xzf "$imagick_archive" -C "$imagick_source"
fi
if [ ! -f "$xdebug_source/xdebug-$xdebug_version/config.m4" ]; then
    attempt=1
    while :; do
        if curl --connect-timeout 30 --retry 3 --retry-all-errors --retry-delay 2 \
            -fsSL -o "$xdebug_archive" \
            "https://pecl.php.net/get/xdebug-$xdebug_version.tgz"; then
            break
        fi
        if [ "$attempt" -ge 8 ]; then
            printf 'error: cannot download xdebug %s after %d attempts\n' \
                "$xdebug_version" "$attempt" >&2
            exit 1
        fi
        delay=$((attempt * 5))
        printf 'warning: download of xdebug %s failed (attempt %d), retrying in %ds\n' \
            "$xdebug_version" "$attempt" "$delay" >&2
        sleep "$delay"
        attempt=$((attempt + 1))
    done
    python3 - "$xdebug_archive" "$xdebug_digest" <<'PY'
import hashlib, pathlib, sys
assert hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest() == sys.argv[2], 'xdebug source checksum mismatch'
PY
    rm -rf "$xdebug_source"
    mkdir -p "$xdebug_source"
    tar -xzf "$xdebug_archive" -C "$xdebug_source"
fi

build_phpredis() {
    version=$1
    prefix=$2
    log_dir=$3
    extension_dir=$("$prefix/bin/php-config" --extension-dir)
    [ -f "$extension_dir/redis.so" ] && return 0
    build_dir="$output/phpredis-build-$version"
    rm -rf "$build_dir"
    cp -a "$phpredis_source/redis-$phpredis_version" "$build_dir"
    log="$log_dir/$version-phpredis.log"
    if ! (
        cd "$build_dir"
        "$prefix/bin/phpize"
        ./configure --with-php-config="$prefix/bin/php-config"
        make -j "${LEAMP_BUILD_JOBS:-${LOCALWEB_BUILD_JOBS:-2}}"
        make install
    ) > "$log" 2>&1; then
        echo "phpredis $phpredis_version for PHP $version failed; log: $log" >&2
        tail -n 60 "$log" >&2
        exit 1
    fi
    LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}" \
        "$prefix/bin/php" -n -d "extension_dir=$extension_dir" -d extension=redis.so \
        -r 'exit(extension_loaded("redis") ? 0 : 1);'
}

build_imagick() {
    version=$1
    prefix=$2
    log_dir=$3
    extension_dir=$("$prefix/bin/php-config" --extension-dir)
    [ -f "$extension_dir/imagick.so" ] && return 0
    build_dir="$output/imagick-build-$version"
    rm -rf "$build_dir"
    cp -a "$imagick_source/imagick-$imagick_version" "$build_dir"
    log="$log_dir/$version-imagick.log"
    if ! (
        cd "$build_dir"
        "$prefix/bin/phpize"
        ./configure --with-php-config="$prefix/bin/php-config" --with-imagick
        make -j "${LEAMP_BUILD_JOBS:-${LOCALWEB_BUILD_JOBS:-2}}"
        make install
    ) > "$log" 2>&1; then
        echo "imagick $imagick_version for PHP $version failed; log: $log" >&2
        tail -n 60 "$log" >&2
        exit 1
    fi
    LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}" \
        "$prefix/bin/php" -n -d "extension_dir=$extension_dir" -d extension=imagick.so \
        -r 'exit(extension_loaded("imagick") ? 0 : 1);'
}

build_xdebug() {
    version=$1
    prefix=$2
    log_dir=$3
    extension_dir=$("$prefix/bin/php-config" --extension-dir)
    [ -f "$extension_dir/xdebug.so" ] && return 0
    build_dir="$output/xdebug-build-$version"
    rm -rf "$build_dir"
    cp -a "$xdebug_source/xdebug-$xdebug_version" "$build_dir"
    log="$log_dir/$version-xdebug.log"
    if ! (
        cd "$build_dir"
        "$prefix/bin/phpize"
        ./configure --with-php-config="$prefix/bin/php-config"
        make -j "${LEAMP_BUILD_JOBS:-${LOCALWEB_BUILD_JOBS:-2}}"
        make install
    ) > "$log" 2>&1; then
        echo "xdebug $xdebug_version for PHP $version failed; log: $log" >&2
        tail -n 60 "$log" >&2
        exit 1
    fi
    LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}" \
        "$prefix/bin/php" -n -d "extension_dir=$extension_dir" -d zend_extension=xdebug.so \
        -r 'exit(extension_loaded("xdebug") ? 0 : 1);'
}

host_openssl_major=0
if command -v pkg-config >/dev/null 2>&1; then
    host_openssl=$(pkg-config --modversion openssl 2>/dev/null || true)
    case "${host_openssl%%.*}" in ''|*[!0-9]*) ;; *) host_openssl_major=${host_openssl%%.*} ;; esac
fi
while read -r version release digest; do
    [ -n "$version" ] || continue
    case "$version" in \#*) continue ;; esac
    prefix="$output/$version"
    if [ -f "$prefix/SOURCE" ] && [ -x "$prefix/sbin/php-fpm" ] &&
        LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}" \
            "$prefix/bin/php" -n -r "exit(PHP_VERSION === '$release' ? 0 : 1);"; then
        extension_dir=$("$prefix/bin/php-config" --extension-dir 2>/dev/null || true)
        if [ -n "$extension_dir" ] && [ -f "$extension_dir/redis.so" ] &&
            [ -f "$extension_dir/imagick.so" ] && [ -f "$extension_dir/xdebug.so" ]; then
            continue
        fi
        build_phpredis "$version" "$prefix" "$log_dir"
        build_imagick "$version" "$prefix" "$log_dir"
        build_xdebug "$version" "$prefix" "$log_dir"
        continue
    fi
    source_dir="$output/source-$version"
    archive="$output/php-$release.tar.xz"
    url="https://www.php.net/distributions/php-$release.tar.xz"
    attempt=1
    while :; do
        if curl --connect-timeout 30 --retry 3 --retry-all-errors --retry-delay 2 \
            -fsSL -o "$archive" "$url"; then
            break
        fi
        if [ "$attempt" -ge 8 ]; then
            printf 'error: cannot download %s after %d attempts; check runner DNS/network\n' \
                "$url" "$attempt" >&2
            exit 1
        fi
        delay=$((attempt * 5))
        printf 'warning: download of %s failed (attempt %d), retrying in %ds\n' \
            "$url" "$attempt" "$delay" >&2
        sleep "$delay"
        attempt=$((attempt + 1))
    done
    python3 - "$archive" "$digest" <<'PY'
import hashlib, pathlib, sys
assert hashlib.sha256(pathlib.Path(sys.argv[1]).read_bytes()).hexdigest() == sys.argv[2], 'PHP source checksum mismatch'
PY
    mkdir -p "$source_dir"
    tar -xJf "$archive" --strip-components=1 -C "$source_dir"
    (
        cd "$source_dir"
        if [ -f Makefile ]; then make clean; fi
        export PKG_CONFIG_PATH="$compat/libxml/lib/pkgconfig:${PKG_CONFIG_PATH:-}"
        # PHP 8.1 still references ERR_NUM_ERRORS, which OpenSSL 4 removed.
        # Keep the host library on older hosts, and fall back to the bundled
        # 1.1.1 compatibility build only where the host headers cannot work.
        if [ "$version" = 8.0 ] ||
            { [ "$version" = 8.1 ] && [ "$host_openssl_major" -ge 4 ]; }; then
            export PKG_CONFIG_PATH="$compat/openssl/lib/pkgconfig:$PKG_CONFIG_PATH"
        fi
        export LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}"
        export DYLD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${DYLD_LIBRARY_PATH:-}"
        if ! CFLAGS="${CFLAGS:--O2 -std=gnu17}" CXXFLAGS="${CXXFLAGS:--std=c++17}" ./configure \
            --prefix="$prefix" --enable-fpm --disable-cgi --without-pear \
            --enable-mbstring --enable-intl --enable-bcmath --enable-soap \
            --enable-sockets --enable-exif --enable-opcache --enable-pcntl \
            --with-curl --with-openssl --with-iconv --with-zlib --with-zip \
            --with-pdo-mysql=mysqlnd --with-mysqli=mysqlnd \
            --with-pgsql --with-pdo-pgsql --with-pdo-sqlite --with-sqlite3 \
            --enable-gd --with-jpeg --with-freetype \
            > "$log_dir/$version-configure.log" 2>&1; then
            echo "PHP $version configure failed; log: $log_dir/$version-configure.log" >&2
            tail -n 40 "$log_dir/$version-configure.log" >&2
            exit 1
        fi
        # Older intl configure rules append C++11 after CXXFLAGS. Current
        # ICU headers require C++17, so normalize the generated compile rules.
        python3 - <<'PY'
from pathlib import Path
path = Path('Makefile')
path.write_text(path.read_text().replace('-std=c++11', '-std=c++17'))
PY
        if ! make -j "${LEAMP_BUILD_JOBS:-${LOCALWEB_BUILD_JOBS:-2}}" > "$log_dir/$version-make.log" 2>&1; then
            echo "PHP $version make failed; log: $log_dir/$version-make.log" >&2
            grep -n -m 20 -i 'error:' "$log_dir/$version-make.log" >&2 || true
            tail -n 60 "$log_dir/$version-make.log" >&2
            exit 1
        fi
        if ! make install > "$log_dir/$version-install.log" 2>&1; then
            echo "PHP $version make install failed; log: $log_dir/$version-install.log" >&2
            tail -n 40 "$log_dir/$version-install.log" >&2
            exit 1
        fi
    )
    build_phpredis "$version" "$prefix" "$log_dir"
    build_imagick "$version" "$prefix" "$log_dir"
    build_xdebug "$version" "$prefix" "$log_dir"
    printf 'https://www.php.net/distributions/php-%s.tar.xz sha256:%s\n' "$release" "$digest" > "$prefix/SOURCE"
    LD_LIBRARY_PATH="$compat/libxml/lib:$compat/openssl/lib:${LD_LIBRARY_PATH:-}" "$prefix/bin/php" -n -r "exit(PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION === '$version' ? 0 : 1);"
done < "$workspace/packaging/php-sources.txt"
