"""Run records: what a background job did, redacted, bounded to a week."""
import json
import os
import tempfile
import unittest

from pkb_cli import runlog


class RunlogTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name

    def test_keeps_last_success_through_failures(self):
        runlog.record(self.root, "sync-memos", True)
        good = runlog.load(self.root, "sync-memos")["last_success"]
        runlog.record(self.root, "sync-memos", False, ["unreachable"])
        data = runlog.load(self.root, "sync-memos")
        self.assertEqual([r["ok"] for r in data["runs"]], [True, False])
        self.assertEqual(data["last_success"], good)
        self.assertEqual(data["runs"][-1]["errors"], ["unreachable"])

    def test_drops_runs_older_than_a_week(self):
        path = runlog.path_for(self.root, "remind")
        os.makedirs(os.path.dirname(path))
        with open(path, "w", encoding="utf-8") as f:
            json.dump({"runs": [{"time": "2000-01-01T00:00:00+00:00", "ok": True, "errors": []}],
                       "last_success": "2000-01-01T00:00:00+00:00"}, f)
        runlog.record(self.root, "remind", False)
        self.assertEqual(len(runlog.load(self.root, "remind")["runs"]), 1)

    def test_redacts_secrets(self):
        text = runlog.redact("GET https://me:hunter2@host/api?filter=abc failed, token=s3cret "
                             "Authorization: Bearer abc.def ghp_abcdefgh12345678")
        for secret in ("hunter2", "filter=abc", "s3cret", "abc.def", "ghp_"):
            self.assertNotIn(secret, text)
        self.assertIn("https://host/api", text)

    def test_error_lines(self):
        self.assertEqual(runlog.error_lines("noise\nerror: no luck\nexit status 1\n"), ["no luck"])
        self.assertEqual(runlog.error_lines("Traceback\nKeyError: 'x'\n"), ["KeyError: 'x'"])

    def test_an_unwritable_record_does_not_raise(self):
        blocker = os.path.join(self.root, "file")
        open(blocker, "w").close()
        runlog.record(blocker, "remind", True)


if __name__ == "__main__":
    unittest.main()
