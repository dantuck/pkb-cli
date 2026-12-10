"""config, secrets, doctor, health, setup, service, sync-service, web."""
import json
import os
import socket
import subprocess
import time
import unittest
import urllib.error
import urllib.request

from .harness import KbTestCase, kb_argv


class AdminTest(KbTestCase):
    def home_files(self):
        return [os.path.join(d, f) for d, _, files in os.walk(self.home) for f in files]

    def test_config_saves_the_editor(self):
        del self.env["EDITOR"]
        self.assertIn("not set", self.ok("config", "editor"))
        self.ok("config", "editor", "true")
        self.assertIn("editor: true", self.ok("config", "editor"))

    def test_secrets_hands_over_to_sops(self):
        self.assertEqual(self.kb("secrets").returncode, 1)  # no sops
        self.fake("sops")
        self.assertEqual(self.kb("secrets").returncode, 1)  # no .sops.yaml
        with open(os.path.join(self.root, ".sops.yaml"), "w", encoding="utf-8") as f:
            f.write("creation_rules: []\n")
        self.ok("secrets")
        self.assertEqual(self.calls("sops")[-1][-1], os.path.join(self.root, ".pkb", "secrets.enc.env"))

    def test_doctor_reports_and_writes_nothing(self):
        before = self.git("status", "--porcelain")
        result = self.kb("doctor")
        self.assertIn("pre-commit hook", result.stdout)
        self.assertEqual(self.git("status", "--porcelain"), before)
        self.assertFalse(os.path.exists(os.path.join(self.root, ".git", "hooks", "pre-commit")))

    def test_health_as_json(self):
        report = self.json("health")
        self.assertEqual(sorted(report), ["doctor", "errors", "jobs", "services", "version"])

    def test_setup_installs_a_hook_that_validates_commits(self):
        self.ok("setup", "--yes", "--no-install")
        self.ok("setup", "--yes", "--no-install")  # safe to repeat
        bad = os.path.join(self.root, "how-to", "bad.md")
        with open(bad, "w", encoding="utf-8") as f:
            f.write("---\nid: nope\n---\n")
        self.git("add", "how-to/bad.md")
        with self.assertRaises(subprocess.CalledProcessError):
            self.git("commit", "-m", "bad entry")
        self.assertFalse(os.path.lexists(os.path.join(self.home, ".claude", "skills", "kb")))  # opt-in, even with --yes

    def check_service(self, command, kb_command, *install_args):
        self.ok(command, "install", "--repo", self.root, *install_args)
        units = [p for p in self.home_files() if p.endswith((".plist", ".service"))]
        self.assertEqual(len(units), 1, units)
        self.assertIn(kb_command, self.read(units[0]))
        self.assertTrue(self.calls("launchctl") or self.calls("systemctl"))
        self.ok(command, "uninstall")
        self.assertFalse(os.path.exists(units[0]))

    def test_service_install_and_uninstall(self):
        self.check_service("service", "web", "--port", "4999")

    def test_sync_service_install_and_uninstall(self):
        self.check_service("sync-service", "sync", "--interval-minutes", "15")


class WebTest(KbTestCase):
    def setUp(self):
        super().setUp()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        server = subprocess.Popen([*kb_argv(), "web", "--port", str(self.port), "--no-open"], cwd=self.root,
                                  env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(server.wait, 10)
        self.addCleanup(server.terminate)
        for _ in range(100):
            try:
                self.assertEqual(self.request("/api/health")[0], 200)
                return
            except (urllib.error.URLError, ConnectionError):
                if server.poll() is not None:
                    break
                time.sleep(0.1)
        self.fail("kb web didn't start")

    def request(self, path, data=None, headers=None):
        req = urllib.request.Request(f"http://127.0.0.1:{self.port}{path}",
                                     data=None if data is None else json.dumps(data).encode(),
                                     headers={"Content-Type": "application/json", **(headers or {})})
        try:
            with urllib.request.urlopen(req, timeout=10) as res:
                return res.status, res.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()

    def test_serves_the_page_and_creates_entries_the_cli_can_read(self):
        status, page = self.request("/")
        self.assertEqual(status, 200)
        self.assertIn(b"<html", page.lower())
        status, body = self.request("/api/entries", {"type": "how-to", "title": "From the web"})
        self.assertEqual(status, 201, body)
        self.assertEqual(self.json("show", json.loads(body)["id"])["frontmatter"]["title"], "From the web")

    def test_refuses_another_sites_requests(self):
        self.assertGreaterEqual(self.request("/api/entries", headers={"Host": "evil.example"})[0], 400)
        status, _ = self.request("/api/capture", {"text": "x"}, headers={"Origin": "https://evil.example"})
        self.assertGreaterEqual(status, 400)


if __name__ == "__main__":
    unittest.main()
