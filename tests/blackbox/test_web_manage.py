"""The Manage panel's side of `kb web`, and `kb triage`, which one of its buttons runs."""
import json
import os
import threading
import time
import unittest

from .harness import KbTestCase
from .test_web_read import WebCase
from .test_web_write import BD, ChangeCase


class TriageTest(KbTestCase):
    entry, write = WebCase.entry, WebCase.write

    def test_lists_the_oldest_first_and_fails_when_overdue(self):
        self.assertEqual(self.ok("triage"), "triage: inbox is empty\n")
        self.entry("inbox/new.md", "2026-01-01-0001", "New", type="inbox", created="2099-01-01T00:00:00+00:00")
        self.assertIn("triage: 1 item(s) in inbox, 0 overdue (> 14d)\n\n  [ok     ]", self.ok("triage"))
        self.entry("inbox/old.md", "2026-01-01-0002", "Old", type="inbox", created="2020-01-01T00:00:00+00:00")
        result = self.kb("triage")
        self.assertEqual(result.returncode, 1)
        self.assertIn("1 overdue", result.stdout)
        self.assertLess(result.stdout.index("Old"), result.stdout.index("New"))
        self.assertIn("run `kb inbox` to promote/redirect/discard", result.stdout)
        report = json.loads(self.kb("triage", "--json").stdout)
        self.assertEqual((report["threshold_days"], [i["title"] for i in report["items"]]), (14, ["Old", "New"]))
        self.assertEqual([i["overdue"] for i in report["items"]], [True, False])

    def test_a_time_with_no_zone_counts_as_utc(self):
        # `kb validate` accepts it, so a hand-written inbox item can have one (kb-ysy)
        self.entry("inbox/naive.md", "2026-01-01-0003", "Naive", type="inbox", created="2020-01-01T00:00:00")
        report = json.loads(self.kb("triage", "--json").stdout)
        [item] = report["items"]
        self.assertEqual((item["title"], item["overdue"]), ("Naive", True))
        self.assertGreater(item["age_days"], 2000)
        listed = self.kb("inbox", "--plain")
        self.assertEqual(listed.returncode, 0, listed.stderr)
        self.assertRegex(listed.stdout, r"\d{4}d  naive\.md")


