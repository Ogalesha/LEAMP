#!/usr/bin/env python3
"""Make a stable GitHub release use LEAMP branding and current installer names."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

EXPECTED_SUFFIX = "SHA256SUMS"


def gh(*args):
    result = subprocess.run(["gh", *args], text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(result.stderr.strip()[-3000:])
    return result.stdout.strip()


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def select_installers(source, version):
    escaped = re.escape(version)
    patterns = (
        (rf"leamp_{escaped}_amd64\.deb", "Ubuntu 26.04"),
        (rf"leamp-{escaped}-\d+-x86_64\.pkg\.tar\.zst", "Arch / Omarchy"),
        (rf"leamp-{escaped}-macos-universal\.pkg", "macOS 12+"),
        (rf"leamp-{escaped}-windows-x86_64\.zip", "Windows 10/11"),
    )
    files = [path for path in Path(source).rglob("*") if path.is_file()]
    selected = []
    for pattern, label in patterns:
        matches = [path for path in files if re.fullmatch(pattern, path.name)]
        if len(matches) != 1:
            raise ValueError(f"Expected one {label} installer, found {len(matches)}")
        path = matches[0]
        if path.is_symlink() or path.stat().st_size == 0:
            raise ValueError(f"Invalid installer: {path.name}")
        selected.append(path)
    return selected


def release_state(repository, tag):
    try:
        return json.loads(gh("api", f"repos/{repository}/releases/tags/{tag}"))
    except RuntimeError as error:
        if "404" in str(error) or "Not Found" in str(error):
            return None
        raise


def is_normalized(release, version, notes, selected):
    expected = {path.name for path in selected} | {EXPECTED_SUFFIX}
    assets = {asset["name"] for asset in release.get("assets", [])}
    return (
        release.get("name") == f"LEAMP {version}"
        and (release.get("body") or "").strip() == notes.strip()
        and assets == expected
        and not any("localweb" in name.lower() for name in assets)
    )


def sync(repository, tag, version, source, notes_path, create=False, dry_run=False):
    notes = notes_path.read_text()
    selected = select_installers(source, version)
    release = release_state(repository, tag)
    if release is None:
        if not create:
            print(f"Stable release {tag} does not exist; nothing to synchronize")
            return False
        if dry_run:
            print(f"Would create release {tag} as LEAMP {version}")
            return True
        gh(
            "release",
            "create",
            tag,
            "--repo",
            repository,
            "--verify-tag",
            "--title",
            f"LEAMP {version}",
            "--notes-file",
            str(notes_path),
        )
        release = release_state(repository, tag)
    if release is not None and is_normalized(release, version, notes, selected):
        print(f"Stable release {tag} already uses LEAMP branding")
        return False
    if dry_run:
        print(f"Would normalize release {tag} as LEAMP {version}")
        return True

    with tempfile.TemporaryDirectory() as temp:
        sums = Path(temp) / EXPECTED_SUFFIX
        lines = [f"{digest(path)}  {path.name}\n" for path in selected]
        sums.write_text("".join(sorted(lines)))
        gh(
            "release",
            "upload",
            tag,
            "--repo",
            repository,
            "--clobber",
            *[str(path) for path in selected],
        )
        expected = {path.name for path in selected} | {EXPECTED_SUFFIX}
        for asset in release.get("assets", []):
            if asset["name"] not in expected:
                gh(
                    "release",
                    "delete-asset",
                    tag,
                    asset["name"],
                    "--repo",
                    repository,
                    "--yes",
                )
        gh("release", "upload", tag, "--repo", repository, "--clobber", str(sums))
    gh(
        "release",
        "edit",
        tag,
        "--repo",
        repository,
        "--title",
        f"LEAMP {version}",
        "--notes-file",
        str(notes_path),
    )
    final = release_state(repository, tag)
    expected = {path.name for path in selected} | {EXPECTED_SUFFIX}
    if final is None or {asset["name"] for asset in final.get("assets", [])} != expected:
        raise ValueError(f"Stable release {tag} assets were not synchronized")
    print(f"Synchronized stable release {tag} as LEAMP {version}")
    return True


def main():
    default_version = None
    cargo = Path("Cargo.toml")
    if cargo.is_file():
        match = re.search(r'^version = "([^"]+)"', cargo.read_text(), re.MULTILINE)
        default_version = match[1] if match else None
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag")
    parser.add_argument("--version", default=default_version)
    parser.add_argument("--source", type=Path, default=Path("release-files"))
    parser.add_argument("--notes", type=Path, default=Path("CHANGELOG.md"))
    parser.add_argument("--create", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    if not args.version:
        raise ValueError("Could not determine the stable version")
    tag = args.tag or f"v{args.version}"
    repository = os.environ.get("GITHUB_REPOSITORY")
    if not repository:
        raise ValueError("GITHUB_REPOSITORY is required")
    sync(
        repository,
        tag,
        args.version,
        args.source,
        args.notes,
        create=args.create,
        dry_run=args.dry_run,
    )


if __name__ == "__main__":
    main()
