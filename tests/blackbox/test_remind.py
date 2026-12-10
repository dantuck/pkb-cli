"""remind: what is due, what gets announced, and the timer -- every system tool is a stand-in."""
import json
import os
import plistlib
import sys
import unittest
from datetime import datetime, timedelta, timezone

from .fake_bd import BD
from .harness import KbTestCase

MAC = sys.platform == "darwin"
NOTIFIER = "osascript" if MAC else "notify-send"


def ago(**delta):
    return (datetime.now(timezone.utc) - timedelta(**delta)).isoformat(timespec="seconds")


class RemindCase(KbTestCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)

    def add(self, title, *args):
        self.ok("todo", "-a", title, *args)

    def notified(self):
        """(title, message) of each notification posted."""
        return [(c[-1], c[-2]) if MAC else (c[0], c[1]) for c in self.calls(NOTIFIER)]

    def health(self):
        return json.loads(self.read(".pkb/health/remind.json"))["runs"][-1]


class DueTest(RemindCase):
    def test_list(self):
        self.assertEqual(self.ok("remind"), "nothing due\n")
        self.add("later", "--due", ago(days=1, hours=1))
        self.add("first", "--due", ago(days=3, hours=1))
        self.add("someday")
        self.assertEqual(self.ok("remind", "list"),
                         f"{'kb-2':<10} P2  first  (overdue 3d)\n{'kb-1':<10} P2  later  (overdue 1d)\n"
                         "\nsnooze: kb todo snooze kb-2 1h  |  done: kb bd close kb-2\n")

    def test_check_announces_once_until_the_repeat(self):
        self.add("pay rent", "--due", ago(hours=2, minutes=1))
        self.assertEqual(self.ok("remind", "check"), "kb-1  pay rent  (overdue 2h)\n")
        self.assertEqual(self.notified(), [("TODO overdue 2h", "pay rent  --  kb todo snooze kb-1 1h")])
        self.assertEqual(self.health()["ok"], True)
        self.assertEqual(self.ok("remind", "check"), "")
        self.assertEqual(self.ok("remind", "check", "--repeat-hours", "0"), "kb-1  pay rent  (overdue 2h)\n")
        self.assertEqual(len(self.notified()), 2)

    def test_past_five_the_rest_are_summed_up(self):
        for n in range(7):
            self.add(f"t{n}", "--due", ago(hours=9 - n))
        self.assertEqual(len(self.ok("remind", "check").splitlines()), 5)
        self.assertEqual(len(self.notified()), 6)
        self.assertEqual(self.notified()[-1], ("kb: more TODOs due", "and 2 more -- run `kb remind` to see them"))
        self.assertEqual(self.ok("remind", "check"), "")

    def test_a_check_that_cannot_read_the_todos_is_recorded(self):
        self.fake("bd", "sys.stderr.write('locked\\n'); sys.exit(1)")
        result = self.kb("remind", "check")
        self.assertEqual((result.returncode, result.stderr), (1, "error: bd list failed: locked\n"))
        self.assertEqual((self.health()["ok"], self.health()["errors"]), (False, ["could not read the TODOs from bd"]))


class TestNotificationTest(RemindCase):
    def test_sent_and_failed(self):
        self.assertTrue(self.ok("remind", "test").startswith("sent a test notification"))
        self.assertEqual(self.notified()[0][0], "kb reminders are on")
        self.fake(NOTIFIER, "sys.exit(1)")
        result = self.kb("remind", "test")
        self.assertEqual(result.returncode, 1)
        self.assertIn("the notifier ran but failed", result.stderr)


