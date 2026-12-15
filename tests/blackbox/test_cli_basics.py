"""Help, version, a mistyped command, and `kb config`, `secrets` and `health`."""
import json
import os
import re
import unittest
from datetime import datetime, timedelta

from .harness import REPO, KbTestCase


class HelpTest(KbTestCase):
    def test_the_command_list(self):
        top = self.ok("help")
        for args in ((), ("-h",), ("--help",)):
            self.assertEqual(self.ok(*args), top)
        for text in ("usage: kb [-h] [--version] <command> ...\n", "commands:\n", "  search ", "  web (open) ",
                     "  kb sync all && kb triage\n"):
            self.assertIn(text, top)

    def test_help_for_one_command(self):
        self.assertIn("usage: kb new ", self.ok("new", "-h"))
        self.assertIn("--tags TAG,TAG", self.ok("new", "--help"))
        self.assertIn("usage: kb spec new ", self.ok("spec", "new", "-h"))
        self.assertEqual(self.ok("open", "-h"), self.ok("web", "-h"))
        self.assertIn("usage: kb web ", self.ok("web", "-h"))
        # anywhere on the line, and without doing anything
        self.assertIn("usage: kb new ", self.ok("new", "how-to", "A title", "-h"))
        self.assertFalse(os.path.exists(os.path.join(self.root, "how-to", "a-title.md")) or any("a-title" in name for name in os.listdir(os.path.join(self.root, "how-to"))))

    def test_bd_shows_its_own_help_only_when_asked_first(self):
        # everything after `bd` goes to bd, except a help flag straight after it
        for flag in ("-h", "--help"):
            self.assertIn("usage: kb bd ", self.ok("bd", flag))
        self.assertEqual(self.ok("bd", "-h"), self.ok("bd", "--help"))

    def test_version(self):
        self.assertRegex(self.ok("--version"), r"\Akb \d+\.\d+\.\d+\S*\n\Z")

    @unittest.skipUnless(os.environ.get("KB_BIN"), "an uninstalled Python kb doesn't know its version")
    def test_the_binary_says_the_release_it_is(self):
        # release-please bumps pyproject.toml, and tags the release with the same number
        with open(os.path.join(REPO, "pyproject.toml"), encoding="utf-8") as f:
            release = re.search(r'^version = "([^"]+)"', f.read(), re.M).group(1)
        self.assertEqual(self.ok("--version"), f"kb {release}\n")

    @unittest.skipUnless(os.environ.get("KB_BIN"), "Python kb's meaning search is an extra")
    def test_the_binary_does_not_talk_of_an_extra(self):
        page = self.ok("search", "-h")
        self.assertIn("--semantic", page)
        self.assertNotIn("extra", page)
        # nor of fzf, which the built-in picker replaced
        for command in ("search", "journal", "inbox", "tag", "link", "todo", "setup"):
            self.assertNotIn("fzf", self.ok(command, "-h"), command)

    @unittest.skipUnless(os.environ.get("KB_BIN"), "Python kb is put on PATH by its installer")
    def test_setup_says_which_folder_to_put_on_path(self):
        self.env["PATH"] = os.pathsep.join(
            part for part in self.env["PATH"].split(os.pathsep) if not os.path.exists(os.path.join(part, "kb")))
        out = self.ok("setup", "--yes", "--no-install")
        folder = os.path.dirname(os.path.realpath(os.path.join(REPO, os.environ["KB_BIN"])))
        self.assertIn("`kb` isn't on your PATH", out)
        self.assertIn(folder.replace(os.path.realpath(self.home), "~"), out)
        self.assertNotIn("pipx", out)

    def test_a_mistyped_command(self):
        for word, hint in (("serch", " -- did you mean 'search'?"), ("zzzzzz", "")):
            result = self.kb(word)
            self.assertEqual((result.returncode, result.stdout, result.stderr),
                             (2, "", "usage: kb [-h] [--version] <command> ...\n"
                                     f"kb: unknown command '{word}'{hint}\nrun `kb help` to see all commands\n"))


