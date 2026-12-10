"""`kb service`: the web app as a login job, and refreshing every job kb installed."""
import os
import plistlib
import shlex
import unittest

from .harness import KbTestCase, kb_argv

MAC = os.uname().sysname == "Darwin" if hasattr(os, "uname") else False
FILES = {
    "web": ("Library/LaunchAgents/dev.pkb-cli.web.plist", ".config/systemd/user/kb-web.service"),
    "sync": ("Library/LaunchAgents/dev.pkb-cli.sync.plist", ".config/systemd/user/kb-sync.service"),
}


class ServiceTest(KbTestCase):
    def unit(self, name):
        return os.path.join(self.home, FILES[name][0 if MAC else 1])

    def argv(self, name):
        if MAC:
            with open(self.unit(name), "rb") as f:
                return plistlib.load(f)["ProgramArguments"]
        line = next(line for line in self.read(self.unit(name)).splitlines() if line.startswith("ExecStart="))
        return shlex.split(line.partition("=")[2])

    def point_at(self, name, launcher):
        """Rewrite the job as if another install of kb had written it."""
        argv = [*launcher, *self.argv(name)[len(kb_argv()):]]
        if MAC:
            with open(self.unit(name), "rb") as f:
                plist = plistlib.load(f)
            plist["ProgramArguments"] = argv
            with open(self.unit(name), "wb") as f:
                plistlib.dump(plist, f)
        else:
            text = self.read(self.unit(name))
            old = next(line for line in text.splitlines() if line.startswith("ExecStart="))
            with open(self.unit(name), "w", encoding="utf-8") as f:
                f.write(text.replace(old, "ExecStart=" + shlex.join(argv)))

    def reloaded(self):
        calls = self.calls("launchctl") if MAC else self.calls("systemctl")
        return [c for c in calls if c[0] == "bootstrap" or "restart" in c or "enable" in c]

    def test_install_runs_the_web_app_and_keeps_it_running(self):
        said = self.ok("service", "install", "--repo", self.root, "--port", "4999")
        self.assertIn("installed and started", said)
        self.assertIn("http://127.0.0.1:4999/", said)
        self.assertEqual(self.argv("web"), [*kb_argv(), "web", "--port", "4999", "--no-open"])
        if MAC:
            with open(self.unit("web"), "rb") as f:
                plist = plistlib.load(f)
            self.assertEqual((plist["Label"], plist["WorkingDirectory"], plist["RunAtLoad"], plist["KeepAlive"]),
                             ("dev.pkb-cli.web", self.root, True, True))
            self.assertNotIn("StartInterval", plist)
            self.assertTrue(plist["StandardOutPath"].endswith("Library/Logs/kb-web.log"))
            self.assertIn("/opt/homebrew/bin", plist["EnvironmentVariables"]["PATH"])
        else:
            text = self.read(self.unit("web"))
            for line in (f"WorkingDirectory={self.root}", "Restart=on-failure", "WantedBy=default.target"):
                self.assertIn(line + "\n", text)
        self.assertEqual(len(self.reloaded()), 1)

    def test_refresh_repoints_each_installed_job_at_this_kb(self):
        self.assertEqual(self.ok("service", "refresh"), "")
        self.ok("service", "install", "--repo", self.root, "--port", "4999")
        self.ok("sync-service", "install", "--repo", self.root)
        # as Python kb writes them, and as it did before it was a package
        self.point_at("web", ["/old/python3", "-m", "pkb_cli"])
        self.point_at("sync", ["/old/python3", "/old/checkout/scripts/kb"])
        before = len(self.reloaded())
        said = self.ok("service", "refresh")
        self.assertEqual(said.count("refreshed "), 2, said)
        self.assertEqual(self.argv("web"), [*kb_argv(), "web", "--port", "4999", "--no-open"])
        self.assertEqual(self.argv("sync"), [*kb_argv(), "sync"])
        # systemd's timed jobs pick the new command up at their next run
        self.assertEqual(len(self.reloaded()) - before, 2 if MAC else 1)


if __name__ == "__main__":
    unittest.main()
