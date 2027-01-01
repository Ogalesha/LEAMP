#!/usr/bin/env python3
"""Regression checks for public download selection and publication."""

import importlib.util
import contextlib
import io
import json
import hashlib
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("publisher", Path(__file__).with_name("publish-downloads.py"))
publisher = importlib.util.module_from_spec(spec)
spec.loader.exec_module(publisher)
stable_spec = importlib.util.spec_from_file_location("stable_sync", Path(__file__).with_name("sync-stable-release.py"))
stable = importlib.util.module_from_spec(stable_spec)
stable_spec.loader.exec_module(stable)
REPOSITORY = "example/LocalWEB"
SHA = "a" * 40


class DownloadsTest(unittest.TestCase):
    def run_fixture(self, **changes):
        return dict(id=10, event="push", head_branch="main", status="completed", conclusion="success",
                    path=".github/workflows/native-builds.yml", head_sha=SHA,
                    head_repository={"full_name": REPOSITORY}) | changes

    def test_only_trusted_successful_main_runs_are_selected(self):
        good = self.run_fixture()
        for changes in [dict(event="pull_request"), dict(head_branch="feature"),
                        dict(status="in_progress"), dict(conclusion="failure"),
                        dict(head_repository={"full_name": "fork/LocalWEB"}),
                        dict(head_repository=None), dict(head_sha="bad"),
                        dict(path="unrelated.yml"), dict(id=True)]:
            with self.subTest(changes=changes):
                self.assertEqual(publisher.select_run([self.run_fixture(id=99) | changes, good], REPOSITORY), good)
                with self.assertRaises(ValueError):
                    publisher.select_run([self.run_fixture() | changes], REPOSITORY)
        latest = self.run_fixture(id=11)
        self.assertEqual(publisher.select_run([latest, good], REPOSITORY), latest)
        sha256 = "c" * 64
        self.assertTrue(publisher.valid_sha(sha256))
        self.assertFalse(publisher.valid_sha("c" * 41))
        self.assertFalse(publisher.valid_sha("c" * 63))
        self.assertEqual(
            publisher.select_run([self.run_fixture(id=12, head_sha=sha256)], REPOSITORY)["head_sha"],
            sha256,
        )

    def test_bootstrap_retains_downloads_until_a_verified_build_exists(self):
        output = io.StringIO()
        with patch.object(publisher, "gh", return_value=json.dumps({"workflow_runs": []})) as gh, \
             patch.dict(publisher.os.environ, {"GITHUB_REPOSITORY": REPOSITORY}), \
             patch("sys.argv", ["publish-downloads.py", "select"]), contextlib.redirect_stdout(output):
            publisher.main()
        self.assertEqual(gh.call_count, 1)
        self.assertIn("Downloads unchanged", output.getvalue())

    def checks_fixture(self):
        return [self.run_fixture(), self.run_fixture(id=11, path=publisher.REQUIRED_CHECKS[1])]

    def test_every_required_workflow_must_pass_for_the_same_commit(self):
        runs = self.checks_fixture()
        self.assertTrue(publisher.release_checks_ready(runs, REPOSITORY, SHA, 10))
        for changes in [dict(conclusion="failure"), dict(conclusion="cancelled"), dict(conclusion="timed_out")]:
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                publisher.release_checks_ready([runs[0], runs[1] | changes], REPOSITORY, SHA, 10)
        for changes in [dict(status="in_progress", conclusion=None), dict(head_sha="b"*40),
                        dict(head_repository={"full_name": "fork/LocalWEB"})]:
            with self.subTest(changes=changes):
                self.assertFalse(publisher.release_checks_ready([runs[0], runs[1] | changes], REPOSITORY, SHA, 10))
        self.assertFalse(publisher.release_checks_ready(runs[:1], REPOSITORY, SHA, 10))

    def test_only_the_current_native_publication_can_be_in_progress(self):
        native, mac = self.checks_fixture()
        native |= dict(status="in_progress", conclusion=None)
        self.assertTrue(publisher.release_checks_ready([native, mac], REPOSITORY, SHA, 10, True))
        self.assertFalse(publisher.release_checks_ready([native, mac], REPOSITORY, SHA, 10, False))
        with self.assertRaises(ValueError):
            publisher.release_checks_ready([native | dict(id=12), mac], REPOSITORY, SHA, 10, True)

    def test_manual_tag_dispatch_can_verify_its_native_run(self):
        native = self.run_fixture(event="workflow_dispatch", head_branch="v0.2.6",
                                  status="in_progress", conclusion=None)
        self.assertTrue(publisher.release_checks_ready(
            [native], REPOSITORY, SHA, 10, True, native_macos_ok=True))
        self.assertFalse(publisher.release_checks_ready(
            [native], REPOSITORY, SHA, 10, False, native_macos_ok=True))
        other = self.run_fixture(id=11, event="workflow_dispatch", head_branch="v0.2.6")
        self.assertFalse(publisher.release_checks_ready(
            [other], REPOSITORY, SHA, 10, True, native_macos_ok=True))

    def test_publication_wait_accepts_manual_tag_dispatch(self):
        native = self.run_fixture(event="workflow_dispatch", head_branch="v0.2.6",
                                  status="in_progress", conclusion=None)

        def gh(*args):
            url = args[1]
            if "actions/runs?head_sha=" in url:
                return json.dumps({"workflow_runs": [native]})
            if "actions/runs/10/jobs" in url:
                return json.dumps({"jobs": [{"name": "macOS installer (universal)",
                                             "conclusion": "success"}]})
            raise AssertionError(args)

        with patch.object(publisher, "gh", side_effect=gh), \
             patch.dict(publisher.os.environ, {"GITHUB_WORKFLOW": "Native packages and acceptance",
                                               "GITHUB_RUN_ID": "10"}), \
             patch.object(publisher.time, "sleep") as sleep:
            publisher.wait_for_release_checks(REPOSITORY, SHA, 10)
        sleep.assert_not_called()

    def test_missing_macos_smoke_run_requires_native_macos_evidence(self):
        native = self.run_fixture()
        self.assertTrue(publisher.release_checks_ready(
            [native], REPOSITORY, SHA, 10, False, (), native_macos_ok=True))
        self.assertFalse(publisher.release_checks_ready(
            [native], REPOSITORY, SHA, 10, False, (), native_macos_ok=False))

    def test_runner_never_acquired_requires_an_unstarted_cancelled_job(self):
        def gh_for(payload):
            return lambda *args: json.dumps(payload)

        with patch.object(publisher, "gh", side_effect=gh_for(
                {"jobs": [{"conclusion": "cancelled", "steps": []}]})):
            self.assertTrue(publisher.runner_never_acquired(REPOSITORY, 11))
        with patch.object(publisher, "gh", side_effect=gh_for(
                {"jobs": [{"conclusion": "failure", "steps": [{"name": "checkout"}]}]})):
            self.assertFalse(publisher.runner_never_acquired(REPOSITORY, 11))
        with patch.object(publisher, "gh", side_effect=gh_for({"jobs": []})):
            self.assertFalse(publisher.runner_never_acquired(REPOSITORY, 11))

    def test_macos_runner_outage_uses_native_macos_evidence(self):
        native, mac = self.checks_fixture()
        mac |= dict(conclusion="failure")
        runs = [native, mac]
        jobs = {
            "actions/runs/10/jobs": {"jobs": [{"name": "macOS installer (universal)", "conclusion": "success"}]},
            "actions/runs/11/jobs": {"jobs": [{"conclusion": "cancelled", "steps": []}]},
        }

        def gh(*args):
            for needle, payload in jobs.items():
                if needle in args[1]:
                    return json.dumps(payload)
            raise AssertionError(args)

        with patch.object(publisher, "gh", side_effect=gh):
            self.assertEqual(publisher.macos_smoke_substitute(REPOSITORY, SHA, runs, 10), 11)
            self.assertTrue(publisher.release_checks_ready(runs, REPOSITORY, SHA, 10, False, (11,)))
            with self.assertRaises(ValueError):
                publisher.release_checks_ready(runs, REPOSITORY, SHA, 10, False, ())
            # A different run id cannot be substituted.
            with self.assertRaises(ValueError):
                publisher.release_checks_ready(runs, REPOSITORY, SHA, 10, False, (99,))
            # A pending re-run must be awaited, not bypassed by the old attempt.
            rerun = mac | dict(id=12, status="in_progress", conclusion=None)
            self.assertIsNone(publisher.macos_smoke_substitute(REPOSITORY, SHA, [native, mac, rerun], 10))
        jobs["actions/runs/10/jobs"] = {"jobs": [{"name": "macOS installer (universal)", "conclusion": "failure"}]}
        with patch.object(publisher, "gh", side_effect=gh):
            self.assertIsNone(publisher.macos_smoke_substitute(REPOSITORY, SHA, runs, 10))
        jobs["actions/runs/10/jobs"] = {"jobs": [{"name": "macOS installer (universal)", "conclusion": "success"}]}
        jobs["actions/runs/11/jobs"] = {"jobs": [{"name": "Workspace compiles on Darwin", "conclusion": "failure",
                                                  "steps": [{"name": "Workspace compiles on Darwin", "conclusion": "failure"}]}]}
        with patch.object(publisher, "gh", side_effect=gh):
            self.assertIsNone(publisher.macos_smoke_substitute(REPOSITORY, SHA, runs, 10))

    def test_publication_wait_accepts_a_macos_runner_outage(self):
        native, mac = self.checks_fixture()
        mac |= dict(conclusion="failure")

        def gh(*args):
            url = args[1]
            if "actions/runs?head_sha=" in url:
                return json.dumps({"workflow_runs": [native, mac]})
            if "actions/runs/10/jobs" in url:
                return json.dumps({"jobs": [{"name": "macOS installer (universal)", "conclusion": "success"}]})
            if "actions/runs/11/jobs" in url:
                return json.dumps({"jobs": [{"conclusion": "cancelled", "steps": []}]})
            raise AssertionError(args)

        with patch.object(publisher, "gh", side_effect=gh), patch.object(publisher.time, "sleep") as sleep:
            publisher.wait_for_release_checks(REPOSITORY, SHA, 10)
        sleep.assert_not_called()

    def test_publication_wait_accepts_a_deleted_macos_run(self):
        native = self.run_fixture()

        def gh(*args):
            url = args[1]
            if "actions/runs?head_sha=" in url:
                return json.dumps({"workflow_runs": [native]})
            if "actions/runs/10/jobs" in url:
                return json.dumps({"jobs": [{"name": "macOS installer (universal)", "conclusion": "success"}]})
            raise AssertionError(args)

        with patch.object(publisher, "gh", side_effect=gh), patch.object(publisher.time, "sleep") as sleep:
            publisher.wait_for_release_checks(REPOSITORY, SHA, 10)
        sleep.assert_not_called()

    def make_installers(self, root, version="0.1.3"):
        names = [f"leamp_{version}_amd64.deb", f"leamp-{version}-1-x86_64.pkg.tar.zst",
                 f"leamp-{version}-macos-universal.pkg", f"leamp-{version}-windows-x86_64.zip"]
        for index, name in enumerate(names):
            folder = root / str(index)
            folder.mkdir(parents=True)
            (folder / name).write_bytes(f"installer-{index}".encode())
        return list(root.rglob("*.*"))

    def test_fixed_urls_have_matching_checksums_and_build_identity(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input")
            notes = publisher.prepare(root / "input", root / "output", REPOSITORY, SHA, 123)
            self.assertEqual({p.name for p in (root / "output").iterdir()}, publisher.CURRENT_ASSETS)
            for line in (root / "output/SHA256SUMS").read_text().splitlines():
                checksum, name = line.split("  ")
                self.assertEqual(checksum, publisher.digest(root / "output" / name))
                self.assertIn(f"/rolling/{name}", notes)
            self.assertIn(SHA, notes)
            self.assertIn("/actions/runs/123", notes)

    def test_sha256_repository_commit_is_accepted_for_preparation(self):
        sha256 = "d" * 64
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input")
            notes = publisher.prepare(root / "input", root / "output", REPOSITORY, sha256, 123)
            self.assertIn(sha256, notes)
            self.assertTrue((root / "output/SHA256SUMS").is_file())

    def run_stable_main(self, *arguments, workspace):
        calls = []
        def fake_sync(*args, **kwargs):
            calls.append((args, kwargs))
            return False
        with patch.object(stable, "sync", side_effect=fake_sync), \
             patch.object(stable, "workspace_version", return_value=workspace), \
             patch.dict(stable.os.environ, {"GITHUB_REPOSITORY": REPOSITORY}), \
             patch("sys.argv", ["sync-stable-release.py", *arguments]), \
             contextlib.redirect_stdout(io.StringIO()) as output:
            stable.main()
        return calls, output.getvalue()

    def test_stable_sync_detects_installer_version_and_rejects_ambiguity(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input", "0.1.11")
            self.assertEqual(stable.detect_version(root / "input"), "0.1.11")
            self.assertEqual(len(stable.select_installers(root / "input", "0.1.11")), 4)
            empty = root / "empty"
            empty.mkdir()
            with self.assertRaises(ValueError):
                stable.detect_version(empty)
            mixed = root / "mixed"
            self.make_installers(mixed, "0.1.11")
            (mixed / "0" / "leamp_0.1.12_amd64.deb").write_bytes(b"mixed")
            with self.assertRaises(ValueError):
                stable.detect_version(mixed)

    def test_only_the_tag_release_job_publishes_stable_releases(self):
        workflows = Path(__file__).resolve().parents[1] / ".github" / "workflows"
        publish = (workflows / "publish-downloads.yml").read_text()
        native = (workflows / "native-builds.yml").read_text()
        self.assertNotIn("sync-stable-release", publish)
        self.assertIn("sync-stable-release.py --version", native)
        self.assertIn("--create", native)

    def test_stable_sync_uses_artifact_version_when_workspace_matches(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input", "0.1.11")
            notes = root / "CHANGELOG.md"
            notes.write_text("notes")
            calls, _ = self.run_stable_main(
                "--source", str(root / "input"), "--notes", str(notes), workspace="0.1.11")
            self.assertEqual(len(calls), 1)
            args, kwargs = calls[0]
            self.assertEqual(args, (REPOSITORY, "v0.1.11", "0.1.11", root / "input", notes))
            self.assertEqual(kwargs, {"create": False, "dry_run": False})

    def test_stable_sync_skips_when_published_build_differs_from_workspace(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input", "0.1.11")
            notes = root / "CHANGELOG.md"
            notes.write_text("notes")
            calls, output = self.run_stable_main(
                "--source", str(root / "input"), "--notes", str(notes), workspace="0.2.1")
            self.assertEqual(calls, [])
            self.assertIn("Stable release skipped", output)
            self.assertIn("0.1.11", output)
            self.assertIn("0.2.1", output)

    def test_stable_sync_honours_explicit_version_and_tag(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            self.make_installers(root / "input", "0.1.11")
            notes = root / "CHANGELOG.md"
            notes.write_text("notes")
            calls, _ = self.run_stable_main(
                "--version", "0.1.11", "--tag", "v0.1.11",
                "--source", str(root / "input"), "--notes", str(notes), workspace="0.2.1")
            self.assertEqual(len(calls), 1)
            args, kwargs = calls[0]
            self.assertEqual(args[:3], (REPOSITORY, "v0.1.11", "0.1.11"))
            self.assertEqual(kwargs, {"create": False, "dry_run": False})

    def test_incomplete_duplicate_empty_and_mixed_installers_are_rejected(self):
        for mode in ("missing", "duplicate", "empty", "mixed"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                files = self.make_installers(root / "input")
                first = files[0]
                if mode == "missing":
                    first.unlink()
                elif mode == "duplicate":
                    (first.parent / ("duplicate")).mkdir()
                    (first.parent / "duplicate" / first.name).write_bytes(b"duplicate")
                elif mode == "empty":
                    first.write_bytes(b"")
                else:
                    first.rename(first.with_name(first.name.replace("0.1.3", "0.1.4")))
                with self.assertRaises(ValueError):
                    publisher.prepare(root / "input", root / "output", REPOSITORY, SHA, 123)
                self.assertFalse((root / "output").exists())

    def test_cleanup_preserves_current_and_unrelated_assets(self):
        for name in publisher.CURRENT_ASSETS | {"notes.txt", "another-app.zip"}:
            self.assertFalse(publisher.obsolete_asset(name), name)
        for name in ["leamp_0.1.2_amd64.deb", "leamp-0.1.2-macos-universal.pkg",
                     "LEAMP-0.1.2.pkg", "LEAMP-macos-universal.pkg",
                     "leamp-0.1.2-1-x86_64.pkg.tar.zst", "leamp-0.1.2-windows-x86_64.zip",
                     "LocalWeb-0.1.2.pkg", "LocalWeb-macos-universal.pkg",
                     "localweb_0.1.2_amd64.deb", "localweb-0.1.2-1-x86_64.pkg.tar.zst",
                     "localweb-0.1.2-macos-universal.pkg", "localweb-0.1.2-windows-x86_64.zip",
                     "localweb-ubuntu-amd64.deb", "localweb-arch-x86_64.pkg.tar.zst",
                     "localweb-macos-universal.pkg", "localweb-windows-x86_64.zip"]:
            self.assertTrue(publisher.obsolete_asset(name), name)

    def publication_fixture(self, root, legacy_macos=False):
        self.make_installers(root / "input")
        notes = publisher.prepare(root / "input", root / "output", REPOSITORY, SHA, 123)
        (root / "notes.md").write_text(notes)
        return FakeRelease(legacy_macos=legacy_macos), root / "output", root / "notes.md"

    def test_legacy_asset_name_does_not_block_the_normalized_download(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp), legacy_macos=True)
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_bundle(self, output, SHA, notes.read_text())
            names = remote.by_name()
            self.assertNotIn("LEAMP-macos-universal.pkg", names)
            self.assertNotIn("localweb-macos-universal.pkg", names)
            self.assertIn("leamp-macos-universal.pkg", names)
            self.assertNotIn(publisher.JOURNAL, names)

    def test_refused_tag_move_still_publishes_the_downloads(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.tag_blocked = True
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), \
                 patch("sys.stdout", new_callable=io.StringIO) as output_stream:
                publisher.publish(output, notes, REPOSITORY, SHA)
            self.assertIn("Rolling tag not moved", output_stream.getvalue())
            remote.assert_bundle(self, output, SHA, notes.read_text(), tag=False)
            self.assertNotIn(publisher.JOURNAL, remote.by_name())

    def test_recovery_does_not_need_the_tag_move(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.tag_blocked = True
            remote.fail = ("rename", 4, "after")
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), self.assertRaises(RuntimeError):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_previous(self)
            self.assertNotIn(publisher.JOURNAL, remote.by_name())

    def stage_stuck_publication(self, remote, journal=None):
        token = "1" * 32
        transaction = {
            "old_sha": remote.sha, "old_body": remote.old_body,
            "new_sha": "c" * 40, "new_body": "Staged notes /actions/runs/77",
            "old_assets": [{"id": asset["id"], "name": asset["name"]}
                           for asset in remote.assets.values() if asset["name"] in publisher.CURRENT_ASSETS],
            "new_assets": [],
        }
        for name in sorted(publisher.CURRENT_ASSETS):
            staged = f"candidate-{token}-{name}"
            remote.add(staged, b"staged")
            transaction["new_assets"].append({"id": remote.sequence, "name": name, "staged_name": staged,
                                              "sha256": hashlib.sha256(b"staged").hexdigest()})
        remote.add(journal or publisher.JOURNAL, json.dumps(transaction).encode())

    def test_stuck_journal_and_legacy_asset_recover_before_promotion(self):
        for journal in (None, publisher.LEGACY_JOURNALS[0]):
            with self.subTest(journal=journal), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                remote, output, notes = self.publication_fixture(root, legacy_macos=True)
                self.stage_stuck_publication(remote, journal)
                with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                    publisher.publish(output, notes, REPOSITORY, SHA)
                remote.assert_bundle(self, output, SHA, notes.read_text())
                names = remote.by_name()
                self.assertNotIn(publisher.JOURNAL, names)
                self.assertNotIn(publisher.LEGACY_JOURNALS[0], names)
                self.assertFalse(any(name.startswith("candidate-") for name in names))
                self.assertNotIn("LEAMP-macos-universal.pkg", names)
                self.assertNotIn("localweb-macos-universal.pkg", names)

    def test_refused_deletion_moves_the_journal_aside(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.block_delete = True
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), \
                 patch("sys.stdout", new_callable=io.StringIO) as output_stream:
                publisher.publish(output, notes, REPOSITORY, SHA)
            names = remote.by_name()
            self.assertNotIn(publisher.JOURNAL, names)
            self.assertTrue(any(name.endswith("-" + publisher.JOURNAL) for name in names))
            self.assertIn("Publication journal moved", output_stream.getvalue())
            remote.assert_bundle(self, output, SHA, notes.read_text())

    def test_blocked_deletion_recovers_a_stuck_publication(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp), legacy_macos=True)
            self.stage_stuck_publication(remote)
            remote.block_delete = True
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_bundle(self, output, SHA, notes.read_text())
            names = remote.by_name()
            self.assertNotIn(publisher.JOURNAL, names)
            self.assertEqual(sum(name.endswith("-" + publisher.JOURNAL) for name in names), 2)

    def test_promotion_preserves_previous_bundle_and_unrelated_assets(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_bundle(self, output, SHA, notes.read_text())
            self.assertNotIn(publisher.JOURNAL, remote.by_name())
            self.assertEqual(sum(name.startswith("previous-") for name in remote.by_name()), 5)
            self.assertIn("notes.txt", remote.by_name())

    def test_republishing_the_same_verified_build_is_a_no_op(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
                before = {asset["name"]: asset["id"] for asset in remote.assets.values()}
                publisher.publish(output, notes, REPOSITORY, SHA)
                after = {asset["name"]: asset["id"] for asset in remote.assets.values()}
            self.assertEqual(before, after)
            remote.assert_bundle(self, output, SHA, notes.read_text())

    def test_noop_republish_cleans_stale_leftovers_and_keeps_previous_bundle(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
                remote.add("candidate-" + "a" * 32 + "-SHA256SUMS", b"stale")
                remote.add("leamp_0.1.0_amd64.deb", b"old")
                previous = sorted(name for name in remote.by_name() if name.startswith("previous-"))
                publisher.publish(output, notes, REPOSITORY, SHA)
            names = remote.by_name()
            self.assertEqual(sorted(name for name in names if name.startswith("previous-")), previous)
            self.assertFalse(any(name.startswith("candidate-") or name == "leamp_0.1.0_amd64.deb" for name in names))
            remote.assert_bundle(self, output, SHA, notes.read_text())

    def test_retained_previous_bundle_keeps_only_the_newest_group(self):
        assets = [
            {"name": "previous-aaaaaaaaaaaa-10-leamp-ubuntu-amd64.deb"},
            {"name": "previous-bbbbbbbbbbbb-99-leamp-ubuntu-amd64.deb"},
            {"name": "previous-bbbbbbbbbbbb-98-SHA256SUMS"},
            {"name": "previous-cccccccccccc-120-leamp-publication.json"},
        ]
        retained = publisher.retained_previous_bundle(assets)
        self.assertEqual(retained, {
            "previous-bbbbbbbbbbbb-99-leamp-ubuntu-amd64.deb",
            "previous-bbbbbbbbbbbb-98-SHA256SUMS",
        })

    def test_post_publication_cleanup_errors_warn_after_success(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.delete_error = "gh: HTTP 500"
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), \
                 patch("sys.stdout", new_callable=io.StringIO) as output_stream:
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_bundle(self, output, SHA, notes.read_text())
            output = output_stream.getvalue()
            self.assertIn("Publication journal moved", output)
            self.assertIn("Asset retained", output)
            self.assertTrue(any(name.endswith("-" + publisher.JOURNAL) for name in remote.by_name()))

    def test_cleanup_state_read_errors_are_warnings(self):
        with patch.object(publisher, "release_state", side_effect=RuntimeError("gh: HTTP 500")), \
             patch.object(publisher, "gh", side_effect=RuntimeError("gh: HTTP 500")), \
             patch("sys.stdout", new_callable=io.StringIO) as output_stream:
            publisher.clear_journal(REPOSITORY)
            publisher.cleanup_assets(REPOSITORY, set())
        output = output_stream.getvalue()
        self.assertIn("Publication journal retained", output)
        self.assertIn("Cleanup deferred", output)

    def test_failed_staging_never_changes_public_downloads(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.fail = ("upload", 3, "after")
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), self.assertRaises(RuntimeError):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_previous(self)
            self.assertNotIn(publisher.JOURNAL, remote.by_name())

    def test_every_partial_rename_and_source_failure_is_recovered(self):
        for event, count, timing in [("rename", n, when) for n in range(1, 11) for when in ("before", "after")] + [("source", 1, when) for when in ("before", "after")] + [("notes", 1, "before")]:
            with self.subTest(event=event, count=count, timing=timing), tempfile.TemporaryDirectory() as temp:
                remote, output, notes = self.publication_fixture(Path(temp))
                remote.fail = (event, count, timing)
                with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), self.assertRaises(RuntimeError):
                    publisher.publish(output, notes, REPOSITORY, SHA)
                remote.assert_previous(self)
                self.assertNotIn(publisher.JOURNAL, remote.by_name())

    def test_durable_journal_recovers_after_a_runner_is_lost(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            recover = publisher.recover_publication
            def interrupted_recovery(*args):
                if remote.failed:
                    raise RuntimeError("runner lost")
                return recover(*args)
            remote.fail = ("rename", 4, "after")
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), patch.object(publisher, "recover_publication", side_effect=interrupted_recovery), self.assertRaises(RuntimeError):
                publisher.publish(output, notes, REPOSITORY, SHA)
            self.assertIn(publisher.JOURNAL, remote.by_name())
            with patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.recover_publication(REPOSITORY, publisher.release_state(REPOSITORY))
            remote.assert_previous(self)

    def test_lost_response_after_metadata_commit_preserves_verified_publication(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.fail = ("notes", 1, "after")
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
            remote.assert_bundle(self, output, SHA, notes.read_text())
            self.assertNotIn(publisher.JOURNAL, remote.by_name())

    def test_missing_server_digest_downloads_without_overwriting_local_input(self):
        with tempfile.TemporaryDirectory() as temp:
            remote, output, notes = self.publication_fixture(Path(temp))
            remote.include_digest = False
            before = {p.name: p.read_bytes() for p in output.iterdir()}
            with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh):
                publisher.publish(output, notes, REPOSITORY, SHA)
            self.assertEqual(before, {p.name: p.read_bytes() for p in output.iterdir()})
            remote.assert_bundle(self, output, SHA, notes.read_text())

    def test_bad_staged_digest_and_older_build_cannot_replace_downloads(self):
        for mode in ("digest", "older"):
            with self.subTest(mode=mode), tempfile.TemporaryDirectory() as temp:
                remote, output, notes = self.publication_fixture(Path(temp))
                if mode == "digest":
                    remote.corrupt_digest = True
                else:
                    remote.body = "Source /actions/runs/999"
                    remote.old_body = remote.body
                with patch.object(publisher.subprocess, "run", return_value=subprocess.CompletedProcess([], 0)), patch.object(publisher, "gh", side_effect=remote.gh), self.assertRaises(ValueError):
                    publisher.publish(output, notes, REPOSITORY, SHA)
                remote.assert_previous(self)


class FakeRelease:
    """Stateful GitHub fixture: failures can happen after a remote mutation."""
    def __init__(self, legacy_macos=False):
        self.assets = {}
        self.sequence = 0
        self.sha = "b" * 40
        self.body = self.old_body = "Previous verified build /actions/runs/9"
        self.fail = None
        self.failed = False
        self.events = {}
        self.include_digest = True
        self.corrupt_digest = False
        self.tag_blocked = False
        self.block_delete = False
        self.delete_error = None
        self.legacy_macos = legacy_macos
        for name in sorted(publisher.CURRENT_ASSETS | {"notes.txt"}):
            seeded = name
            if self.legacy_macos and name == "leamp-macos-universal.pkg":
                seeded = "LEAMP-macos-universal.pkg"
            self.add(seeded, f"previous {name}".encode())
        if self.legacy_macos:
            self.add("localweb-macos-universal.pkg", b"pre-rename alias")

    def conflict(self, name, asset_id=None):
        folded = name.lower()
        return next((asset for asset in self.assets.values()
                     if asset["name"].lower() == folded and asset["id"] != asset_id), None)

    def add(self, name, data):
        if self.conflict(name):
            raise RuntimeError("asset already exists")
        self.sequence += 1
        self.assets[self.sequence] = {"id": self.sequence, "name": name, "data": data}

    def by_name(self):
        return {asset["name"]: asset for asset in self.assets.values()}

    def event(self, name, action):
        count = self.events.get(name, 0) + 1
        self.events[name] = count
        for timing in ("before", "after"):
            if self.fail == (name, count, timing) and not self.failed:
                self.failed = True
                raise RuntimeError(f"injected {name} {timing}")
            if timing == "before":
                action()

    def gh(self, *args):
        if args[:2] == ("release", "upload"):
            path = Path(args[3])
            self.event("upload", lambda: self.add(path.name, path.read_bytes()))
        elif args[:2] == ("release", "delete-asset"):
            if self.delete_error:
                raise RuntimeError(self.delete_error)
            if self.block_delete:
                raise RuntimeError("gh: Resource not accessible by integration (HTTP 403)")
            asset = self.by_name()[args[3]]
            del self.assets[asset["id"]]
        elif args[:2] == ("release", "download"):
            name = args[args.index("--pattern") + 1]
            path = Path(args[args.index("--dir") + 1]) / name
            path.write_bytes(self.by_name()[name]["data"])
        elif args[0] == "api":
            endpoint = next(arg for arg in args if arg.startswith("repos/"))
            if "--method" not in args:
                if endpoint.endswith("releases/tags/rolling"):
                    assets = []
                    for asset in self.assets.values():
                        item = {key: asset[key] for key in ("id", "name")}
                        if self.include_digest:
                            item["digest"] = "sha256:" + ("0" * 64 if self.corrupt_digest and asset["name"].startswith("candidate-") else hashlib.sha256(asset["data"]).hexdigest())
                        assets.append(item)
                    return json.dumps({"id": 100, "body": self.body, "assets": assets})
                if endpoint.endswith("git/ref/tags/rolling"):
                    return json.dumps({"object": {"sha": self.sha}})
                if "/releases/assets/" in endpoint:
                    return self.assets[int(endpoint.rsplit("/", 1)[1])]["data"].decode()
                raise AssertionError(args)
            field = args[args.index("-f") + 1]
            key, value = field.split("=", 1)
            if key == "name":
                asset = self.assets[int(endpoint.rsplit("/", 1)[1])]
                def rename():
                    if self.conflict(value, asset["id"]):
                        raise RuntimeError("duplicate public alias")
                    asset["name"] = value
                self.event("rename", rename)
            elif key == "sha":
                if self.tag_blocked:
                    raise RuntimeError("gh: Resource not accessible by integration (HTTP 403)")
                self.event("source", lambda: setattr(self, "sha", value))
            elif key == "body":
                self.event("notes", lambda: setattr(self, "body", value))
            else:
                raise AssertionError(args)
        else:
            raise AssertionError(args)
        return ""

    def assert_previous(self, test):
        test.assertEqual(self.sha, "b" * 40)
        test.assertEqual(self.body, self.old_body)
        for name in publisher.CURRENT_ASSETS:
            test.assertEqual(self.by_name()[name]["data"], f"previous {name}".encode())

    def assert_bundle(self, test, output, sha, body, tag=True):
        if tag:
            test.assertEqual(self.sha, sha)
        test.assertEqual(self.body, body)
        for name in publisher.CURRENT_ASSETS:
            test.assertEqual(self.by_name()[name]["data"], (output / name).read_bytes())


if __name__ == "__main__":
    unittest.main()
