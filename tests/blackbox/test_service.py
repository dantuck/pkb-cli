"""Background jobs and their logs -- launchctl and systemctl are stand-ins."""
import os
import plistlib
import re
import subprocess
import sys
import unittest

from .harness import KbTestCase, kb_argv

MAC = sys.platform == "darwin"
STAMP = r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\+00:00 "


class SyncServiceTest(KbTestCase):
    def path(self, *parts):
        return os.path.join(self.home, *parts)

    def test_install_status_uninstall(self):
        before = self.kb("sync-service", "status")
        self.assertEqual((before.returncode, before.stdout), (1, "not installed\n"))
        out = self.ok("sync-service", "install", "--repo", self.root, "--interval-minutes", "15")
        self.assertIn("-> `kb sync` every 15m\n", out)
        if MAC:
            plist_path = self.path("Library", "LaunchAgents", "dev.pkb-cli.sync.plist")
            with open(plist_path, "rb") as f:
                plist = plistlib.load(f)
            self.assertEqual(plist["ProgramArguments"][-1], "sync")
            self.assertEqual((plist["StartInterval"], plist["WorkingDirectory"]), (900, self.root))
            self.assertEqual(plist["StandardErrorPath"], self.path("Library", "Logs", "kb-sync.err.log"))
            self.assertEqual(self.ok("sync-service", "status"), f"installed and scheduled ({plist_path})\n")
        else:
            self.assertIn(["--user", "enable", "--now", "kb-sync.timer"], self.calls("systemctl"))
        self.assertIn("stopped and removed", self.ok("sync-service", "uninstall"))
        self.assertIn("wasn't installed", self.ok("sync-service", "uninstall"))

    def test_a_repo_that_is_not_there(self):
        result = self.kb("sync-service", "install", "--repo", os.path.join(self.tmp, "gone"))
        self.assertEqual((result.returncode, result.stderr),
                         (1, f"error: --repo {os.path.join(self.tmp, 'gone')} does not exist\n"))


class WebServiceTest(KbTestCase):
    def test_status_and_uninstall(self):
        before = self.kb("service", "status")
        self.assertEqual((before.returncode, before.stdout), (1, "not installed\n"))
        folder = ("Library", "LaunchAgents") if MAC else (".config", "systemd", "user")
        os.makedirs(os.path.join(self.home, *folder))
        unit = os.path.join(self.home, *folder, "dev.pkb-cli.web.plist" if MAC else "kb-web.service")
        open(unit, "w").close()
        if MAC:
            self.fake("launchctl", "if args[0] == 'print': print('  state = running')")
            self.assertEqual(self.ok("service", "status"), f"installed and running ({unit})\n")
            self.fake("launchctl", "pass")
            idle = self.kb("service", "status")
            self.assertEqual((idle.returncode, idle.stdout), (1, f"installed and loaded but not running ({unit})\n"))
        else:
            self.fake("systemctl", "if 'is-active' in args: print('active')")
            self.assertEqual(self.ok("service", "status"), f"installed ({unit}), active\n")
        self.assertIn("stopped and removed", self.ok("service", "uninstall"))
        self.assertFalse(os.path.exists(unit))
        self.assertIn("wasn't installed", self.ok("service", "uninstall"))


class JobLogTest(KbTestCase):
    """launchd only appends what a job prints; kb stamps the lines and caps the size itself."""

    def logged(self, *args, name="kb-sync"):
        os.makedirs(os.path.join(self.home, "Library", "Logs"), exist_ok=True)
        out, err = (os.path.join(self.home, "Library", "Logs", name + end) for end in (".log", ".err.log"))
        with open(out, "ab") as o, open(err, "ab") as e:
            code = subprocess.run([*kb_argv(), *args], cwd=self.root, env=self.env, stdout=o, stderr=e,
                                  stdin=subprocess.DEVNULL, timeout=60).returncode
        return code, out, err

    def read_file(self, path):
        with open(path, encoding="utf-8") as f:
            return f.read()

    def test_lines_are_stamped(self):
        code, out, err = self.logged("sync-service", "status")
        self.assertEqual(code, 1)
        self.assertRegex(self.read_file(out), rf"\A{STAMP}not installed\n\Z")
        code, out, err = self.logged("sync-service", "install", "--repo", "/nope")
        self.assertRegex(self.read_file(err), rf"\A{STAMP}error: --repo /nope does not exist\n\Z")

    def test_a_full_log_keeps_its_end_aside(self):
        logs = os.path.join(self.home, "Library", "Logs")
        os.makedirs(logs)
        with open(os.path.join(logs, "kb-remind.log"), "wb") as f:
            f.write(b"x" * (1024 * 1024) + b"end\n")
        _, out, _ = self.logged("sync-service", "status", name="kb-remind")
        self.assertRegex(self.read_file(out), rf"\A{STAMP}not installed\n\Z")
        kept = self.read_file(out + ".1")
        self.assertEqual((len(kept), kept[-5:]), (1024 * 1024, "xend\n"))

    def test_other_output_is_left_alone(self):
        self.assertFalse(re.match(STAMP, self.kb("sync-service", "status").stdout))


if __name__ == "__main__":
    unittest.main()