class ConfigTest(KbTestCase):
    def test_editor(self):
        del self.env["EDITOR"]
        path = os.path.join(self.home, ".config", "kb", "config.json")
        self.assertEqual(self.ok("config", "editor"), "editor: not set\n")
        self.assertEqual(self.ok("config", "editor", "true -w"),
                         "saved -- kb will use 'true -w' whenever $EDITOR isn't set\n")
        self.assertEqual(self.ok("config", "editor"), f"editor: true -w  (saved in {path})\n")
        self.assertIn("note: 'no-such-editor' isn't on PATH right now",
                      self.ok("config", "editor", "no-such-editor"))
        for bad in (" ", "a 'b"):
            result = self.kb("config", "editor", bad)
            self.assertEqual((result.returncode, result.stderr),
                             (1, f"error: '{bad}' doesn't look like a usable editor command "
                                 "(empty, or can't be parsed -- check quoting)\n"))
        self.env["EDITOR"] = "vim"
        self.assertEqual(self.ok("config", "editor"), "editor: vim  (from $EDITOR)\n")

    def test_channel(self):
        path = os.path.join(self.home, ".config", "kb", "config.json")
        self.assertEqual(self.ok("config", "channel"), "channel: stable  (the default)\n")
        self.assertEqual(self.ok("config", "channel", "beta"),
                         "saved -- channel: beta\n"
                         "a beta may write what stable does not read; `kb config channel stable` goes back\n")
        self.assertEqual(self.ok("config", "channel"), f"channel: beta  (saved in {path})\n")
        with open(path, encoding="utf-8") as f:
            self.assertEqual(json.load(f)["channel"], "beta")
        self.assertEqual(self.ok("config", "channel", "stable"), "saved -- channel: stable\n")
        self.assertEqual(self.ok("config", "channel"), f"channel: stable  (saved in {path})\n")
        # the editor next to it is not disturbed
        self.ok("config", "editor", "true -w")
        self.ok("config", "channel", "beta")
        with open(path, encoding="utf-8") as f:
            self.assertEqual(json.load(f), {"channel": "beta", "editor": "true -w"})

    def test_channel_from_the_environment_and_what_it_refuses(self):
        self.env["PKB_CLI_CHANNEL"] = "beta"
        self.assertEqual(self.ok("config", "channel"), "channel: beta  (from $PKB_CLI_CHANNEL)\n")
        self.env["PKB_CLI_CHANNEL"] = "nightly"  # not a channel: ignored
        self.assertEqual(self.ok("config", "channel"), "channel: stable  (the default)\n")
        del self.env["PKB_CLI_CHANNEL"]
        for bad in ("nightly", "", " beta", "BETA"):
            result = self.kb("config", "channel", bad)
            self.assertEqual((result.returncode, result.stdout, result.stderr),
                             (1, "", f"error: channel must be 'beta' or 'stable', not '{bad}'\n"))
        self.assertEqual(self.ok("config", "channel"), "channel: stable  (the default)\n")


class SecretsTest(KbTestCase):
    def test_hands_the_file_to_sops(self):
        result = self.kb("secrets")
        self.assertEqual(result.returncode, 1)
        self.assertIn("sops CLI not found -- install it", result.stderr)
        self.fake("sops", "open(os.path.join(base, 'editor'), 'w').write(os.environ.get('EDITOR', '')); sys.exit(3)")
        result = self.kb("secrets")
        self.assertEqual(result.returncode, 1)
        self.assertIn("error: no .sops.yaml in ", result.stderr)
        config = os.path.join(self.root, ".sops.yaml")
        with open(config, "w", encoding="utf-8") as f:
            f.write("creation_rules: []\n")
        del self.env["EDITOR"]
        self.ok("config", "editor", "true")
        # sops's own exit code comes through
        self.assertEqual(self.kb("secrets").returncode, 3)
        self.assertEqual(self.calls("sops")[-1],
                         ["--config", config, os.path.join(self.root, ".pkb", "secrets.enc.env")])
        with open(os.path.join(self.tmp, "editor"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "true")


class HealthTest(KbTestCase):
    def record(self, job, *runs, last_success=None):
        now = datetime.now().astimezone()
        folder = os.path.join(self.root, ".pkb", "health")
        os.makedirs(folder, exist_ok=True)
        data = [{"time": (now - timedelta(hours=hours)).isoformat(timespec="seconds"), "ok": ok, "errors": errors}
                for hours, ok, errors in runs]
        with open(os.path.join(folder, job + ".json"), "w", encoding="utf-8") as f:
            json.dump({"runs": data, "last_success": last_success}, f)
        return [run["time"] for run in data]

    def test_nothing_has_run(self):
        out = self.ok("health")
        self.assertTrue(out.startswith("no background runs recorded in the last 7 days\n"), out)
        self.assertIn("\n[todo] ", out)
        report = self.json("health")
        self.assertEqual((report["jobs"], report["errors"]), ([], []))
        self.assertEqual(sorted(report["services"]), ["kind", "remind", "supported", "sync", "web"])
        self.assertFalse(os.path.exists(os.path.join(self.root, ".pkb", "health")))

    def test_groups_errors_and_counts_failures_in_a_row(self):
        times = self.record("sync-github", (400, False, ["old"]), (3, True, []), (2, False, ["token=abc down"]),
                            (1, False, ["token=abc down"]), last_success="2026-01-01T00:00:00+00:00")
        web = self.record("web", (5, False, ["boom"]))
        report = self.json("health")
        self.assertEqual(report["jobs"], [
            {"job": "sync-github", "last_run": times[-1], "ok": False,
             "last_success": "2026-01-01T00:00:00+00:00", "failures_in_a_row": 2},
            {"job": "web", "last_run": web[0], "ok": False, "last_success": None, "failures_in_a_row": None}])
        self.assertEqual([(e["job"], e["count"], e["first"], e["last"]) for e in report["errors"]],
                         [("sync-github", 2, times[2], times[3]), ("web", 1, web[0], web[0])])
        out = self.ok("health")
        self.assertIn(f"sync-github    failing  last run {times[-1]}, last success 2026-01-01T00:00:00+00:00\n", out)
        self.assertIn(f"web            errors   last error {web[0]}\n", out)
        self.assertIn(f"\nsync-github: token=abc down\n  2x, {times[2]} to {times[3]}\n", out)
        self.assertNotIn("old", [e["message"] for e in report["errors"]])


if __name__ == "__main__":
    unittest.main()
