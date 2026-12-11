"""Moving real old installs to the binary with their own `kb update` (spec 0004, T11: R5, R7).

Each test installs an old release with `uv` or `pipx`, sets up a data repo, a web service and a
second repo kb isn't told about, and runs that release's own `kb update` against a fake GitHub that
offers this checkout as the newest release (the bridge) and serves the binary built from it. It
needs `uv` or `pipx`, `git`, `curl`, `openssl`, the network (for build tools), and a built binary:

    cargo build --release
    PKB_UPGRADE_TESTS=1 python3 -m unittest discover -s tests/upgrade -v

`KB_BIN` names another binary. `UPGRADE_FROM` (space-separated tags) replaces the versions tried."""
import hashlib
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, REPO)
sys.path.insert(0, HERE)

from fakegithub import FakeGitHub  # noqa: E402
from pkb_cli import migrate  # noqa: E402

BINARY = os.environ.get("KB_BIN") or os.path.join(REPO, "target", "release", "kb")
ASSET = migrate.asset_name(platform.system(), platform.machine())
SLUG = "dantuck/pkb-cli"
with open(os.path.join(REPO, "pyproject.toml"), encoding="utf-8") as f:
    VERSION = re.search(r'^version = "([^"]+)"', f.read(), re.M).group(1)
INSTALLERS = [name for name in ("uv", "pipx") if shutil.which(name)]
# v0.2.0 is the first with `kb service refresh`, v0.13.0 the first with updater.py, the last is the current release
FROM = os.environ.get("UPGRADE_FROM", "v0.2.0 v0.13.0 v0.29.2").split()
MAC = sys.platform == "darwin"


def pick_python():
    """An interpreter whose TLS is OpenSSL, which honours SSL_CERT_FILE (the fake GitHub needs that);
    Apple's own Python 3.9 uses LibreSSL, which doesn't. `UPGRADE_PYTHON` chooses one."""
    found = []
    for folder in os.environ.get("PATH", "").split(os.pathsep):
        if os.path.isdir(folder):
            found += [os.path.join(folder, n) for n in sorted(os.listdir(folder), reverse=True)
                      if re.fullmatch(r"python3(\.\d+)?", n)]
    for path in [os.environ.get("UPGRADE_PYTHON"), *found]:
        if path and os.path.isfile(path):
            said = subprocess.run([path, "-c", "import ssl; print(ssl.OPENSSL_VERSION)"], capture_output=True, text=True)
            if said.stdout.startswith("OpenSSL"):
                return path
    return None


PYTHON = pick_python()


def run(argv, **kwargs):
    return subprocess.run(argv, capture_output=True, text=True, timeout=600, **kwargs)


