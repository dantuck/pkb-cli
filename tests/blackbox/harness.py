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
import textwrap
import unittest

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
CONTENT_DIRS = ["tutorials", "how-to", "reference", "explanation", "journal", "inbox", "sources"]


# What the binary says that the Python kb cannot (spec 0005): (the binary's wording, Python's). Comparisons
# with Python drop exactly these; test_capture_keep.py tests what they add.
ONLY_IN_THE_BINARY = [
    (",inbox} title", "} title"), (", explanation, inbox)", ", explanation)"),
    (",note}]", "}]"), (", explanation, note)", ", explanation)"),
    (",discard,keep}", ",discard}"), (", discard, keep)", ", discard)"),
    ("| keep | redirect", "| redirect"), ("reference explanation notes", "reference explanation"),
    ("'inbox', 'source', 'note')", "'inbox', 'source')"),
]


def as_python_says_it(text):
    for binary, python in ONLY_IN_THE_BINARY:
        text = text.replace(binary, python)
    return text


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
        self.bin = bin_dir = os.path.join(self.tmp, "bin")
        os.makedirs(bin_dir)
        os.symlink(shutil.which("git"), os.path.join(bin_dir, "git"))
        self.env = {
            "HOME": self.home, "PATH": os.pathsep.join([bin_dir, "/usr/bin", "/bin"]),
            "KB_CONFIG_DIR": os.path.join(self.home, ".config", "kb"),
            "PYTHONPATH": REPO, "EDITOR": "true", "TZ": "UTC", "LANG": "en_US.UTF-8",
            "GIT_CONFIG_NOSYSTEM": "1",
            # no test fetches an embedding model from the internet
            "HF_HUB_OFFLINE": "1",
            "GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@example.invalid",
            "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@example.invalid",
        }
        for repo in (self.root, self.project):
            self.git("init", "--quiet", cwd=repo)
        # These would act on the real login session if kb reached them, so every test gets stand-ins.
        # kb must find them on PATH: an absolute path would get past this.
        for name in ("launchctl", "systemctl", "loginctl", "osascript", "notify-send", "terminal-notifier",
                     "open", "xdg-open"):
            self.fake(name)

    def fake(self, name, code=""):
        """Put a program called `name` on kb's PATH. It logs its arguments, then runs the Python `code`
        (with `args`, `state`, a dict kept between calls, and `json` in scope)."""
        path = os.path.join(self.bin, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write(f"""#!{sys.executable}
import json, os, sys
name, args, base = {name!r}, sys.argv[1:], {self.tmp!r}
with open(os.path.join(base, name + ".calls"), "a") as log:
    log.write(json.dumps(args) + "\\n")
state_path = os.path.join(base, name + ".state")
state = json.load(open(state_path)) if os.path.exists(state_path) else {{}}
try:
{textwrap.indent(code or "pass", "    ")}
finally:
    with open(state_path, "w") as f:
        json.dump(state, f)
""")
        os.chmod(path, 0o755)

    def calls(self, name):
        """The argument list of every run of the fake `name`."""
        path = os.path.join(self.tmp, name + ".calls")
        if not os.path.exists(path):
            return []
        with open(path, encoding="utf-8") as f:
            return [json.loads(line) for line in f]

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

    def fzf_hint(self, text):
        """`text` where Python kb suggests fzf; the Rust kb has its own picker and says nothing."""
        return "" if os.environ.get("KB_BIN") else text

    def without_semantic(self):
        """Switch meaning search off, as it is for a Python kb without the extra. The Rust kb has it built
        in, and would report the model that no test downloads."""
        with open(os.path.join(self.root, ".pkb", "config.yml"), "w", encoding="utf-8") as f:
            f.write("semantic:\n  enabled: false\n")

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
