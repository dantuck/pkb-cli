"""Scenarios: run a list of commands and compare everything they print and write with a recording.

The recordings in `golden/` come from the Python kb (spec 0004, T14), so a scenario fails on the Rust
kb wherever it differs. To record or re-record, run with the Python kb and `KB_GOLDEN=update`, then
read the diff: a recording is only as right as the kb that made it.
"""
import calendar
import difflib
import http.client
import json
import os
import re
import socket
import subprocess
import time
from datetime import datetime, timedelta, timezone

from .harness import KbTestCase, as_python_says_it, kb_argv

GOLDEN = os.path.join(os.path.dirname(os.path.abspath(__file__)), "golden")


class Scenario(KbTestCase):
    #: whether the test makes entries on the days `kb journal` looks back to
    looks_back = False

    def setUp(self):
        super().setUp()
        self.log = []
        self.began = datetime.now(timezone.utc)
        # A CI runner has gh, rg or fzf in /usr/bin and a laptop may not, which would change what `kb doctor`
        # says. So kb sees a copy of the system tools without the ones it looks for.
        apart = {"gh", "glab", "bd", "rg", "fzf", "sops"}
        tools = os.path.join(self.tmp, "system-tools")
        os.makedirs(tools)
        for part in ("/usr/bin", "/bin"):
            for name in sorted(os.listdir(part)) if os.path.isdir(part) else []:
                link = os.path.join(tools, name)
                if name not in apart and not os.path.lexists(link):
                    os.symlink(os.path.join(part, name), link)
        self.env["PATH"] = os.pathsep.join([self.bin, tools])

    def put(self, path, text, root=None):
        """Write a file the way a person or another tool would, without asking kb."""
        full = os.path.join(root or self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8", newline="") as f:
            f.write(text)

    def entry(self, path, id, title="A note", type="how-to", extra="", body="\nbody\n", root=None):
        self.put(path, f'---\nid: {id}\ncreated: "2026-01-01T00:00:00+00:00"\nupdated: "2026-01-01T00:00:00+00:00"\n'
                       f'type: {type}\nextension: null\nsource: manual\nsource_id: null\ntags: []\nlinks: []\n'
                       f'title: "{title}"\n{extra}---\n{body}', root)

    def step(self, *args, cwd=None, stdin=None, env=None):
        result = subprocess.run([*kb_argv(), *args], cwd=cwd or self.root, env={**self.env, **(env or {})},
                                capture_output=True, text=True, timeout=120,
                                stdin=subprocess.DEVNULL if stdin is None else None, input=stdin)
        self.log.append(f"$ kb {' '.join(args)}  # exit {result.returncode}\n{self.canonical(result.stdout)}"
                        + (f"--stderr--\n{self.canonical(result.stderr)}" if result.stderr else ""))
        return result

    @staticmethod
    def canonical(text):
        """JSON read by content: spacing, and the order of keys, are not what a script depends on. The Python
        kb's hint to install fzf is left out, as the Rust kb has its own picker, and so are trailing blank lines."""
        text = "\n".join(line for line in text.split("\n") if not line.startswith("(install fzf for an interactive picker"))
        text = text.replace("  (install fzf for an interactive picker)", "")
        text = text.rstrip("\n") + "\n" if text.strip() else text
        def one(chunk):
            try:
                return json.dumps(json.loads(chunk), sort_keys=True, ensure_ascii=False)
            except ValueError:
                return chunk
        return one(text) + "\n" if text.strip().startswith(("{", "[")) and one(text) != text else "\n".join(
            one(line) if line.startswith("{") else line for line in text.split("\n"))

    def note(self, text):
        self.log.append(f"# {text}\n")

    def tree(self, root=None, skip=(".git", ".pkb")):
        """Every file under the repo, with its text, as the end of a recording."""
        base = root or self.root
        self.log.append("=== files ===\n")
        for folder, dirs, files in os.walk(base):
            dirs[:] = sorted(d for d in dirs if d not in skip)
            # a new entry's name starts with the time it was made: sorting by what follows keeps the order the same on every run
            for name in sorted(files, key=lambda n: (re.sub(r"^\d{4}-\d{2}-\d{2}-\d{4}(-\d+)?-?", "", n), n)):
                if name.endswith((".db", ".db-shm", ".db-wal")):
                    continue  # the search index is derived, and binary
                path = os.path.join(folder, name)
                with open(path, encoding="utf-8", errors="replace") as f:
                    text = f.read()
                if name.endswith(".json"):
                    text = self.canonical(text)
                self.log.append(f"### {os.path.relpath(path, base)}\n{text}")

    @staticmethod
    def look_back_days():
        """The days `kb journal` looks back to from today -- a week, a month, and each year -- by name."""
        now = datetime.now(timezone.utc).date()
        days = [("-1w", now - timedelta(days=7))]
        month = now.month - 1 or 12
        year = now.year - (1 if now.month == 1 else 0)
        days.append(("-1m", now.replace(year=year, month=month, day=min(now.day, calendar.monthrange(year, month)[1]))))
        for back in range(1, 11):
            try:
                days.append((f"-{back}y", now.replace(year=now.year - back)))
            except ValueError:
                days.append((f"-{back}y", now.replace(year=now.year - back, day=28)))
        return [(label, day.isoformat()) for label, day in days]

    @staticmethod
    def without_what_differs_on_purpose(text):
        """What `kb doctor` says about the things the Rust kb does differently by design: meaning search is
        built in, and there is no pipx or fzf. A count of what needs attention goes with them."""
        out, skipping = [], False
        for line in text.split("\n"):
            first = re.match(r"\s+\[(todo|opt)\]\s+(.*)", line)
            if first:
                skipping = bool(re.match(r"(semantic |`kb` isn't on your PATH)", first.group(2)))
            elif not line.startswith("           "):
                skipping = False
            if skipping or line.startswith("semantic index skipped"):
                continue
            out.append(line)
        text = "\n".join(out)
        # Python 3.12 no longer quotes the choices in an argparse error
        text = re.sub(r"\(choose from [^)]*\)", lambda m: m.group(0).replace("'", ""), text)
        # Python 3.15 suggests a choice
        text = re.sub(r", maybe you meant '[^']*'\?", "", text)
        # why a connection failed is the operating system's wording (and Python's)
        text = re.sub(r"(?m)(failed to reach memos API at .*?update_time\+asc|failed to reach memos API at http\S+?)(: | <urlopen).*?(\"|$)",
                      r"\1: <REASON>\3", text)
        text = re.sub(r'(failed to reach memos API at \w+://\S+?/api/v1/memos) [^"]*', r"\1: <REASON>", text)
        text = re.sub(r"(?m)^(error: unexpected [^\n:]*(?:response|output)): .*$", r"\1: <REASON>", text)
        text = re.sub(r'(unexpected [^":]*(?:response|output)): [^"]*', r"\1: <REASON>", text)
        text = re.sub(r'"pkb-cli [^"]*"', '"<UPDATE STATE>"', text)
        text = re.sub(r"(\[ok\]\s+)pkb-cli [^\\\"\n]*", r"\1<UPDATE STATE>", text)
        text = re.sub(r'("version": )"[^"]*"', r'\1"<VERSION>"', text)
        text = text.replace(", fzf (`fzf`)", "")
        text = as_python_says_it(text)
        return re.sub(r"(?m)^\d+ items? needs? attention\.$", "<N> need attention.", text)

    def normalised(self):
        text = "\n".join(self.log)
        text = text.replace(self.tmp, "<TMP>")
        text = text.replace("rg/fzf not found", "rg not found").replace("brew install ripgrep fzf", "brew install ripgrep")
        text = self.without_what_differs_on_purpose(text)
        # which release this is, and whether a checkout of it is behind its remote, depends on where it runs
        text = re.sub(r"(?m)^(\s+\[ok\]\s+)pkb-cli .*$", r"\1<UPDATE STATE>", text)
        text = text.replace(" (install fzf and run from a terminal for a picker)", " (run from a terminal for a picker)")
        text = re.sub(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(\+00:00|Z)?", "<TIME>", text)
        today = datetime.now(timezone.utc).strftime("%Y-%m-%d")
        # only where a test made entries on those days: elsewhere a date of its own can be one of them
        for label, day in self.look_back_days() if self.looks_back else []:
            text = text.replace(day, f"<TODAY{label}>")
        text = text.replace(today, "<TODAY>")
        text = re.sub(r"journal/\d{4}/\d{2}/(<TODAY)", r"journal/<Y>/<M>/\1", text)
        text = text.replace(f'"months": ["{today[:7]}"]', '"months": ["<THIS MONTH>"]')
        # the month `kb journal rollup` takes when none is named
        last_month = (datetime.now(timezone.utc).replace(day=1) - timedelta(days=1)).strftime("%Y-%m")
        text = text.replace(f"no journal entries found for {last_month}", "no journal entries found for <LAST MONTH>")
        text = re.sub(r"<TODAY>-\d{4}(-\d+)?", "<NEWID>", text)
        text = re.sub(r"(?<![\d:])\d{2}:\d{2}(?![\d:])", "<HM>", text)
        text = re.sub(r"\b[0-9a-f]{40}\b", "<SHA>", text)
        text = text.replace("optional arguments:", "options:")
        # how old something is grows by a day, every day
        text = re.sub(r'("age_days": )\d+', r"\1<N>", text)
        text = re.sub(r"(?<=\s)\d+d(?=[\s)])", "<N>d", text)
        # an id made now ends in the minute it was made, which is not the same on every run
        minutes = {(self.began + timedelta(minutes=n)).strftime("%H%M") for n in range(-1, 2 + int((datetime.now(timezone.utc) - self.began).total_seconds() // 60))}
        # (an id the test chose itself, on one of these days, can end in any minute and is left alone)
        chosen = r"(?!(?:1999-01-01|2000-01-01|2026-01-0[1-5]|2026-02-28)-)"
        text = re.sub(chosen + r"(\d{4}-\d{2}-\d{2}-)(" + "|".join(sorted(minutes)) + r")\b", r"\1<MIN>", text)
        return text

    @staticmethod
    def without_update_state(text):
        """kb doctor says where this kb stands against its releases or its git remote, and which of
        those it says depends on where it runs: a checkout on a branch with a remote says one thing,
        a detached one (a pull request's) says nothing, and the binary says its version. So the line
        is left out of what is compared, wherever it is: a line of text, inside a JSON string, or the
        last item of a JSON list."""
        text = re.sub(r"(?m)^[ \t]+\[ok\][ \t]+<UPDATE STATE>\n", "", text)
        text = text.replace("\\n  [ok]   <UPDATE STATE>", "")
        return text.replace(', "<UPDATE STATE>"', "")

    def check(self, name):
        path = os.path.join(GOLDEN, name + ".txt")
        got = self.without_update_state(self.normalised())
        if os.environ.get("KB_GOLDEN") == "update":
            self.assertFalse(os.environ.get("KB_BIN"), "record with the Python kb")
            os.makedirs(GOLDEN, exist_ok=True)
            with open(path, "w", encoding="utf-8") as f:
                f.write(got)
            return
        with open(path, encoding="utf-8") as f:
            want = self.without_update_state(f.read())
        if got != want:
            diff = "\n".join(difflib.unified_diff(want.split("\n"), got.split("\n"), "python", "this kb", lineterm="", n=2))
            self.fail(f"{name} differs from the recording:\n{diff[:6000]}")


class WebScenario(Scenario):
    """A scenario whose steps are requests to `kb web`: what it answers, and the files that changed after."""

    def serve(self, *, env=None):
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        server = subprocess.Popen([*kb_argv(), "web", "--port", str(self.port), "--no-open"], cwd=self.root,
                                  env={**self.env, **(env or {})}, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(server.wait, 10)
        self.addCleanup(server.terminate)
        for _ in range(100):
            try:
                conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
                conn.request("GET", "/api/health")
                conn.getresponse().read()
                return
            except OSError:
                time.sleep(0.1)
        self.fail("kb web didn't start")

    def call(self, method, path, body=None, raw=None, headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=30)
        data = raw if raw is not None else (None if body is None else json.dumps(body))
        conn.request(method, path, body=data, headers=headers or {})
        res = conn.getresponse()
        text = res.read().decode("utf-8", "replace")
        conn.close()
        shown = self.canonical(text) if text.strip().startswith(("{", "[")) else f"<{len(text)} bytes of {res.getheader('Content-Type')}>\n"
        sent = "" if body is None and raw is None else " " + (raw if raw is not None else json.dumps(body, sort_keys=True))
        self.log.append(f"{method} {path}{sent}  # {res.status}\n{shown}")