class TimerTest(RemindCase):
    def agent(self):
        return os.path.join(self.home, "Library", "LaunchAgents", "dev.pkb-cli.remind.plist")

    def unit(self, name):
        with open(os.path.join(self.home, ".config", "systemd", "user", name), encoding="utf-8") as f:
            return f.read()

    def test_install_status_uninstall(self):
        before = self.kb("remind", "status")
        self.assertEqual((before.returncode, before.stdout), (1, "not installed\n"))
        out = self.ok("remind", "install", "--interval-minutes", "7")
        self.assertIn("-> `kb remind check` every 7m\n", out)
        self.assertIn("sent a test notification", out)
        if MAC:
            with open(self.agent(), "rb") as f:
                plist = plistlib.load(f)
            self.assertEqual(plist["ProgramArguments"][-2:], ["remind", "check"])
            self.assertTrue(os.path.isabs(plist["ProgramArguments"][0]))
            self.assertEqual((plist["Label"], plist["StartInterval"], plist["WorkingDirectory"]),
                             ("dev.pkb-cli.remind", 420, self.root))
            self.assertEqual(plist["EnvironmentVariables"]["PATH"].split(":")[0], "/opt/homebrew/bin")
            self.assertEqual(plist["StandardOutPath"], os.path.join(self.home, "Library", "Logs", "kb-remind.log"))
            self.assertEqual([c[0] for c in self.calls("launchctl")], ["bootout", "bootstrap"])
            self.assertEqual(self.ok("remind", "status"), f"installed and scheduled ({self.agent()})\n")
        else:
            self.assertIn("remind check\n", self.unit("kb-remind.service"))
            self.assertIn(f"WorkingDirectory={self.root}\n", self.unit("kb-remind.service"))
            self.assertIn("OnUnitActiveSec=7min\n", self.unit("kb-remind.timer"))
            self.assertIn(["--user", "enable", "--now", "kb-remind.timer"], self.calls("systemctl"))
        out = self.ok("remind", "uninstall")
        self.assertIn("stopped and removed", out)
        self.assertIn("wasn't installed", self.ok("remind", "uninstall"))

    def test_a_timer_that_will_not_load(self):
        self.fake("launchctl" if MAC else "systemctl",
                  "if 'bootstrap' in args or 'enable' in args: sys.exit('refused')")
        result = self.kb("remind", "install")
        self.assertEqual(result.returncode, 1)
        self.assertIn("failed: refused", result.stderr)

    @unittest.skipUnless(MAC, "the kb reminders app is macOS-only")
    def test_install_builds_the_notifier_app_once(self):
        source = os.path.join(self.tmp, "terminal-notifier.app", "Contents")
        for folder in ("MacOS", "Resources"):
            os.makedirs(os.path.join(source, folder))
        with open(os.path.join(source, "Info.plist"), "wb") as f:
            plistlib.dump({"CFBundleShortVersionString": "2.0", "CFBundleIdentifier": "x"}, f)
        for name in ("MacOS/terminal-notifier", "Resources/Terminal.icns"):
            with open(os.path.join(source, name), "w", encoding="utf-8") as f:
                f.write("#!/bin/sh\nexit 0\n")
        os.chmod(os.path.join(source, "MacOS", "terminal-notifier"), 0o755)
        self.fake("terminal-notifier")
        self.fake("sips", "open(args[-1], 'w').close()")
        self.fake("iconutil", "open(args[-1], 'w').close()")
        self.fake("codesign")
        app = os.path.join(self.home, "Applications", "kb reminders.app")
        self.assertIn(f"built the kb reminders app ({app})", self.ok("remind", "install"))
        with open(os.path.join(app, "Contents", "Info.plist"), "rb") as f:
            info = plistlib.load(f)
        self.assertEqual((info["CFBundleIdentifier"], info["CFBundleName"], info["CFBundleIconFile"]),
                         ("dev.pkb-cli.notifier", "kb reminders", "kb-reminder"))
        self.assertTrue(info["KBBuiltFrom"].startswith("2.0+"))
        self.assertEqual(os.listdir(os.path.join(app, "Contents", "Resources")), ["kb-reminder.icns"])
        self.assertIn("kb reminders app is up to date", self.ok("remind", "install"))
        self.assertEqual(len(self.calls("codesign")), 1)
        self.ok("remind", "uninstall")
        self.assertFalse(os.path.exists(app))


if __name__ == "__main__":
    unittest.main()
