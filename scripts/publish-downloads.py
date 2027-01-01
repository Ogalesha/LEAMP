#!/usr/bin/env python3
"""Publish fixed download URLs from a successful, trusted main build."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time
import tempfile
import uuid

VERSION = r"(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)"
PACKAGES = (
    (rf"leamp_{VERSION}_amd64\.deb", "leamp-ubuntu-amd64.deb", "Ubuntu 26.04"),
    (rf"leamp-{VERSION}-\d+-x86_64\.pkg\.tar\.zst", "leamp-arch-x86_64.pkg.tar.zst", "Arch / Omarchy"),
    (rf"leamp-{VERSION}-macos-universal\.pkg", "leamp-macos-universal.pkg", "macOS 12+"),
    (rf"leamp-{VERSION}-windows-x86_64\.zip", "leamp-windows-x86_64.zip", "Windows 10/11"),
)
# Assets published before the product rename or before the older name
# normalization; keep recognizing them so a publication removes stale downloads
# instead of leaving them in the stable download namespace.
LEGACY_PATTERNS = (
    rf"LEAMP-{VERSION}\.pkg",
    r"LEAMP-macos-universal\.pkg",
    rf"LocalWeb-{VERSION}\.pkg",
    r"LocalWeb-macos-universal\.pkg",
    rf"localweb_{VERSION}_amd64\.deb",
    rf"localweb-{VERSION}-\d+-x86_64\.pkg\.tar\.zst",
    rf"localweb-{VERSION}-macos-universal\.pkg",
    rf"localweb-{VERSION}-windows-x86_64\.zip",
    r"localweb-ubuntu-amd64\.deb",
    r"localweb-arch-x86_64\.pkg\.tar\.zst",
    r"localweb-macos-universal\.pkg",
    r"localweb-windows-x86_64\.zip",
)
CURRENT_ASSETS = {alias for _, alias, _ in PACKAGES} | {"SHA256SUMS"}
REQUIRED_CHECKS = (".github/workflows/native-builds.yml", ".github/workflows/macos-smoke.yml")
COMMIT_SHA = re.compile(r"(?:[0-9a-f]{40}|[0-9a-f]{64})")


def valid_sha(value):
    """Accept Git SHA-1 and SHA-256 object IDs used by GitHub repositories."""
    return isinstance(value, str) and COMMIT_SHA.fullmatch(value) is not None


class NoVerifiedBuild(ValueError):
    """The first complete main build has not succeeded yet."""


def gh(*args):
    result = subprocess.run(["gh", *args], text=True, capture_output=True)
    if result.returncode:
        raise RuntimeError(result.stderr.strip()[-3000:])
    return result.stdout.strip()


def select_run(runs, repository):
    """Never publish PR, fork, failed, or non-main artifacts."""
    trusted = [run for run in runs if (
        run.get("event") == "push"
        and run.get("head_branch") == "main"
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
        and run.get("path") == ".github/workflows/native-builds.yml"
        and (run.get("head_repository") or {}).get("full_name") == repository
        and type(run.get("id")) is int and run["id"] > 0
        and valid_sha(run.get("head_sha"))
    )]
    if not trusted:
        raise NoVerifiedBuild("No successful main build is available")
    return max(trusted, key=lambda run: run["id"])


def digest(path):
    result = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(chunk)
    return result.hexdigest()


def release_checks_ready(runs, repository, sha, build_id, current_build=False, substituted=(),
                         native_macos_ok=False):
    trusted = [run for run in runs if (
        run.get("head_sha") == sha
        and (run.get("head_repository") or {}).get("full_name") == repository
        and (run.get("event") == "push"
             or (current_build and run.get("event") == "workflow_dispatch"
                 and run.get("id") == build_id
                 and run.get("path") == REQUIRED_CHECKS[0]))
        and (run.get("head_branch") == "main" or
             (current_build and run.get("id") == build_id and run.get("path") == REQUIRED_CHECKS[0]))
        and type(run.get("id")) is int and run["id"] > 0
    )]
    for workflow in REQUIRED_CHECKS:
        candidates = [run for run in trusted if run.get("path") == workflow]
        if not candidates:
            if workflow == REQUIRED_CHECKS[1] and native_macos_ok:
                print(f"::notice title=macOS smoke unavailable::No macOS smoke run exists for {sha}; "
                      f"using the native macOS build.", flush=True)
                continue
            return False
        run = max(candidates, key=lambda item: item["id"])
        if workflow == REQUIRED_CHECKS[0] and run["id"] != build_id:
            raise ValueError("A newer native run exists for this commit; retain the previous downloads")
        if current_build and workflow == REQUIRED_CHECKS[0] and run["status"] == "in_progress":
            # This job depends on every native build/test job. Publication is
            # the final job in its own workflow, so that workflow is not done yet.
            continue
        if run["status"] != "completed":
            return False
        if run.get("conclusion") != "success":
            if run["id"] in substituted:
                print(f"::notice title=macOS smoke unavailable::Run {run['id']} never started; "
                      f"using the native macOS build for {sha}.", flush=True)
                continue
            raise ValueError(f"Release blocked: {workflow} ended with {run.get('conclusion')}")
    return True


def runner_never_acquired(repository, run_id):
    """Whether a workflow run ended before any job ever started.

    GitHub can fail to acquire a hosted runner ("The job was not acquired by
    Runner of type hosted even after multiple attempts"); the job is then
    cancelled with no executed steps. That is an infrastructure outage, not a
    verdict on the commit.
    """
    jobs = json.loads(gh("api", f"repos/{repository}/actions/runs/{run_id}/jobs?per_page=100"))["jobs"]
    return bool(jobs) and all(
        job.get("conclusion") == "cancelled" and not job.get("steps") for job in jobs
    )


def native_macos_passed(repository, build_id):
    """Whether the native build already ran clippy, tests and a smoke on macOS."""
    jobs = json.loads(gh("api", f"repos/{repository}/actions/runs/{build_id}/jobs?per_page=100"))["jobs"]
    return any(
        job.get("name", "").startswith("macOS installer") and job.get("conclusion") == "success"
        for job in jobs
    )


def macos_smoke_substitute(repository, sha, runs, build_id):
    """Return the macOS smoke run id when its failure was runner acquisition.

    The native workflow compiles, lints, tests and smoke-tests the same commit
    on macOS. When the separate smoke workflow never got a runner, that native
    evidence is at least as strong, so publication may proceed instead of
    blocking every download until GitHub capacity recovers.
    """
    candidates = [run for run in runs if (
        run.get("head_sha") == sha
        and run.get("path") == REQUIRED_CHECKS[1]
        and type(run.get("id")) is int and run["id"] > 0
    )]
    if not candidates:
        return None
    run = max(candidates, key=lambda item: item["id"])
    # A re-run that is still pending must be awaited instead of being replaced
    # by an older, never-started attempt.
    if run.get("status") != "completed" or run.get("conclusion") not in ("cancelled", "failure"):
        return None
    if not runner_never_acquired(repository, run["id"]):
        return None
    if not native_macos_passed(repository, build_id):
        return None
    return run["id"]


def wait_for_release_checks(repository, sha, build_id):
    current_build = (os.environ.get("GITHUB_WORKFLOW") == "Native packages and acceptance"
                     and os.environ.get("GITHUB_RUN_ID") == str(build_id))
    native_macos = native_macos_passed(repository, build_id)
    for attempt in range(21):
        runs = json.loads(gh("api", f"repos/{repository}/actions/runs?head_sha={sha}&per_page=100"))
        workflow_runs = runs["workflow_runs"]
        substitute = macos_smoke_substitute(repository, sha, workflow_runs, build_id)
        substituted = (substitute,) if substitute else ()
        if release_checks_ready(workflow_runs, repository, sha, build_id, current_build, substituted,
                                native_macos_ok=native_macos):
            print(f"Required release checks passed for {sha}", flush=True)
            return
        if attempt < 20:
            print("Waiting for this commit's required release checks; previous downloads remain available", flush=True)
            time.sleep(30)
    raise ValueError("Release checks did not finish; retain the previous downloads")


def prepare(source, destination, repository, sha, run_id):
    if not valid_sha(sha) or run_id <= 0:
        raise ValueError("Invalid build identity")
    files = [path for path in source.rglob("*") if path.is_file()]
    selected = []
    for pattern, alias, label in PACKAGES:
        matches = [(path, re.fullmatch(pattern, path.name)) for path in files]
        matches = [(path, match) for path, match in matches if match]
        if len(matches) != 1:
            raise ValueError(f"Expected one {label} installer, found {len(matches)}")
        path, match = matches[0]
        if path.is_symlink() or path.stat().st_size == 0:
            raise ValueError(f"Invalid installer: {path.name}")
        selected.append((path, alias, label, match[1]))
    versions = {version for _, _, _, version in selected}
    if len(versions) != 1:
        raise ValueError("Installer versions do not match")
    destination.mkdir(exist_ok=False)
    checksums = []
    links = []
    for path, alias, label, _ in selected:
        target = destination / alias
        shutil.copyfile(path, target)
        checksums.append(f"{digest(target)}  {alias}\n")
        links.append(f"- [{label}](https://github.com/{repository}/releases/download/rolling/{alias})")
    (destination / "SHA256SUMS").write_text("".join(sorted(checksums)))
    notes = (
        f"Latest verified build from `main`: **{versions.pop()}**.\n\n"
        f"Source: [{sha}](https://github.com/{repository}/commit/{sha}) · "
        f"[Passed native build](https://github.com/{repository}/actions/runs/{run_id})\n\n"
        + "\n".join(links)
        + "\n\nThese download URLs stay the same across updates. This is a rolling pre-release; "
          "versioned stable releases, when published, remain available separately. Packages are unsigned. "
          "Verify downloads with [SHA256SUMS]"
        f"(https://github.com/{repository}/releases/download/rolling/SHA256SUMS).\n"
    )
    return notes


def obsolete_asset(name):
    patterns = [pattern for pattern, _, _ in PACKAGES] + list(LEGACY_PATTERNS)
    return name not in CURRENT_ASSETS and any(re.fullmatch(pattern, name) for pattern in patterns)


def move_legacy_assets(repository, release, sha):
    """Move pre-rename assets out of the stable download namespace.

    Release asset names are unique case-insensitively, so a legacy
    case-variant asset can block promoting the normalized alias (HTTP 422
    already_exists). Rename the legacy asset to a ``previous-*`` name that the
    cleanup after a successful publication removes.
    """
    aliases = {name.lower(): name for name in CURRENT_ASSETS}
    for asset in release["assets"]:
        name = asset["name"]
        alias = aliases.get(name.lower())
        if alias is None or alias == name:
            continue
        if not any(re.fullmatch(pattern, name) for pattern in LEGACY_PATTERNS):
            continue
        rename_asset(repository, asset["id"], f"previous-{sha[:12]}-{asset['id']}-{alias}")


JOURNAL = "leamp-publication.json"
# Journals written by releases before the product rename.
LEGACY_JOURNALS = ("localweb-publication.json",)
JOURNALS = (JOURNAL, *LEGACY_JOURNALS)


def release_state(repository):
    return json.loads(gh("api", f"repos/{repository}/releases/tags/rolling"))


def rename_asset(repository, asset_id, name):
    gh("api", "--method", "PATCH", f"repos/{repository}/releases/assets/{asset_id}", "-f", f"name={name}")


def set_source(repository, sha):
    gh("api", "--method", "PATCH", f"repos/{repository}/git/refs/tags/rolling", "-f", f"sha={sha}", "-F", "force=true")


def move_tag(repository, sha):
    """Point the rolling tag at the published commit when GitHub allows it.

    Some repositories reject tag updates from the workflow token with HTTP 403
    ("Resource not accessible by integration"). The release notes and the
    verified installers are the authoritative publication, so a refused move
    must not block the stable download URLs.
    """
    ref = json.loads(gh("api", f"repos/{repository}/git/ref/tags/rolling"))
    if ref["object"]["sha"] == sha:
        return True
    try:
        set_source(repository, sha)
    except RuntimeError as error:
        if "403" not in str(error):
            raise
        print(f"::warning title=Rolling tag not moved::The rolling tag stays at {ref['object']['sha']} "
              f"because GitHub refused the update; the release notes and downloads reference {sha}. "
              f"{str(error).strip()}", flush=True)
        return False
    return True


def set_notes(repository, release_id, body):
    gh("api", "--method", "PATCH", f"repos/{repository}/releases/{release_id}", "-f", f"body={body}")


def verify_asset(repository, asset, expected, directory):
    # GitHub computes digests server-side. Older assets can lack that field;
    # download those instead of assuming an upload succeeded intact.
    if asset.get("digest"):
        if asset["digest"] != f"sha256:{expected}":
            raise ValueError(f"Uploaded checksum mismatch: {asset['name']}")
    else:
        with tempfile.TemporaryDirectory(dir=directory) as temp:
            gh("release", "download", "rolling", "--repo", repository, "--pattern", asset["name"], "--dir", temp)
            if digest(Path(temp) / asset["name"]) != expected:
                raise ValueError(f"Downloaded checksum mismatch: {asset['name']}")


def clear_journal(repository, journal=JOURNAL):
    """Delete the durable journal, or move it aside when deletion fails.

    A retained journal blocks every later publication, because the next run
    uploads the same name. Some workflow tokens are refused asset deletion
    with HTTP 403 while they can still rename assets; transient 5xx failures
    can also happen after a publication committed. Renaming the journal out of
    the reserved namespace keeps the publisher live, and cleanup after a
    successful publication removes the stale copy. Failure to remove or move
    it is reported as a warning because the release itself is already verified.
    """
    try:
        gh("release", "delete-asset", "rolling", journal, "--repo", repository, "--yes")
        return
    except (RuntimeError, OSError) as error:
        try:
            release = release_state(repository)
            pending = next((asset for asset in release["assets"] if asset["name"] == journal), None)
            if pending is None:
                return
            stale = f"previous-{uuid.uuid4().hex[:12]}-{pending['id']}-{journal}"
            rename_asset(repository, pending["id"], stale)
        except (RuntimeError, OSError, ValueError) as cleanup_error:
            print(f"::warning title=Publication journal retained::Could not move {journal}. "
                  f"{str(error).strip()} {str(cleanup_error).strip()}", flush=True)
            return
        print(f"::warning title=Publication journal moved::Could not delete the journal; "
              f"renamed it to {stale}. {str(error).strip()}", flush=True)


def remove_asset(repository, name):
    """Delete a publication leftover without failing a verified publication."""
    try:
        gh("release", "delete-asset", "rolling", name, "--repo", repository, "--yes")
    except (RuntimeError, OSError) as error:
        print(f"::warning title=Asset retained::Could not remove {name}. {str(error).strip()}", flush=True)


def retained_previous_bundle(assets):
    """Return the newest complete previous bundle by original asset ids."""
    groups = {}
    for asset in assets:
        match = re.fullmatch(r"previous-([0-9a-f]{12})-(\d+)-(.+)", asset["name"])
        if match is None or match.group(3) not in CURRENT_ASSETS:
            continue
        groups.setdefault(match.group(1), []).append((int(match.group(2)), asset["name"]))
    if not groups:
        return set()
    newest = max(groups.values(), key=lambda entries: max(entry[0] for entry in entries))
    return {name for _, name in newest}


def cleanup_assets(repository, retained):
    """Remove obsolete and temporary assets without failing a verified release."""
    try:
        assets = release_state(repository)["assets"]
    except (RuntimeError, OSError, ValueError) as error:
        print(f"::warning title=Cleanup deferred::Could not read release assets. "
              f"{str(error).strip()}", flush=True)
        return
    for asset in assets:
        name = asset["name"]
        temporary = re.fullmatch(r"(?:candidate-[0-9a-f]{32}|previous-[0-9a-f]{12}-\d+)-(.+)", name)
        if obsolete_asset(name) or (temporary and (temporary[1] in CURRENT_ASSETS
                                                   or temporary[1] in JOURNALS
                                                   or obsolete_asset(temporary[1]))
                                    and name not in retained):
            remove_asset(repository, name)


def recover_publication(repository, release):
    pending = next((asset for asset in release["assets"] if asset["name"] in JOURNALS), None)
    if pending is None:
        return
    transaction = json.loads(gh("api", f"repos/{repository}/releases/assets/{pending['id']}", "-H", "Accept: application/octet-stream"))
    ids = {asset["id"] for asset in release["assets"]}
    if (not valid_sha(transaction.get("old_sha"))
            or not valid_sha(transaction.get("new_sha"))
            or {a["name"] for a in transaction["new_assets"]} != CURRENT_ASSETS
            or any(item["name"] not in CURRENT_ASSETS or item["id"] not in ids for item in transaction["old_assets"])
            or any(item["name"] not in CURRENT_ASSETS or item["id"] not in ids
                   or not re.fullmatch(r"candidate-[0-9a-f]{32}-" + re.escape(item["name"]), item["staged_name"])
                   for item in transaction["new_assets"])):
        raise ValueError("Invalid publication journal; retain the assets for manual recovery")
    current = {asset["id"]: asset for asset in release["assets"]}
    committed = (release["body"] == transaction["new_body"]
                 and all(current[item["id"]]["name"] == item["name"] for item in transaction["new_assets"]))
    if not committed:
        # Move candidates out of the public namespace before restoring old IDs.
        # Re-running this recovery after another interruption is idempotent.
        for item in transaction["new_assets"]:
            if current[item["id"]]["name"] != item["staged_name"]:
                rename_asset(repository, item["id"], item["staged_name"])
        for item in transaction["old_assets"]:
            if current[item["id"]]["name"] != item["name"]:
                rename_asset(repository, item["id"], item["name"])
        move_tag(repository, transaction["old_sha"])
        if release["body"] != transaction["old_body"]:
            set_notes(repository, release["id"], transaction["old_body"])
    else:
        with tempfile.TemporaryDirectory() as temp:
            for item in transaction["new_assets"]:
                verify_asset(repository, current[item["id"]], item["sha256"], Path(temp))
    clear_journal(repository, pending["name"])
    return committed


def publish(destination, notes_path, repository, sha):
    result = subprocess.run(["gh", "release", "view", "rolling", "--repo", repository, "--json", "id"],
                            text=True, capture_output=True)
    if result.returncode:
        if "release not found" not in result.stderr.lower() and "404" not in result.stderr:
            raise RuntimeError(result.stderr)
        gh("release", "create", "rolling", "--repo", repository, "--prerelease", "--latest=false", "--target", sha,
           "--title", "LEAMP — latest verified build", "--notes", "Preparing the first verified build.")
    recover_publication(repository, release_state(repository))
    release = release_state(repository)
    notes = notes_path.read_text()
    previous_run = re.search(r"/actions/runs/(\d+)", release.get("body") or "")
    next_run = re.search(r"/actions/runs/(\d+)", notes)
    if previous_run and (not next_run or int(next_run[1]) < int(previous_run[1])):
        raise ValueError("A newer build is already published; keep the current downloads")
    ref = json.loads(gh("api", f"repos/{repository}/git/ref/tags/rolling"))
    old_sha = ref["object"]["sha"]
    if (release.get("body") or "").strip() == notes.strip():
        cleanup_assets(repository, retained_previous_bundle(release["assets"]))
        print(f"::notice title=Downloads unchanged::Build {next_run[1] if next_run else '?'} is already published.",
              flush=True)
        return
    # GitHub refuses the normalized asset name while its case variant exists.
    move_legacy_assets(repository, release, old_sha)
    release = release_state(repository)
    transaction = {"old_sha": old_sha, "old_body": release.get("body") or "",
                   "new_sha": sha, "new_body": notes,
                   "old_assets": [{"id": a["id"], "name": a["name"]} for a in release["assets"] if a["name"] in CURRENT_ASSETS],
                   "new_assets": []}
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        staging = Path(temp)
        token = uuid.uuid4().hex
        # Stage and verify the whole bundle before changing a public URL.
        for name in sorted(CURRENT_ASSETS):
            staged_name = f"candidate-{token}-{name}"
            path = staging / staged_name
            os.link(destination / name, path)
            gh("release", "upload", "rolling", str(path), "--repo", repository)
        assets = {a["name"]: a for a in release_state(repository)["assets"]}
        for name in sorted(CURRENT_ASSETS):
            staged_name = f"candidate-{token}-{name}"
            asset = assets[staged_name]
            expected = digest(destination / name)
            verify_asset(repository, asset, expected, staging)
            transaction["new_assets"].append({"id": asset["id"], "name": name, "staged_name": staged_name, "sha256": expected})
        journal = staging / JOURNAL
        journal.write_text(json.dumps(transaction))
        gh("release", "upload", "rolling", str(journal), "--repo", repository)
        try:
            # SHA256SUMS is promoted after every installer. Metadata is committed
            # last. The durable journal can recover even a terminated runner.
            order = sorted(CURRENT_ASSETS - {"SHA256SUMS"}) + ["SHA256SUMS"]
            old = {a["name"]: a for a in transaction["old_assets"]}
            new = {a["name"]: a for a in transaction["new_assets"]}
            for name in order:
                if name in old:
                    rename_asset(repository, old[name]["id"], f"previous-{old_sha[:12]}-{old[name]['id']}-{name}")
                rename_asset(repository, new[name]["id"], name)
            public = {a["name"]: a for a in release_state(repository)["assets"]}
            for name in order:
                verify_asset(repository, public[name], new[name]["sha256"], staging)
            move_tag(repository, sha)
            set_notes(repository, release["id"], notes)
            # Read back the release notes before marking the transaction committed.
            # The rolling tag is best effort: some tokens may not move tags.
            final = release_state(repository)
            if final["body"] != notes:
                raise ValueError("Published release notes did not match the verified bundle")
        except BaseException as error:
            try:
                if recover_publication(repository, release_state(repository)):
                    return  # The server committed before its response was lost.
            except (ValueError, RuntimeError, OSError) as recovery:
                raise RuntimeError(f"Publication failed: {error}; recovery is pending: {recovery}. Previous assets and the recovery journal were retained.") from error
            raise
        clear_journal(repository)
    # Retain the immediately previous bundle. Remove only older transaction
    # leftovers and legacy installers after the new bundle is fully committed.
    retained = {f"previous-{old_sha[:12]}-{a['id']}-{a['name']}" for a in transaction["old_assets"]}
    cleanup_assets(repository, retained)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["select", "verify", "publish"])
    parser.add_argument("--source", type=Path, default=Path("release-files"))
    parser.add_argument("--destination", type=Path, default=Path("rolling-files"))
    args = parser.parse_args()
    repository = os.environ["GITHUB_REPOSITORY"]
    if args.command == "select":
        runs = json.loads(gh("api", f"repos/{repository}/actions/workflows/native-builds.yml/runs?branch=main&event=push&status=success&per_page=30"))
        try:
            run = select_run(runs["workflow_runs"], repository)
        except NoVerifiedBuild:
            print("::notice title=Downloads unchanged::No verified main build is available; keeping existing downloads.")
            return
        with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
            output.write(f"run_id={run['id']}\nsha={run['head_sha']}\n")
        print(f"Selected successful main build {run['id']} ({run['head_sha']})")
    else:
        sha = os.environ["BUILD_SHA"]
        build_id = int(os.environ["BUILD_RUN_ID"])
        if not valid_sha(sha) or build_id <= 0:
            raise ValueError("Invalid build identity")
        wait_for_release_checks(repository, sha, build_id)
        if args.command == "verify":
            return
        notes = prepare(args.source, args.destination, repository, sha, build_id)
        notes_path = args.destination.parent / "rolling-notes.md"
        notes_path.write_text(notes)
        publish(args.destination, notes_path, repository, sha)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, RuntimeError, OSError) as error:
        message = str(error).replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print(f"::error title=Download publication::{message}", flush=True)
        raise
