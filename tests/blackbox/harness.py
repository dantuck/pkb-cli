"""Run `kb` as a user would: a subprocess, a throwaway HOME, and nothing imported from pkb_cli.

`KB_BIN` chooses the kb under test (e.g. `KB_BIN=target/release/kb`); the default is this
checkout's Python one. See spec 0004, R2."""
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile
import unittest

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CONTENT_DIRS = ["tutorials", "how-to", "reference", "explanation", "journal", "inbox", "sources"]


def kb_argv():
    override = os.environ.get("KB_BIN")
    if not override:
        return [sys.executable, "-m", "pkb_cli"]
    argv = shlex.split(override)
    if os.sep in argv[0]:
        argv[0] = os.path.abspath(argv[0])
    return argv


class KbTestCase(unittest.TestCase):
    """A data repo (`self.root`, a git repo) and a project (`self.project`) in a private HOME."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = os.path.realpath(tmp.name)
        self.home = os.path.join(self.tmp, "home")
        self.root = os.path.join(self.tmp, "data")
        self.project = os.path.join(self.tmp, "my-app")
        for d in [self.home, self.project, os.path.join(self.root, ".pkb")] + \
                [os.path.join(self.root, d) for d in CONTENT_DIRS]:
            os.makedirs(d, exist_ok=True)
        # only git and the system tools: whatever bd, gh or fzf this machine has must not take part
        bin_dir = os.path.join(self.tmp, "bin")
        os.makedirs(bin_dir)
        os.symlink(shutil.which("git"), os.path.join(bin_dir, "git"))
        self.env = {
            "HOME": self.home, "PATH": os.pathsep.join([bin_dir, "/usr/bin", "/bin"]),
            "KB_CONFIG_DIR": os.path.join(self.home, ".config", "kb"),
            "PYTHONPATH": REPO, "EDITOR": "true", "TZ": "UTC", "LANG": "en_US.UTF-8",
            "GIT_CONFIG_NOSYSTEM": "1",
            "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
            "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid",
        }
        for repo in (self.root, self.project):
            self.git("init", "--quiet", cwd=repo)

    def git(self, *args, cwd=None):
        return subprocess.run(["git", *args], cwd=cwd or self.root, env=self.env, check=True,
                              capture_output=True, text=True).stdout

    def kb(self, *args, cwd=None):
        return subprocess.run([*kb_argv(), *args], cwd=cwd or self.root, env=self.env,
                              capture_output=True, text=True, timeout=60, stdin=subprocess.DEVNULL)

    def ok(self, *args, cwd=None):
        """stdout of a command that must succeed."""
        result = self.kb(*args, cwd=cwd)
        self.assertEqual(result.returncode, 0, f"kb {' '.join(args)}\n{result.stdout}{result.stderr}")
        return result.stdout

    def json(self, *args, cwd=None):
        """The one JSON value a successful `--json` command prints."""
        return json.loads(self.ok(*args, "--json", cwd=cwd))

    def fails(self, *args, cwd=None):
        """The error of a `--json` command that must fail: exit 1, nothing on stdout."""
        result = self.kb(*args, "--json", cwd=cwd)
        self.assertEqual((result.returncode, result.stdout), (1, ""), result.stderr)
        return json.loads(result.stderr)["error"]

    def read(self, path, root=None):
        with open(os.path.join(root or self.root, path), encoding="utf-8") as f:
            return f.read()

    def frontmatter(self, path):
        """The raw `key: value` lines of an entry's frontmatter, as written on disk."""
        match = re.match(r"---\n(.*?)\n---\n", self.read(path), re.S)
        self.assertIsNotNone(match, f"{path} has no frontmatter")
        return dict(line.split(": ", 1) for line in match.group(1).splitlines() if ": " in line)

    def new(self, type_="how-to", title="Rotate keys", *args):
        return self.json("new", type_, title, *args)