class ManageTest(ChangeCase):
    def setUp(self):
        super().setUp()
        self.entry("how-to/a.md", "2026-01-01-0001", "Rotate keys")
        self.entry("journal/2026/01/2026-01-05.md", "2026-01-05-0000", "2026-01-05", type="journal")
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", "start")

    def test_status(self):
        self.fake("bd", BD)
        self.entry("inbox/x.md", "2026-01-01-0002", "X", type="inbox")
        self.serve()
        status = self.get("/api/admin/status")
        self.assertEqual((status["inbox_count"], status["busy"], status["root"]), (1, False, self.root))
        self.assertEqual(status["sources"], ["beads", "github", "gitlab", "memos"])
        self.assertEqual(status["push"], {"is_git": True, "upstream": None, "ahead": None, "behind": None})
        self.assertEqual(status["needs_attention"], bool(status["todo"]))
        self.assertTrue(all(isinstance(line, str) for line in status["ok"] + status["todo"]))
        self.assertTrue(status["ok"] and status["version"])

    def test_tasks_report_what_the_command_printed(self):
        self.serve()
        done = self.send("POST", "/api/index", {"full": True})
        self.assertEqual(done["ok"], True, done)
        checked = self.send("POST", "/api/validate")
        self.assertEqual((checked["ok"], checked["output"].split(":")[0]), (False, "validate"), checked)
        self.assertIn("triage: inbox is empty", self.get("/api/admin/triage")["output"])
        doctor = self.get("/api/doctor")
        self.assertIn("kb doctor", doctor["output"])
        self.assertEqual(self.get("/api/admin/journal-months"), {"months": ["2026-01"]})
        rolled = self.send("POST", "/api/admin/rollup", {"month": "2026-01"})
        self.assertEqual(rolled["ok"], True, rolled)
        self.assertTrue(os.path.exists(os.path.join(self.root, "journal", "summaries", "2026-01.md")))
        self.assertEqual(self.send("POST", "/api/admin/rollup", {"month": "June"}, 400),
                         {"error": "month must be YYYY-MM"})
        self.assertEqual(self.send("POST", "/api/sync", {"source": "nope"}, 400), {"error": "unknown source 'nope'"})
        synced = self.send("POST", "/api/sync", {"source": "github"})
        self.assertIn("--- sync: github ---", synced["output"])

    def test_setup(self):
        self.serve()
        done = self.send("POST", "/api/admin/setup")
        self.assertIn("kb setup", done["output"])
        self.assertTrue(os.path.exists(os.path.join(self.root, ".git", "hooks", "pre-commit")))

    def test_one_task_at_a_time(self):
        # the sync stays running until the test lets it go, however slow the machine
        go = os.path.join(self.tmp, "go")
        self.fake("gh", f"""
import time
if args[:1] == ['api']:
    open(os.path.join(base, 'syncing'), 'w').close()
    for _ in range(600):
        if os.path.exists({go!r}):
            break
        time.sleep(0.05)
    print('[]')
""")
        self.env["PKB_GITHUB_REPO"] = "me/app"
        self.serve()
        first = threading.Thread(target=lambda: self.send("POST", "/api/sync", {"source": "github"}))
        first.start()
        try:
            for _ in range(600):
                if os.path.exists(os.path.join(self.tmp, "syncing")):
                    break
                time.sleep(0.05)
            self.assertTrue(self.get("/api/admin/status")["busy"])
            self.assertEqual(self.send("POST", "/api/validate", status=409),
                             {"ok": False, "error": "another admin task is still running"})
        finally:
            open(go, "w").close()
            first.join()

    def test_editor_setting(self):
        self.env["EDITOR"] = ""
        self.serve()
        self.assertEqual(self.get("/api/admin/config"), {"editor": "", "saved": "", "source": None})
        saved = {"editor": "code -w", "saved": "code -w", "source": "saved"}
        self.assertEqual(self.send("PATCH", "/api/admin/config", {"editor": " code -w "}), saved)
        self.assertEqual(self.get("/api/admin/config"), saved)
        self.assertEqual(self.send("PATCH", "/api/admin/config", {"editor": "a 'b"}, 400),
                         {"error": "'a 'b' doesn't look like a usable editor command"})
        self.assertEqual(self.send("PATCH", "/api/admin/config", {})["saved"], "")

    def test_services(self):
        self.serve()
        info = self.get("/api/admin/services")
        self.assertEqual((info["supported"], info["web"], info["sync"]),
                         (True, {"installed": False, "running": False, "detail": "not installed"},
                          {"installed": False, "running": False, "detail": "not installed"}))
        self.assertEqual(info["remind"], {"installed": False, "running": False, "detail": "not installed"})
        done = self.send("POST", "/api/admin/services/sync/install", {"interval_minutes": 30})
        self.assertEqual(done["ok"], True, done)
        info = self.get("/api/admin/services")
        self.assertEqual((info["sync"]["installed"], info["sync"]["interval_minutes"]), (True, 30))
        self.assertEqual(self.send("POST", "/api/admin/services/sync/uninstall")["ok"], True)
        self.assertFalse(self.get("/api/admin/services")["sync"]["installed"])
        for route, body, status, error in (
                ("web/install", {}, 400, "run `kb service install` from a terminal -- this server is already running"),
                ("web/uninstall", {}, 400, "the web service isn't installed"),
                ("sync/refresh", {}, 400, "scheduled sync has nothing to refresh -- reinstall it instead"),
                ("sync/install", {"interval_minutes": 0}, 400, "interval_minutes must be between 1 and 10080"),
                ("sync/explode", {}, 404, "no such service action: sync explode")):
            self.assertEqual(self.send("POST", "/api/admin/services/" + route, body, status), {"error": error})

    def test_changing_the_web_service_is_left_to_a_job_of_its_own(self):
        from pkb_cli import service
        mac = os.uname().sysname == "Darwin"
        agent = service.AGENTS["web"]
        unit = (f"Library/LaunchAgents/{agent['launchd_label']}.plist" if mac
                else f".config/systemd/user/{agent['systemd_unit']}")
        os.makedirs(os.path.dirname(os.path.join(self.home, unit)))
        self.write(unit, "", root=self.home)
        # a real one would run `kb service uninstall` against this machine
        self.fake("systemd-run")
        self.serve()
        self.assertEqual(self.send("POST", "/api/admin/services/web/uninstall"),
                         {"ok": True, "output": "", "restart_scheduled": True})
        [job] = self.calls("launchctl" if mac else "systemd-run")[-1:]
        self.assertEqual(job[-2:], ["service", "uninstall"])
        self.assertEqual(self.send("POST", "/api/admin/services/web/refresh"),
                         {"ok": True, "output": "", "restart_scheduled": True})
        self.assertEqual(self.calls("launchctl" if mac else "systemd-run")[-1][-2:], ["service", "refresh"])

    def test_reminders(self):
        self.serve()
        info = self.get("/api/admin/reminders")
        self.assertEqual((info["supported"], info["installed"], info["healthy"], info["interval_minutes"]),
                         (True, False, False, None))
        self.assertIn("kb remind install", info["message"])
        done = self.send("POST", "/api/admin/reminders/install", {"interval_minutes": 10})
        self.assertEqual((done["ok"], "notifications_ok" in done), (True, True), done)
        info = self.get("/api/admin/reminders")
        self.assertEqual((info["installed"], info["interval_minutes"]), (True, 10))
        tested = self.send("POST", "/api/admin/reminders/test")
        self.assertEqual(sorted(tested), ["message", "ok", "reminders"])
        self.assertEqual(self.send("POST", "/api/admin/reminders/uninstall")["ok"], True)
        self.assertFalse(self.get("/api/admin/reminders")["installed"])
        self.assertEqual(self.send("POST", "/api/admin/reminders/explode", {}, 404),
                         {"error": "no such reminders action: explode"})


if __name__ == "__main__":
    unittest.main()
