"""install.sh puts the released binary on a machine (spec 0004, T12). GitHub is a local server and
the released "kb" is a script that records how it was run."""
import hashlib
import json
import os
import platform
import shutil
import stat
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

SCRIPT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "install.sh")
ASSET = {("Darwin", "arm64"): "kb-aarch64-apple-darwin", ("Linux", "x86_64"): "kb-x86_64-unknown-linux-musl"}.get(
    (platform.system(), platform.machine()))


def released_kb(version="1.2.3", starts=True):
    if not starts:
        return b"#!/bin/sh\nexit 1\n"
    return (f'#!/bin/sh\n[ "$1" = --version ] && {{ echo "kb {version}"; exit 0; }}\n'
            'echo "$@" >> "$HOME/kb.log"\n').encode()


class Downloads(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.requests.append(self.path)
        body = self.server.files.get(self.path)
        self.send_response(200 if body is not None else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")

    def log_message(self, *args):
        pass


@unittest.skipUnless(ASSET and shutil.which("bash") and shutil.which("curl"), "no binary for this machine")
class InstallScriptTest(unittest.TestCase):
    def setUp(self):
        self.home = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.home)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Downloads)
        self.server.files, self.server.requests = {}, []
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.bin = os.path.join(self.home, ".local", "bin")
        self.kb = os.path.join(self.bin, "kb")
        self.env = {"HOME": self.home, "PATH": f"{self.bin}:/usr/bin:/bin",
                    "PKB_CLI_DOWNLOADS": f"http://127.0.0.1:{self.server.server_port}",
                    "PKB_CLI_API": f"http://127.0.0.1:{self.server.server_port}"}

    def release(self, program=None, checksum=None, at="latest/download"):
        program = released_kb() if program is None else program
        digest = checksum or hashlib.sha256(program).hexdigest()
        self.server.files = {f"/dantuck/pkb-cli/releases/{at}/{ASSET}": program,
                             f"/dantuck/pkb-cli/releases/{at}/{ASSET}.sha256": f"{digest}  {ASSET}\n".encode()}

    def install(self, *args):
        return subprocess.run(["bash", SCRIPT, *args], cwd=self.home, env=self.env, capture_output=True, text=True,
                              stdin=subprocess.DEVNULL, timeout=60)

    def read(self, *parts):
        with open(os.path.join(self.home, *parts), "rb") as f:
            return f.read()

    def put(self, path, content):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(content)
        os.chmod(path, 0o755)

    def test_it_installs_the_latest_release_and_sets_it_up(self):
        self.release()
        done = self.install()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.read(self.kb), released_kb())
        self.assertTrue(os.stat(self.kb).st_mode & stat.S_IXUSR)
        self.assertEqual(os.listdir(self.bin), ["kb"])
        self.assertEqual(self.read("kb.log"), b"setup --yes\n")
        self.assertIn("installed kb 1.2.3", done.stdout)
        self.assertNotIn("isn't on your PATH", done.stdout)

    def test_a_chosen_release_and_folder(self):
        self.release(at="download/v1.0.0")
        folder = os.path.join(self.home, "tools")
        self.env.update(PKB_CLI_REF="v1.0.0", PKB_CLI_BIN_DIR=folder)
        done = self.install()
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.read("tools", "kb"), released_kb())
        self.assertIn(f"{folder} isn't on your PATH", done.stdout)

    def test_running_it_again_replaces_the_binary_and_refreshes_services(self):
        self.put(self.kb, released_kb("1.0.0"))
        self.release()
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(self.read(self.kb), released_kb())
        self.assertEqual(self.read("kb.log"), b"setup --yes\nservice refresh\n")

    def refused(self, *needles, left=None):
        done = self.install()
        self.assertNotEqual(done.returncode, 0, done.stdout)
        for needle in needles:
            self.assertIn(needle, done.stderr)
        self.assertEqual(os.listdir(self.bin) if os.path.isdir(self.bin) else [], ["kb"] if left else [])
        if left:
            self.assertEqual(self.read(self.kb), left)
        self.assertFalse(os.path.exists(os.path.join(self.home, "kb.log")))

    def test_a_bad_checksum(self):
        self.release(checksum="0" * 64)
        self.refused("checksum")

    def test_a_binary_that_does_not_start(self):
        self.release(program=released_kb(starts=False))
        self.refused("wouldn't start")

    def test_no_binary_to_download(self):
        self.refused("couldn't download")

    def test_a_python_install_is_left_for_kb_update_to_move(self):
        # what uv and pipx leave on PATH: a link to a Python script in the tool's own environment
        script = os.path.join(self.home, "tools", "pkb-cli", "bin", "kb")
        python_kb = b"#!/somewhere/bin/python3\nfrom pkb_cli.cli import main\n"
        self.put(script, python_kb)
        os.makedirs(self.bin)
        os.symlink(script, self.kb)
        self.release()
        self.refused("run `kb update`", left=python_kb)
        self.assertTrue(os.path.islink(self.kb))

    def releases(self, *tags, says="1.2.3"):
        """The releases GitHub lists, in the order they were made, each with its binary."""
        program = released_kb(says)
        digest = hashlib.sha256(program).hexdigest()
        self.server.files = {"/repos/dantuck/pkb-cli/releases?per_page=30":
                             json.dumps([{"tag_name": tag, "draft": False} for tag in tags]).encode()}
        for tag in tags:
            where = f"/dantuck/pkb-cli/releases/download/{tag}/{ASSET}"
            self.server.files[where] = program
            self.server.files[where + ".sha256"] = f"{digest}  {ASSET}\n".encode()

    def test_beta_installs_the_newest_beta_and_joins_the_channel(self):
        # listed in the order they were made, which is not the order of their versions
        self.releases("v0.31.0-beta.2", "v0.31.0-beta.10", "v0.31.0-beta.9", "v0.30.0", says="0.31.0-beta.10")
        done = self.install("--beta")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("installed kb 0.31.0-beta.10", done.stdout)
        self.assertEqual(self.read("kb.log"), b"config channel beta\nsetup --yes\n")
        self.assertNotIn("no beta is newer", done.stdout)

    def test_beta_takes_a_stable_release_that_is_newer_than_every_beta_and_still_joins(self):
        self.releases("v0.31.0-beta.2", "v0.31.0", "v0.30.0", says="0.31.0")
        done = self.install("--beta")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertIn("installed kb 0.31.0", done.stdout)
        self.assertIn("no beta is newer than the stable release yet", done.stdout)
        self.assertEqual(self.read("kb.log"), b"config channel beta\nsetup --yes\n")

    def test_beta_of_a_chosen_release(self):
        self.releases("v0.31.0-beta.2", "v0.31.0-beta.1")
        self.env["PKB_CLI_REF"] = "v0.31.0-beta.1"
        done = self.install("--beta")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.read("kb.log"), b"config channel beta\nsetup --yes\n")
        self.assertEqual(self.server.requests, [f"/dantuck/pkb-cli/releases/download/v0.31.0-beta.1/{ASSET}",
                                                f"/dantuck/pkb-cli/releases/download/v0.31.0-beta.1/{ASSET}.sha256"])

    def test_without_beta_the_releases_list_is_never_asked_for_and_the_channel_is_left_alone(self):
        self.release()
        self.assertEqual(self.install().returncode, 0)
        self.assertEqual(self.read("kb.log"), b"setup --yes\n")
        self.assertFalse([path for path in self.server.requests if "per_page" in path])

    def test_beta_with_no_releases_to_find(self):
        self.server.files = {"/repos/dantuck/pkb-cli/releases?per_page=30": b"[]"}
        done = self.install("--beta")
        self.assertEqual(done.returncode, 1)
        self.assertIn("couldn't find a release", done.stderr)
        self.assertEqual(os.listdir(self.bin) if os.path.isdir(self.bin) else [], [])

    def test_beta_when_github_cannot_be_reached(self):
        self.env["PKB_CLI_API"] = "http://127.0.0.1:9"
        done = self.install("--beta")
        self.assertEqual(done.returncode, 1)
        self.assertIn("couldn't list the releases", done.stderr)
        self.assertEqual(os.listdir(self.bin) if os.path.isdir(self.bin) else [], [])

    def test_no_install_tells_setup_to_install_nothing_else(self):
        self.release()
        done = self.install("--no-install")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.read("kb.log"), b"setup --yes --no-install\n")

    def test_no_install_with_beta(self):
        self.releases("v1.3.0-beta.1", "v1.2.3")
        done = self.install("--beta", "--no-install")
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertEqual(self.read("kb.log"), b"config channel beta\nsetup --yes --no-install\n")

    def test_an_option_it_does_not_know_installs_nothing(self):
        self.release()
        done = self.install("--nightly")
        self.assertEqual(done.returncode, 1)
        self.assertIn("unknown option '--nightly'", done.stderr)
        self.assertIn("--beta", done.stderr)
        self.assertFalse(os.path.exists(self.bin))


if __name__ == "__main__":
    unittest.main()
