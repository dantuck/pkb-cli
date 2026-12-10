"""`kb sync all` skips a source that was never set up; asking for it by name still fails."""
import argparse
import contextlib
import io
import os
import tempfile
import unittest
from unittest import mock

from pkb_cli import admin
from pkb_cli import pkb_common as pc
from pkb_cli import runlog

SETTINGS = ("PKB_GITHUB_REPO", "PKB_GITLAB_PROJECT", "PKB_MEMOS_URL", "PKB_MEMOS_TOKEN")


class SyncUnconfiguredTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name
        os.makedirs(os.path.join(self.root, ".pkb"))
        env = {k: v for k, v in os.environ.items() if k not in SETTINGS}
        env["PYTHONPATH"] = os.path.dirname(os.path.dirname(os.path.abspath(pc.__file__)))
        for patcher in (mock.patch.dict(os.environ, env, clear=True),
                        mock.patch.object(pc, "get_repo_root", return_value=self.root),
                        mock.patch.object(pc, "git_autocommit"),
                        mock.patch.object(admin, "reindex", return_value=0)):
            patcher.start()
            self.addCleanup(patcher.stop)
        previous = os.getcwd()
        os.chdir(self.root)  # the source subprocesses find the repo from here
        self.addCleanup(os.chdir, previous)

    def sync(self, source):
        out = io.StringIO()
        discovered = {n: f"sync_{n}.py" for n in ("github", "gitlab", "memos")}
        with mock.patch.object(admin.sources, "discover_sync_sources", return_value=discovered), \
                contextlib.redirect_stdout(out):
            rc = admin.cmd_sync(argparse.Namespace(source=source))
        return rc, out.getvalue()

    def test_all_skips_what_is_not_set_up(self):
        rc, out = self.sync("all")
        self.assertEqual(rc, 0, out)
        self.assertEqual(out.count("skipped, not configured"), 3, out)

    def test_each_run_is_recorded_per_source(self):
        os.environ["PKB_MEMOS_URL"] = "http://memos.invalid"
        self.sync("all")
        last = runlog.load(self.root, "sync-memos")["runs"][-1]
        self.assertFalse(last["ok"])
        self.assertIn("missing memos credentials", last["errors"][0])
        self.assertEqual(runlog.load(self.root, "sync-github")["runs"], [])  # skipped, so no run

    def test_a_named_source_still_fails(self):
        for source in ("github", "gitlab", "memos"):
            rc, out = self.sync(source)
            self.assertNotEqual(rc, 0, out)
            self.assertIn("error: missing", out)

    def test_half_configured_memos_fails(self):
        os.environ["PKB_MEMOS_URL"] = "http://memos.invalid"
        rc, out = self.sync("all")
        self.assertNotEqual(rc, 0, out)

    def test_unreadable_secrets_are_not_skipped(self):
        open(os.path.join(self.root, ".pkb", "secrets.enc.env"), "w").close()
        with mock.patch.object(admin.shutil, "which", return_value=None):
            rc, out = self.sync("all")
        self.assertNotEqual(rc, 0, out)


if __name__ == "__main__":
    unittest.main()
