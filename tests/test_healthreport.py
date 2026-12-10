"""`kb health` reports what the run records say, grouped, without secrets."""
import argparse
import io
import os
import tempfile
import unittest
from unittest import mock

from pkb_cli import healthreport, runlog, service


class HealthReportTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = tmp.name
        os.makedirs(os.path.join(self.root, ".pkb"))
        for patcher in (mock.patch.object(healthreport.health, "doctor_checks", return_value=(["fine"], [])),
                        mock.patch.object(service, "service_info", return_value={"supported": False})):
            patcher.start()
            self.addCleanup(patcher.stop)

    def test_groups_errors_and_counts_failures_in_a_row(self):
        runlog.record(self.root, "sync-memos", True)
        for _ in range(3):
            runlog.record(self.root, "sync-memos", False, ["unreachable"])
        out = healthreport.report(self.root)
        self.assertEqual(out["jobs"][0]["failures_in_a_row"], 3)
        self.assertIsNotNone(out["jobs"][0]["last_success"])
        self.assertEqual([(e["message"], e["count"]) for e in out["errors"]], [("unreachable", 3)])

    def test_a_job_that_only_records_errors_is_not_called_failing(self):
        runlog.record(self.root, "web", False, ["boom"])
        with mock.patch.object(healthreport.pc, "get_repo_root", return_value=self.root), \
                mock.patch("sys.stdout", new_callable=io.StringIO) as printed:
            healthreport.cmd_health(argparse.Namespace(json=False))
        line = printed.getvalue().splitlines()[0]
        self.assertRegex(line, r"^web\s+errors\s+last error ")
        self.assertNotIn("success", line)

    def test_an_empty_repo_reports_nothing_and_writes_nothing(self):
        out = healthreport.report(self.root)
        self.assertEqual((out["jobs"], out["errors"]), ([], []))
        self.assertEqual(os.listdir(os.path.join(self.root, ".pkb")), [])


if __name__ == "__main__":
    unittest.main()