class Quiet(SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


@unittest.skipUnless(os.environ.get("PKB_UPGRADE_TESTS") == "1" and ASSET and INSTALLERS and PYTHON and os.path.exists(BINARY),
                     "set PKB_UPGRADE_TESTS=1, with uv or pipx and a built binary (see the module's docstring)")
class UpgradeCase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.shared = tempfile.mkdtemp(prefix="upgrade.")
        # every release there is, and this checkout as the newest, for `git+https://github.com/...` to land on
        cls.bare = os.path.join(cls.shared, "bridge.git")
        run(["git", "clone", "--bare", "-q", REPO, cls.bare], check=True)
        run(["git", "--git-dir", cls.bare, "tag", "-f", "v99.0.0", "HEAD"], check=True)
        cls.github = FakeGitHub("v99.0.0")
        cls.downloads = os.path.join(cls.shared, "downloads")
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Quiet, directory=cls.downloads))
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.github.close()
        shutil.rmtree(cls.shared, ignore_errors=True)
        shutil.rmtree(cls.github.dir, ignore_errors=True)

    def setUp(self):
        self.home = os.path.realpath(tempfile.mkdtemp(prefix="home.", dir=self.shared))
        self.bin = os.path.join(self.home, ".local", "bin")
        tools = os.path.join(self.home, "tools")
        os.makedirs(self.bin)
        os.makedirs(tools)
        # only what kb needs, so that a machine's brew, bd or gh are not touched; and a launchctl and
        # systemctl that do nothing, so that the real user's jobs are not
        for name in ("uv", "pipx", "git", "curl", "openssl"):
            found = shutil.which(name)
            if found:
                os.symlink(found, os.path.join(tools, name))
        for name in ("launchctl", "systemctl"):
            path = os.path.join(tools, name)
            with open(path, "w") as f:
                f.write("#!/bin/sh\nexit 0\n")
            os.chmod(path, 0o755)
        self.env = {
            "HOME": self.home, "PATH": os.pathsep.join([self.bin, tools, "/usr/bin", "/bin"]), "LANG": "C.UTF-8",
            "UV_TOOL_DIR": os.path.join(self.home, "uvtools"), "UV_TOOL_BIN_DIR": self.bin,
            "UV_CACHE_DIR": os.path.join(self.shared, "uvcache"), "PIP_CACHE_DIR": os.path.join(self.shared, "pipcache"),
            "PIPX_HOME": os.path.join(self.home, "pipx"), "PIPX_BIN_DIR": self.bin,
            "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": f"url.file://{self.bare}.insteadOf",
            "GIT_CONFIG_VALUE_0": f"https://github.com/{SLUG}",
            "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.com",
            "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.com",
            "UV_PYTHON": PYTHON, "PIPX_DEFAULT_PYTHON": PYTHON, "HF_HUB_OFFLINE": "1", "PKB_CLI_DOWNLOADS": f"http://127.0.0.1:{self.server.server_port}",
        }
        self.addCleanup(shutil.rmtree, self.home, True)
        self.github.latest = "v99.0.0"
        self.release()

    # -- the machine

    def kb(self, *args, cwd=None, proxy=False):
        env = {**self.env, **(self.github.env() if proxy else {})}
        return run(["kb", *args], cwd=cwd or self.home, env=env, stdin=subprocess.DEVNULL)

    def kb_ok(self, *args, **kwargs):
        done = self.kb(*args, **kwargs)
        self.assertEqual(done.returncode, 0, f"kb {' '.join(args)}\n{done.stdout}\n{done.stderr}")
        return done

    def install_old(self, installer, tag):
        spec = f"git+https://github.com/{SLUG}@{tag}"
        argv = ["uv", "tool", "install", "--force", spec] if installer == "uv" else ["pipx", "install", "--force", spec]
        done = run(argv, env=self.env)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)

    def set_up_repos(self):
        """The central repo with its hook, a web service, and a second repo that nothing refers to."""
        self.central = os.path.join(self.home, ".pkb")
        self.kb_ok("setup", "--yes")
        self.other = os.path.join(self.home, "other")
        os.makedirs(os.path.join(self.other, ".pkb"))
        run(["git", "init", "-q"], cwd=self.other, env=self.env, check=True)
        self.kb_ok("setup", "--yes", cwd=self.other)
        self.kb_ok("service", "install", cwd=self.central)
        self.python_hook = self.hook(self.central)
        self.assertIn("pkb_cli.validate_frontmatter", self.python_hook, "the old kb wrote another kind of hook")

    def hook(self, repo):
        with open(os.path.join(repo, ".git", "hooks", "pre-commit"), encoding="utf-8") as f:
            return f.read()

    def release(self, program=None, checksum=None):
        """What the fake GitHub serves as the binary of the bridge's version."""
        folder = os.path.join(self.downloads, *SLUG.split("/"), "releases", "download", f"v{VERSION}")
        shutil.rmtree(self.downloads, ignore_errors=True)
        os.makedirs(folder)
        if program is None:
            with open(BINARY, "rb") as f:
                program = f.read()
        with open(os.path.join(folder, ASSET), "wb") as f:
            f.write(program)
        with open(os.path.join(folder, ASSET + ".sha256"), "w") as f:
            f.write(f"{checksum or hashlib.sha256(program).hexdigest()}  {ASSET}\n")
        # the binary's own answer to "what is the latest release", over plain HTTP: it checks
        # certificates with the operating system, which doesn't know the fake GitHub's
        api = os.path.join(self.downloads, "repos", *SLUG.split("/"), "releases")
        os.makedirs(api)
        with open(os.path.join(api, "latest"), "w") as f:
            f.write(f'{{"tag_name": "v{VERSION}", "assets": []}}')

    def installed(self):
        return os.path.join(self.bin, "kb")

    # -- what a move leaves

    def assertPython(self):
        """kb is still the Python one, and everything it wrote still works."""
        self.assertTrue(os.path.islink(self.installed()), "kb on PATH was replaced")
        self.assertEqual(self.kb_ok("--version").stdout.strip(), f"kb {VERSION}")
        self.assertEqual(self.hook(self.central), self.python_hook)
        self.assertEqual(self.hook(self.other), self.python_hook.replace(self.central, self.other))
        self.assertEqual([n for n in os.listdir(self.bin) if n != "kb"], [], "something was left in the bin folder")
        self.assertIn(self.commit_in(self.central, "after a refused move"), ("allowed",))

    def assertMoved(self):
        kb = self.installed()
        self.assertFalse(os.path.islink(kb))
        with open(kb, "rb") as f:
            self.assertNotEqual(f.read(2), b"#!", "kb is still a script")
        self.assertEqual(self.kb_ok("--version").stdout.strip(), f"kb {VERSION}")
        self.assertEqual(os.listdir(self.bin), ["kb"])
        wanted = f'#!/bin/sh\n# pkb-managed-hook -- regenerated by `kb setup`, do not hand-edit\nexec "{kb}" validate\n'
        self.assertEqual(self.hook(self.central), wanted)
        # the web service now starts the binary
        if MAC:
            import plistlib
            with open(os.path.join(self.home, "Library", "LaunchAgents", "dev.pkb-cli.web.plist"), "rb") as f:
                self.assertEqual(plistlib.load(f)["ProgramArguments"][0], kb)
        else:
            with open(os.path.join(self.home, ".config", "systemd", "user", "kb-web.service"), encoding="utf-8") as f:
                self.assertRegex(f.read(), rf"(?m)^ExecStart={re.escape(kb)} ")
        # kb has no record of the second repo, and its hook still names the interpreter that is gone
        self.assertIn("pkb_cli.validate_frontmatter", self.hook(self.other))
        self.assertIn(self.commit_in(self.other, "after the move"), ("allowed",))
        refused = self.commit_in(self.other, "bad", valid=False)
        self.assertEqual(refused, "refused")
        # doctor has no complaint about what moved. (It may have others: the search model can't be fetched
        # offline, a machine's gh may not be signed in, and an old release's repo lacks what `kb setup` adds.)
        doctor = self.kb("doctor", cwd=self.central).stdout
        self.assertIn("[ok]   pre-commit hook is current", doctor)
        moved = ("hook", "service", "PATH", "interpreter", "install", "stale")
        self.assertEqual([line for line in doctor.splitlines() if line.startswith("  [todo]") and
                          any(word in line for word in moved)], [], doctor)

    def commit_in(self, repo, title, valid=True):
        """"allowed" if the repo's pre-commit hook let a commit through, else "refused"."""
        if valid:
            done = self.kb("new", "how-to", title, "--body", "text", cwd=repo)
            return "allowed" if done.returncode == 0 else f"refused: {done.stdout}{done.stderr}"
        with open(os.path.join(repo, "how-to", "broken.md"), "w", encoding="utf-8") as f:
            f.write("---\ntitle: Broken\n---\n")
        run(["git", "add", "-A"], cwd=repo, env=self.env)
        done = run(["git", "commit", "-qm", "broken"], cwd=repo, env=self.env)
        return "refused" if done.returncode != 0 else "allowed"

    def update(self):
        return self.kb("update", cwd=self.central, proxy=True)


