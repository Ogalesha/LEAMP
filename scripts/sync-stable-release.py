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
VERSION = r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?"
INSTALLER_VERSION_PATTERNS = (
    rf"leamp_({VERSION})_amd64\.deb",
    rf"leamp-({VERSION})-\d+-x86_64\.pkg\.tar\.zst",
    rf"leamp-({VERSION})-macos-universal\.pkg",
    rf"leamp-({VERSION})-windows-x86_64\.zip",
)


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


def detect_version(source):
    versions = set()
    for path in Path(source).rglob("*"):
        if not path.is_file():
            continue
        for pattern in INSTALLER_VERSION_PATTERNS:
            match = re.fullmatch(pattern, path.name)
            if match:
                versions.add(match.group(1))
                break
    if len(versions) != 1:
        found = ", ".join(sorted(versions)) or "none"
        raise ValueError(f"Expected one installer version in {source}, found {found}")
    return versions.pop()


def workspace_version():
    cargo = Path("Cargo.toml")
    if not cargo.is_file():
        return None
    match = re.search(r'^version = "([^"]+)"', cargo.read_text(), re.MULTILINE)
    return match[1] if match else None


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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag")
    parser.add_argument("--version")
    parser.add_argument("--source", type=Path, default=Path("release-files"))
    parser.add_argument("--notes", type=Path, default=Path("CHANGELOG.md"))
    parser.add_argument("--create", action="store_true")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    version = args.version
    if version is None:
        version = detect_version(args.source)
        workspace = workspace_version()
        if workspace is not None and workspace != version:
            print(
                f"::notice title=Stable release skipped::Published build is {version}, "
                f"workspace is {workspace}; keeping stable releases unchanged",
                flush=True,
            )
            return
    tag = args.tag or f"v{version}"
    repository = os.environ.get("GITHUB_REPOSITORY")
    if not repository:
        raise ValueError("GITHUB_REPOSITORY is required")
    sync(
        repository,
        tag,
        version,
        args.source,
        args.notes,
        create=args.create,
        dry_run=args.dry_run,
    )


if __name__ == "__main__":
    main()
