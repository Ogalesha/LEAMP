#!/bin/bash
# Packages the cross-built Windows binaries into a portable ZIP:
#   dist/leamp-<version>-windows-x86_64.zip
set -euo pipefail

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || {
    echo "Could not determine the LEAMP version from Cargo.toml" >&2
    exit 2
}

target=x86_64-pc-windows-msvc
bin_dir="${CARGO_TARGET_DIR:-target}/$target/release"
for binary in leamp leampd leamp-gateway leamp-helper leamp-gui leamp-mcp; do
    [ -x "$bin_dir/$binary.exe" ] || {
        echo "missing binary: $bin_dir/$binary.exe" >&2
        exit 2
    }
done

mkdir -p dist
out="dist/leamp-$version-windows-x86_64.zip"
rm -f "$out"

python3 - "$bin_dir" "$out" "$version" <<'PY'
import sys
import zipfile
from pathlib import Path

bin_dir, out, version = sys.argv[1], sys.argv[2], sys.argv[3]
prefix = f"leamp-{version}"
binaries = ["leamp", "leampd", "leamp-gateway", "leamp-helper", "leamp-gui", "leamp-mcp"]
# Temporary compatibility aliases for scripts written before the rename.
legacy_aliases = {
    "localweb": "leamp",
    "localwebd": "leampd",
    "localweb-gateway": "leamp-gateway",
    "localweb-helper": "leamp-helper",
    "localweb-gui": "leamp-gui",
    "localweb-mcp": "leamp-mcp",
}
extras = [
    (Path("README.md"), "README.md"),
    (Path("LICENSE"), "LICENSE"),
    (Path("assets/brand/leamp-icon.ico"), "leamp.ico"),
]

with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
    for binary in binaries:
        archive.write(Path(bin_dir) / f"{binary}.exe", f"{prefix}/{binary}.exe")
    for alias, binary in legacy_aliases.items():
        archive.write(Path(bin_dir) / f"{binary}.exe", f"{prefix}/{alias}.exe")
    for source, name in extras:
        if source.is_file():
            archive.write(source, f"{prefix}/{name}")
PY

test -s "$out"
echo "Packaged $out"
