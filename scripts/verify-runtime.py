#!/usr/bin/env python3
"""Reject incomplete or stale runtime payloads before creating release artifacts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

# Keep in sync with scripts/stage-runtime.py and
# leamp_core::runtime::INSTALLED_RUNTIME_ROOT. The staged payload keeps its
# installed location in php.ini while the package is assembled elsewhere.
INSTALLED_ROOT = "/usr/lib/leamp/runtime"
LEGACY_ROOT = "/usr/lib/localweb"
PHP_VERSIONS = [f"8.{minor}" for minor in range(6)]


def runtime_env(version=None):
    """Prepend the staged private libraries to the loader search path."""
    paths = [str(root / "lib")]
    if version is not None:
        paths.insert(0, str(root / f"php/{version}/lib"))
    existing = os.environ.get("LD_LIBRARY_PATH")
    if existing:
        paths.append(existing)
    return os.environ | {
        "LD_LIBRARY_PATH": ":".join(paths),
        "MAGICK_CONFIGURE_PATH": str(root / "imagemagick/config"),
        "MAGICK_CODER_MODULE_PATH": str(root / "imagemagick/modules/coders"),
        "MAGICK_FILTER_MODULE_PATH": str(root / "imagemagick/modules/filters"),
    }


def ini_directive(ini, name):
    """Return active values for one php.ini directive."""
    values = []
    for line in ini.splitlines():
        stripped = line.strip()
        if not stripped or stripped.startswith(";") or "=" not in stripped:
            continue
        key, value = stripped.split("=", 1)
        if key.strip() == name:
            values.append(value.strip())
    return values


def without_ini_directive(ini, name):
    """Remove active assignments for one php.ini directive."""
    kept = []
    for line in ini.splitlines():
        stripped = line.strip()
        if stripped and not stripped.startswith(";") and "=" in stripped:
            key, _ = stripped.split("=", 1)
            if key.strip() == name:
                continue
        kept.append(line)
    return "\n".join(kept)


parser = argparse.ArgumentParser()
parser.add_argument("root", type=Path)
parser.add_argument("--all-php", action="store_true")
args = parser.parse_args()
root = args.root.resolve()
manifest = json.loads((root / "runtime-manifest.json").read_text())
for component in manifest["components"]:
    assert len(component["sha256"]) == 64, component
    name = component["name"]
    primary = f"php/{name[4:]}/bin/php" if name.startswith("php-") else {"nginx": "nginx/sbin/nginx", "apache": "apache/bin/apache2", "node": "node/bin/node", "mysql": "mysql/bin/mysqld", "mariadb": "mariadb/bin/mariadbd", "postgres": "postgres/bin/postgres", "redis": "redis/bin/redis-server", "composer": "composer/2/composer.phar", "mailpit": "mailpit/bin/mailpit"}[name]
    assert hashlib.sha256((root / primary).read_bytes()).hexdigest() == component["sha256"], f"Manifest hash mismatch: {name}"
bundled_versions = [component["name"][4:] for component in manifest["components"] if component["name"].startswith("php-")]
if args.all_php:
    versions = PHP_VERSIONS
    missing = [version for version in versions if version not in bundled_versions]
    assert not missing, f"Manifest is missing PHP components: {', '.join(missing)}"
else:
    versions = [version for version in PHP_VERSIONS if version in bundled_versions]
assert "8.5" in versions, "The runtime must include PHP 8.5"
required = ["nginx/sbin/nginx", "apache/bin/apache2", "mariadb/bin/mariadbd", "mariadb/bin/mariadb-install-db", "mariadb/bin/mariadb", "mariadb/bin/mariadb-dump", "mariadb/libexec/mariadbd", "mysql/bin/mysqld", "mysql/bin/mysql", "mysql/bin/mysqldump", "postgres/bin/postgres", "postgres/bin/initdb", "postgres/bin/psql", "postgres/bin/pg_dump", "postgres/bin/pg_restore", "postgres/share/postgres.bki", "redis/bin/redis-server", "redis/bin/redis-cli", "mailpit/bin/mailpit", "node/bin/node", "node/npm/bin/npm-cli.js", "node/npm/bin/npx-cli.js", "composer/2/composer.phar", "imagemagick/config/colors.xml", "imagemagick/config/delegates.xml", "imagemagick/config/policy.xml", "imagemagick/config/type.xml", "imagemagick/modules/coders/png.so", "imagemagick/modules/coders/png.la", "imagemagick/modules/coders/jpeg.so", "imagemagick/modules/coders/jpeg.la"]
for version in versions:
    required.extend([f"php/{version}/bin/php", f"php/{version}/sbin/php-fpm", f"php/{version}/etc/php.ini", f"php/{version}/lib/extensions/imagick.so", f"php/{version}/lib/extensions/xdebug.so"])
for path in required:
    assert (root / path).is_file(), f"Missing runtime file: {path}"
for version in versions:
    ini = (root / f"php/{version}/etc/php.ini").read_text()
    expected_extension_dir = f"{INSTALLED_ROOT}/php/{version}/lib/extensions"
    extension_dirs = ini_directive(ini, "extension_dir")
    assert extension_dirs == [expected_extension_dir], f"Stale PHP {version} php.ini: expected extension_dir={expected_extension_dir}, found {extension_dirs}"
    assert LEGACY_ROOT not in ini, f"Legacy localweb runtime path in PHP {version} php.ini"
    # Override only the temporary extension path to exercise the staged files
    # before the package is installed in its fixed native location.
    staged_ini = without_ini_directive(ini, "extension_dir")
    with tempfile.NamedTemporaryFile(mode="w", suffix=".ini") as config:
        config.write(staged_ini + f"\nextension_dir={root}/php/{version}/lib/extensions\n")
        config.flush()
        result = subprocess.run([str(root / f"php/{version}/bin/php"), "-n", "-c", config.name, "-r", "echo PHP_MAJOR_VERSION,'.',PHP_MINOR_VERSION,PHP_EOL; foreach(['pdo_mysql','pdo_pgsql','pdo_sqlite','mbstring','curl','intl','dom','zip','gd','bcmath','redis','imagick','xdebug'] as $m) { if (!extension_loaded($m)) {fwrite(STDERR, $m.' missing'); exit(1);} } if (!function_exists('xdebug_info') || !str_contains((string) ini_get('xdebug.mode'), 'debug') || !str_contains((string) ini_get('xdebug.mode'), 'develop')) { fwrite(STDERR, 'xdebug not active'); exit(1); } try { $im = new Imagick(); $im->newImage(8, 8, new ImagickPixel('#123456'), 'png'); $im->setImageFormat('jpeg'); $blob = $im->getImageBlob(); $copy = new Imagick(); $copy->readImageBlob($blob); if ($copy->getImageWidth() !== 8 || $copy->getImageHeight() !== 8) { fwrite(STDERR, 'imagick roundtrip failed'); exit(1); } } catch (Throwable $e) { fwrite(STDERR, $e->getMessage()); exit(1); }"], text=True, capture_output=True, env=runtime_env(version))
        with tempfile.NamedTemporaryFile(mode="w", suffix=".php") as script:
            script.write("<?php xdebug_start_code_coverage(XDEBUG_CC_UNUSED | XDEBUG_CC_DEAD_CODE); $x = 1 + 1; $data = xdebug_get_code_coverage(); exit(isset($data[__FILE__]) ? 0 : 1);\n")
            script.flush()
            coverage = subprocess.run([str(root / f"php/{version}/bin/php"), "-n", "-c", config.name, script.name], text=True, capture_output=True, env=runtime_env(version) | {"XDEBUG_MODE": "coverage"})
    assert result.returncode == 0, f"PHP {version} verification failed: {result.stderr.strip() or result.stdout.strip()}"
    assert not result.stderr.strip(), f"PHP {version} emitted startup warnings: {result.stderr.strip()}"
    assert result.stdout.strip() == version, result.stdout
    assert coverage.returncode == 0, f"PHP {version} Xdebug coverage verification failed: {coverage.stderr.strip() or coverage.stdout.strip()}"
subprocess.check_call([str(root / "node/bin/node"), str(root / "node/npm/bin/npm-cli.js"), "--version"], env=runtime_env())
subprocess.check_call([str(root / "node/bin/node"), str(root / "node/npm/bin/npx-cli.js"), "--version"], env=runtime_env())
print(f"Runtime verified: {manifest['target']}, PHP {', '.join(versions)}")
