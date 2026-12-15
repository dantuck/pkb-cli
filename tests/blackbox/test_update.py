"""`kb update` for the binary (spec 0004, R8): it downloads a release, checks it and replaces
itself. The releases are served by a fake GitHub, and the "new kb" is a script that records how it
was run. Python kb updates through uv or pipx instead."""
import hashlib
import json
import os
import platform
import shutil
import stat
import subprocess
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from .harness import REPO, KbTestCase, kb_argv
from .test_web_write import ChangeCase

with open(os.path.join(REPO, "pyproject.toml"), encoding="utf-8") as f:
    CURRENT = next(line.split('"')[1] for line in f if line.startswith("version = "))
NEXT = "999.0.0"
ASSET = {"Darwin": "kb-aarch64-apple-darwin", "Linux": "kb-x86_64-unknown-linux-musl"}.get(platform.system())


def new_kb(says=NEXT, starts=True):
    """A stand-in for the next release."""
    if not starts:
        return b"#!/bin/sh\nexit 1\n"
    return (f'#!/bin/sh\n[ "$1" = --version ] && {{ echo "kb {says}"; exit 0; }}\n'
            'echo "$@" >> "$HOME/new-kb.log"\n').encode()


class Releases(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.requests.append(self.path)
        body = self.server.files.get(self.path)
        self.send_response(200 if body is not None else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")

    def log_message(self, *args):
        pass


class Installed:
    """A `kb` installed from a release, and the fake GitHub it looks to."""

    def setUp(self):
        super().setUp()
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Releases)
        self.server.files, self.server.requests = {}, []
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        self.env["PKB_CLI_API"] = self.url
        # installed somewhere of its own, as a release is: not in the checkout that built it
        self.installed = os.path.join(self.home, "bin", "kb")
        os.makedirs(os.path.dirname(self.installed))
        shutil.copy2(kb_argv()[0], self.installed)
        with open(self.installed, "rb") as f:
            self.original = f.read()

    def release(self, version=NEXT, program=None, checksum=None, assets=(ASSET, ASSET + ".sha256")):
        program = new_kb() if program is None else program
        digest = checksum or hashlib.sha256(program).hexdigest()
        served = {ASSET: program, ASSET + ".sha256": f"{digest}  {ASSET}\n".encode()}
        listed = [{"name": name, "browser_download_url": f"{self.url}/download/{name}"} for name in assets]
        self.server.files = {f"/download/{name}": served[name] for name in assets}
        self.server.files["/repos/dantuck/pkb-cli/releases/latest"] = json.dumps(
            {"tag_name": f"v{version}", "assets": listed}).encode()

    def listing(self, *releases, says=NEXT):
        """The releases as GitHub lists them, newest made first: (version, prerelease, draft) each.
        `releases/latest` is the newest that is neither a pre-release nor a draft, as GitHub does it."""
        program = new_kb(says=says)
        digest = hashlib.sha256(program).hexdigest()
        self.server.files = {f"/download/{ASSET}": program,
                             f"/download/{ASSET}.sha256": f"{digest}  {ASSET}\n".encode()}
        assets = [{"name": name, "browser_download_url": f"{self.url}/download/{name}"}
                  for name in (ASSET, ASSET + ".sha256")]
        listed = [{"tag_name": f"v{version}", "prerelease": pre, "draft": draft, "assets": assets}
                  for version, pre, draft in releases]
        self.server.files["/repos/dantuck/pkb-cli/releases?per_page=30"] = json.dumps(listed).encode()
        stable = [r for r in listed if not r["prerelease"] and not r["draft"]]
        if stable:
            self.server.files["/repos/dantuck/pkb-cli/releases/latest"] = json.dumps(stable[0]).encode()

    def update(self, *args):
        return subprocess.run([self.installed, "update", *args], cwd=self.root, env=self.env,
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)

    def untouched(self):
        with open(self.installed, "rb") as f:
            self.assertEqual(f.read(), self.original, "the old kb was changed")
        self.assertEqual(os.listdir(os.path.dirname(self.installed)), ["kb"], "something was left behind")

    def ran_afterwards(self):
        try:
            with open(os.path.join(self.home, "new-kb.log"), encoding="utf-8") as f:
                return f.read().splitlines()
        except FileNotFoundError:
            return []



ONLY_THE_BINARY = unittest.skipUnless(os.environ.get("KB_BIN") and ASSET, "only the binary updates itself")


@ONLY_THE_BINARY
class UpdateTest(Installed, KbTestCase):
    def test_the_new_one_rewrites_the_skill_if_it_was_installed(self):
        skill = os.path.join(self.home, ".local", "share", "pkb-cli", "skills", "kb", "SKILL.md")
        self.ok("__after-update")
        self.assertFalse(os.path.exists(skill))
        os.makedirs(os.path.dirname(skill))
        with open(skill, "w", encoding="utf-8") as f:
            f.write("an older release's\n")
        self.ok("__after-update")
        with open(skill, encoding="utf-8") as f, open(os.path.join(REPO, "pkb_cli", "skills", "kb", "SKILL.md"),
                                                      encoding="utf-8") as shipped:
            self.assertEqual(f.read(), shipped.read())

    def test_already_up_to_date(self):
        self.release(version=CURRENT)
        done = self.update()
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, f"kb is up to date ({CURRENT})\n", ""))
        self.untouched()

    def test_check_only_says_what_is_there(self):
        self.release()
        done = self.update("--check")
        self.assertEqual((done.returncode, done.stdout),
                         (1, f"kb {NEXT} is available (you have {CURRENT})\nrun `kb update` to upgrade\n"))
        self.assertEqual(self.server.requests, ["/repos/dantuck/pkb-cli/releases/latest"])
        self.untouched()

    def test_it_replaces_itself_and_the_new_one_finishes_the_job(self):
        self.release()
        done = self.update()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn(f"kb {NEXT} is available", done.stdout)
        self.assertIn("updated -- run `kb setup` again", done.stdout)
        with open(self.installed, "rb") as f:
            self.assertEqual(f.read(), new_kb())
        self.assertTrue(os.stat(self.installed).st_mode & stat.S_IXUSR)
        self.assertEqual(os.listdir(os.path.dirname(self.installed)), ["kb"])
        self.assertEqual(self.ran_afterwards(), ["__after-update", "service refresh"])

    def test_through_a_link_the_program_is_replaced_and_the_link_stays(self):
        self.release()
        link = os.path.join(self.home, "kb-link")
        os.symlink(self.installed, link)
        installed, self.installed = self.installed, link
        self.assertEqual(self.update().returncode, 0)
        self.assertTrue(os.path.islink(link))
        with open(installed, "rb") as f:
            self.assertEqual(f.read(), new_kb())

    def failed(self, *needles):
        done = self.update()
        self.assertEqual(done.returncode, 1, done.stdout)
        for needle in needles:
            self.assertIn(needle, done.stderr)
        self.untouched()
        self.assertEqual(self.ran_afterwards(), [])

    def test_a_bad_checksum(self):
        self.release(checksum="0" * 64)
        self.failed("error: ", "checksum")

    def test_a_program_that_does_not_start(self):
        self.release(program=new_kb(starts=False))
        self.failed("error: ", "wouldn't start")

    def test_a_program_of_another_version(self):
        self.release(program=new_kb(says="1.0.0"))
        self.failed("error: ", "wouldn't start")

    def test_a_release_still_waiting_for_its_binaries(self):
        self.release(assets=(ASSET,))
        self.failed(f"error: kb {NEXT}", "try again in a few minutes")

    def test_a_download_that_fails(self):
        self.release()
        del self.server.files[f"/download/{ASSET}"]
        self.failed("error: ", "couldn't download")

    def test_stable_never_sees_a_beta(self):
        self.listing(("999.1.0-beta.2", True, False), ("999.1.0-beta.1", True, False), ("999.0.0", False, False))
        done = self.update("--check")
        self.assertEqual((done.returncode, done.stdout),
                         (1, "kb 999.0.0 is available (you have %s)\nrun `kb update` to upgrade\n" % CURRENT))
        self.assertEqual(self.server.requests, ["/repos/dantuck/pkb-cli/releases/latest"])

    def test_beta_takes_the_newest_beta(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        # listed in the order they were made, which is not the order of their versions
        self.listing(("999.0.1-beta.1", True, False), ("999.1.0-beta.10", True, False),
                     ("999.1.0-beta.9", True, False), ("999.0.0", False, False))
        done = self.update("--check")
        self.assertEqual((done.returncode, done.stdout),
                         (1, "kb 999.1.0-beta.10 is available (you have %s)\nrun `kb update` to upgrade\n" % CURRENT))
        self.assertEqual(self.server.requests, ["/repos/dantuck/pkb-cli/releases?per_page=30"])

    def test_beta_ignores_drafts(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.listing(("999.2.0-beta.1", True, True), ("999.1.0-beta.1", True, False))
        self.assertIn("kb 999.1.0-beta.1 is available", self.update("--check").stdout)

    def test_beta_is_taken_from_the_saved_channel_too(self):
        self.ok("config", "channel", "beta")
        self.listing(("999.1.0-beta.1", True, False), ("999.0.0", False, False))
        self.assertIn("kb 999.1.0-beta.1 is available", self.update("--check").stdout)

    def test_a_stable_release_newer_than_every_beta_wins(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.listing(("999.0.0", False, False), ("998.0.0-beta.3", True, False))
        done = self.update("--check")
        self.assertEqual((done.returncode, done.stdout),
                         (1, "kb 999.0.0 is available (you have %s)\n"
                             "channel: beta -- no beta is newer than this stable release yet\n"
                             "run `kb update` to upgrade\n" % CURRENT))

    def test_beta_with_no_beta_and_nothing_newer_says_so(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.listing((CURRENT, False, False))
        done = self.update()
        self.assertEqual((done.returncode, done.stdout, done.stderr),
                         (0, f"kb is up to date ({CURRENT})\n"
                             "channel: beta -- no beta is newer than this stable release yet\n", ""))
        self.untouched()

    def test_beta_installs_the_beta(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.listing(("999.1.0-beta.1", True, False), ("999.0.0", False, False), says="999.1.0-beta.1")
        done = self.update()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("kb 999.1.0-beta.1 is available", done.stdout)
        self.assertEqual(self.ran_afterwards(), ["__after-update", "service refresh"])

    def test_no_releases(self):
        done = self.update()
        self.assertEqual((done.returncode, done.stdout),
                         (0, f"kb {CURRENT}: no releases published for dantuck/pkb-cli yet\n"))

    def test_github_unreachable(self):
        self.env["PKB_CLI_API"] = "http://127.0.0.1:9"
        self.failed("error: couldn't check for updates: ")

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0, "root can write anywhere")
    def test_nowhere_to_write(self):
        self.release()
        folder = os.path.dirname(self.installed)
        os.chmod(folder, 0o555)
        self.addCleanup(os.chmod, folder, 0o755)
        self.failed("error: ", folder)

    def test_a_build_in_a_checkout_is_told_to_rebuild(self):
        self.release()
        checkout = os.path.join(self.home, "src")
        self.installed = os.path.join(checkout, "target", "release", "kb")
        os.makedirs(os.path.dirname(self.installed))
        os.makedirs(os.path.join(checkout, ".git"))
        open(os.path.join(checkout, "Cargo.toml"), "w").close()
        shutil.copy2(kb_argv()[0], self.installed)
        done = self.update()
        self.assertEqual(done.returncode, 1)
        self.assertIn("git pull && cargo build --release", done.stderr)
        self.assertEqual(self.server.requests, [])


@ONLY_THE_BINARY
class PanelUpdateTest(Installed, ChangeCase):
    """The same, from the web app's Manage panel."""

    def test_it_says_what_is_there(self):
        self.release()
        self.serve([self.installed])
        self.assertEqual(self.get("/api/admin/update"), {
            "mode": "release", "current": CURRENT, "latest": NEXT, "update_available": True,
            "can_update": True, "command": "kb update", "installer": None, "channel": "stable",
            "detail": f"kb {NEXT} is available (you have {CURRENT})", "error": None})
        self.untouched()

    def test_it_follows_the_channel(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.listing(("999.1.0-beta.1", True, False), ("999.0.0", False, False))
        self.serve([self.installed])
        said = self.get("/api/admin/update")
        self.assertEqual((said["channel"], said["latest"], said["update_available"]), ("beta", "999.1.0-beta.1", True))
        self.assertEqual(said["detail"], f"kb 999.1.0-beta.1 is available (you have {CURRENT})")
        self.listing(("999.0.0", False, False))
        said = self.get("/api/admin/update")
        self.assertEqual(said["detail"], f"kb 999.0.0 is available (you have {CURRENT})\n"
                                        "channel: beta -- no beta is newer than this stable release yet")

    def test_it_updates_and_leaves_restarting_to_a_job_of_its_own(self):
        self.release()
        mac = platform.system() == "Darwin"
        unit = ("Library/LaunchAgents/dev.pkb-cli.web.plist" if mac else ".config/systemd/user/kb-web.service")
        os.makedirs(os.path.dirname(os.path.join(self.home, unit)))
        self.write(unit, "", root=self.home)
        # a real one would restart this machine's own service
        self.fake("systemd-run")
        self.serve([self.installed])
        done = self.send("POST", "/api/admin/update")
        self.assertEqual((done["ok"], done["restart_scheduled"]), (True, True), done)
        self.assertIn("updated -- ", done["output"])
        # the server itself doesn't restart the service under its own request
        self.assertEqual(self.ran_afterwards(), ["__after-update"])
        [job] = self.calls("launchctl" if mac else "systemd-run")[-1:]
        self.assertEqual(job[-3:], [self.installed, "service", "refresh"])

    def test_with_nothing_to_update_nothing_restarts(self):
        self.release(version=CURRENT)
        self.serve([self.installed])
        done = self.send("POST", "/api/admin/update")
        self.assertEqual((done["ok"], done["restart_scheduled"]), (True, False), done)
        self.untouched()


if __name__ == "__main__":
    unittest.main()