def scenario(installer, tag):
    def test(self):
        self.install_old(installer, tag)
        self.set_up_repos()
        done = self.update()
        self.assertEqual(done.returncode, 0, f"{done.stdout}\n{done.stderr}")
        self.assertIn("moved to the kb binary", done.stdout)
        self.assertMoved()
        # and from here the binary updates itself: nothing is newer than the bridge's version
        self.env["PKB_CLI_API"] = self.env["PKB_CLI_DOWNLOADS"]
        self.assertEqual(self.kb_ok("update").stdout, f"kb is up to date ({VERSION})\n")
    return test


class UpgradeTest(UpgradeCase):
    def test_a_release_before_service_refresh_moves_on_its_next_update(self):
        # v0.1.x never runs `kb service refresh`, so the update ends on the bridge, whose own update moves
        installer = INSTALLERS[0]
        self.install_old(installer, "v0.1.2")
        self.kb_ok("setup", "--yes")
        self.central = os.path.join(self.home, ".pkb")
        self.python_hook = self.hook(self.central)
        first = self.update()
        self.assertEqual(first.returncode, 0, f"{first.stdout}\n{first.stderr}")
        self.assertTrue(os.path.islink(self.installed()), first.stdout)
        self.assertEqual(self.kb_ok("--version").stdout.strip(), f"kb {VERSION}")
        second = self.kb_ok("update", cwd=self.central, proxy=True)
        self.assertIn("moved to the kb binary", second.stdout)
        self.assertFalse(os.path.islink(self.installed()))

    def refused_then_retried(self, why):
        """The move fails for `why`; the Python kb is as it was, says so, and the next update moves."""
        installer = INSTALLERS[0]
        self.install_old(installer, FROM[-1])
        self.set_up_repos()
        done = self.update()
        self.assertEqual(done.returncode, 0, f"{done.stdout}\n{done.stderr}")
        self.assertIn(why, done.stdout)
        self.assertIn("the Python kb stays", done.stdout)
        self.assertPython()
        return done

    def test_a_blocked_download(self):
        shutil.rmtree(self.downloads)
        os.makedirs(self.downloads)
        self.refused_then_retried("couldn't download")
        self.release()
        again = self.kb_ok("update", cwd=self.central, proxy=True)
        self.assertIn("moved to the kb binary", again.stdout)
        self.assertMoved()

    def test_a_bad_checksum(self):
        self.release(checksum="0" * 64)
        self.refused_then_retried("checksum")
        self.release()
        self.assertIn("moved to the kb binary", self.kb_ok("update", cwd=self.central, proxy=True).stdout)

    def test_a_binary_that_will_not_start(self):
        self.release(program=b"#!/bin/sh\nexit 1\n")
        self.refused_then_retried("wouldn't start")
        self.release()
        self.assertIn("moved to the kb binary", self.kb_ok("update", cwd=self.central, proxy=True).stdout)


for _installer in INSTALLERS:
    for _tag in FROM:
        setattr(UpgradeTest, f"test_from_{_tag.replace('.', '_')}_with_{_installer}", scenario(_installer, _tag))


if __name__ == "__main__":
    unittest.main()
