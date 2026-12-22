"""Exercise release scripts without calling GitHub or building binaries."""

import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parents[1] / "scripts"
TARGETS = (
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc.exe",
    "aarch64-pc-windows-msvc.exe",
)

FAKE_GH = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
args = sys.argv[1:]
with open(os.environ["GH_LOG"], "a") as log:
    log.write(json.dumps(args) + "\\n")
if args[0] == "api":
    print(os.environ["MOCK_RUNS"])
elif args[:2] == ["run", "watch"]:
    sys.exit(int(os.environ.get("WATCH_STATUS", "0")))
elif args[:2] == ["run", "view"]:
    print(os.environ.get("RUN_CONCLUSION", "success"))
elif args[:2] == ["release", "view"]:
    sys.exit(int(os.environ.get("VIEW_STATUS", "1")))
"""


class ReleaseScriptsTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / "bin"
        self.bin.mkdir()
        self.log = self.root / "gh.log"
        self.output = self.root / "output"
        self.env = dict(
            os.environ,
            PATH=f"{self.bin}{os.pathsep}{os.environ['PATH']}",
            GH_REPO="example/agentenv",
            GH_LOG=str(self.log),
            GITHUB_OUTPUT=str(self.output),
            RELEASE_TAG="3.0.0-rc.1",
        )
        (self.root / "Cargo.toml").write_text('[package]\nname = "agentenv"\nversion = "3.0.0-rc.1"\n')
        self.executable("gh", FAKE_GH)

    def executable(self, name, content):
        path = self.bin / name
        path.write_text(content)
        path.chmod(0o755)

    def run_script(self, name, cwd=None):
        return subprocess.run(
            ["bash", str(SCRIPTS / name)],
            cwd=cwd or self.root,
            env=self.env,
            capture_output=True,
            text=True,
            timeout=30,
        )

    def init_repo(self):
        subprocess.run(["git", "init", "-q", str(self.root / "repo")], check=True)
        repo = self.root / "repo"
        subprocess.run(
            ["git", "-c", "user.name=Test", "-c", "user.email=test@example.com",
             "commit", "-q", "--allow-empty", "-m", "test"],
            cwd=repo, check=True,
        )
        sha = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=repo, text=True).strip()
        return repo, sha

    def build_run(self, sha):
        return dict(
            id=42, path=".github/workflows/build.yml", head_branch="main",
            head_sha=sha, event="push", status="completed", conclusion="success",
            created_at="2026-01-01T00:00:00Z",
        )

    def test_workflow_target_matrices_match_release_assets(self):
        expected = [target.removesuffix(".exe") for target in TARGETS]
        for workflow in ("verify.yml", "build.yml"):
            contents = (SCRIPTS.parent / "workflows" / workflow).read_text()
            targets = re.findall(r"^\s+target: ([a-z0-9][a-z0-9_-]*)\s*$", contents, re.MULTILINE)
            self.assertCountEqual(targets, expected, workflow)

    def test_native_build_prepares_windows_artifact(self):
        target = "x86_64-pc-windows-msvc"
        self.env.update(TARGET=target, MOCK_HOST=target)
        self.executable("rustc", '#!/bin/sh\nprintf "host: %s\\n" "$MOCK_HOST"\n')
        self.executable("cargo", '#!/bin/sh\nprintf "%s\\n" "$*" > "$CARGO_LOG"\n')
        self.env["CARGO_LOG"] = str(self.root / "cargo.log")
        binary = self.root / "target" / target / "release" / "agentenv.exe"
        binary.parent.mkdir(parents=True)
        binary.write_bytes(b"binary")
        result = self.run_script("build-release.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        asset = self.root / "dist" / f"agentenv-{target}.exe"
        self.assertEqual(asset.read_bytes(), b"binary")
        self.assertTrue(asset.with_name(asset.name + ".sha256").read_text().startswith(
            hashlib.sha256(b"binary").hexdigest()
        ))
        self.assertIn(f"--target {target}", (self.root / "cargo.log").read_text())

    def test_native_build_rejects_mismatched_runner(self):
        self.env.update(TARGET="aarch64-apple-darwin", MOCK_HOST="x86_64-apple-darwin")
        self.executable("rustc", '#!/bin/sh\nprintf "host: %s\\n" "$MOCK_HOST"\n')
        result = self.run_script("build-release.sh")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Expected native target", result.stderr)
        self.assertFalse((self.root / "dist").exists())

    def test_find_build_ignores_other_revisions_and_pull_requests(self):
        repo, sha = self.init_repo()
        good = self.build_run(sha)
        wrong_branch = dict(good, id=43, head_branch="feature")
        wrong_sha = dict(good, id=44, head_sha="other")
        pull_request = dict(good, id=45, event="pull_request")
        self.env["MOCK_RUNS"] = json.dumps({"workflow_runs": [good, wrong_branch, wrong_sha, pull_request]})
        result = self.run_script("find-build.sh", repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_text(), "run_id=42\n")

    def test_find_build_rejects_failed_build(self):
        repo, sha = self.init_repo()
        failed = dict(self.build_run(sha), conclusion="failure")
        self.env["MOCK_RUNS"] = json.dumps({"workflow_runs": [failed]})
        result = self.run_script("find-build.sh", repo)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.output.exists())

    def test_find_build_waits_for_running_build_and_rejects_failure(self):
        repo, sha = self.init_repo()
        running = dict(self.build_run(sha), status="in_progress", conclusion=None)
        self.env["MOCK_RUNS"] = json.dumps({"workflow_runs": [running]})
        self.env["WATCH_STATUS"] = "1"
        result = self.run_script("find-build.sh", repo)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.output.exists())
        self.assertIn('"watch"', self.log.read_text())

    def test_find_build_checks_conclusion_after_waiting(self):
        repo, sha = self.init_repo()
        running = dict(self.build_run(sha), status="in_progress", conclusion=None)
        self.env["MOCK_RUNS"] = json.dumps({"workflow_runs": [running]})
        self.env["RUN_CONCLUSION"] = "cancelled"
        result = self.run_script("find-build.sh", repo)
        self.assertNotEqual(result.returncode, 0)
        self.assertFalse(self.output.exists())
        self.env["RUN_CONCLUSION"] = "success"
        result = self.run_script("find-build.sh", repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.output.read_text(), "run_id=42\n")

    def make_assets(self):
        dist = self.root / "dist"
        dist.mkdir()
        for target in TARGETS:
            asset = dist / f"agentenv-{target}"
            asset.write_bytes(target.encode())
            digest = hashlib.sha256(asset.read_bytes()).hexdigest()
            asset.with_name(asset.name + ".sha256").write_text(f"{digest} dist/{asset.name}\n")
        for name in ("install.sh", "install.ps1", "RELEASE-NOTES.md"):
            (self.root / name).write_text(name)

    def test_publish_requires_valid_checksums(self):
        self.make_assets()
        (self.root / "dist" / f"agentenv-{TARGETS[0]}").write_text("corrupt")
        result = self.run_script("publish-release.sh")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Checksum mismatch", result.stderr)
        self.assertFalse(self.log.exists())

    def test_release_requires_matching_three_part_version(self):
        for tag in ("3.0", "v3.0.0", "03.0.0", "3.0.0-rc.01", "3.0.0"):
            with self.subTest(tag=tag):
                self.env["RELEASE_TAG"] = tag
                result = self.run_script("validate-release.sh")
                self.assertNotEqual(result.returncode, 0, tag)
        self.env["RELEASE_TAG"] = "3.0.0-rc.1"
        self.assertEqual(self.run_script("validate-release.sh").returncode, 0)
        (self.root / "Cargo.toml").write_text('[package]\nname = "agentenv"\nversion = "3.0.0"\n')
        self.env["RELEASE_TAG"] = "3.0.0"
        self.assertEqual(self.run_script("validate-release.sh").returncode, 0)

    def test_invalid_matching_tag_cannot_publish(self):
        self.make_assets()
        self.env["RELEASE_TAG"] = "3.0.0-rc.01"
        (self.root / "Cargo.toml").write_text('[package]\nversion = "3.0.0-rc.01"\n')
        result = self.run_script("publish-release.sh")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("leading zeros", result.stderr)
        self.assertFalse(self.log.exists())

    def test_publish_creates_prerelease_with_all_assets(self):
        self.make_assets()
        result = self.run_script("publish-release.sh")
        self.assertEqual(result.returncode, 0, result.stderr)
        calls = [json.loads(line) for line in self.log.read_text().splitlines()]
        self.assertEqual(calls[0][:2], ["release", "view"])
        self.assertEqual(calls[1][:2], ["release", "create"])
        self.assertIn("--prerelease", calls[1])
        for target in TARGETS:
            self.assertIn(f"dist/agentenv-{target}", calls[1])
            self.assertIn(f"dist/agentenv-{target}.sha256", calls[1])


if __name__ == "__main__":
    unittest.main()
