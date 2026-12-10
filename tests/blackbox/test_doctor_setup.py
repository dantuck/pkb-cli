"""doctor and setup -- brew, bd, gh, glab and the schedulers are stand-ins."""
import os
import subprocess
import unittest

from .harness import KbTestCase

BD = """
if 'init' in args:
    os.makedirs('.beads', exist_ok=True)
    with open('.git/info/exclude', 'a') as f:
        f.write('.beads/\\n')
elif 'list' in args:
    print('[]')
"""

ENTRY = """---
id: {id}
title: {title}
type: {type}
tags: []
created: 2026-01-01T00:00:00+00:00
updated: {updated}
source: {source}
source_id: {source_id}
links: []
---
body
"""


class Case(KbTestCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)
        self.fake("gh")
        self.fake("glab")

    def write(self, path, text, root=None):
        full = os.path.join(root or self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)

    def entry(self, path, id, type="how-to", updated="2026-01-01T00:00:00+00:00", source="manual",
              source_id="null"):
        self.write(path, ENTRY.format(id=id, title=id, type=type, updated=updated, source=source,
                                      source_id=source_id))

    def doctor(self):
        result = self.kb("doctor")
        self.assertEqual(result.stderr, "")
        return result.returncode, result.stdout

    def setup_kb(self, *args, cwd=None):
        return self.ok("setup", "--yes", "--no-install", *args, cwd=cwd)


class DoctorTest(Case):
    def test_a_bare_repo_needs_setting_up_and_is_not_touched(self):
        code, out = self.doctor()
        self.assertEqual(code, 1)
        self.assertTrue(out.startswith("kb doctor\n\n  [ok]   frontmatter validates cleanly\n"), out)
        for line in ("[todo] no pre-commit hook installed\n           kb setup\n",
                     "[todo] no search index\n           kb index --full\n",
                     "[todo] no local bd store\n",
                     "[todo] auto-commit excludes missing (.pkb/fts.db, *.md.lock, .pkb/entry-new.lock, .pkb/health/)",
                     "[opt]  TODO reminders aren't scheduled"):
            self.assertIn(line, out)
        self.assertRegex(out, r"\n\d+ items need attention\.\n\Z")
        self.assertEqual(os.listdir(os.path.join(self.root, ".pkb")), [])

    def test_all_clear_after_setup(self):
        self.without_semantic()
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", "config")
        self.setup_kb()
        code, out = self.doctor()
        self.assertEqual(code, 0, out)
        self.assertIn("All clear.\n", out)
        for line in ("pre-commit hook is current", "search index is current (0 files)",
                     "auto-commit excludes (fts.db, entry locks) are in place",
                     "data repo is clean (auto-commit is keeping up)", "local bd store is present and git-excluded",
                     "no promoted entries are stale", "cursors.json looks sane"):
            self.assertIn(f"[ok]   {line}", out)

    def test_what_has_gone_wrong(self):
        self.setup_kb()
        self.entry("how-to/promoted.md", "2026-01-01-0001", source="memos", source_id="7")
        self.entry("sources/memos/7.md", "2026-01-01-0002", type="source", source="memos", source_id="7",
                   updated="2026-02-01T00:00:00+00:00")
        self.write("how-to/bad.md", "---\nid: nope\n---\n")
        self.write(".git/hooks/pre-commit", "#!/bin/sh\necho mine\n")
        self.write(".pkb/config.yml", "auto_pusj: true\ninbox_triage_days: soon\njust words\n")
        self.write(".pkb/cursors.json", '{"memos": {"since": "2999-01-01T00:00:00+00:00", "x": "never"}}')
        code, out = self.doctor()
        self.assertEqual(code, 1)
        for line in ("frontmatter validation is failing", ".git/hooks/pre-commit exists but isn't kb-managed",
                     "search index is stale (0 indexed vs 3 files on disk)",
                     "how-to/promoted.md is stale -- its source sources/memos/7.md was updated since promotion",
                     "uncommitted change(s) in the data repo",
                     "config.yml: line 3: 'just words' is not a `key: value` line",
                     "config.yml: unknown key `auto_pusj` (ignored)",
                     "config.yml: `inbox_triage_days` should be int, got 'soon'",
                     "cursors.json: memos.since = 2999-01-01T00:00:00+00:00 is in the future",
                     "cursors.json: memos.x = 'never' doesn't parse as a timestamp"):
            self.assertIn(line, out)
        self.assertNotIn("config.yml looks sane", out)

    def test_commits_waiting_to_be_pushed(self):
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--quiet", "--bare", remote)
        self.setup_kb()
        self.git("commit", "--quiet", "--allow-empty", "-m", "one")
        self.git("remote", "add", "origin", remote)
        branch = self.git("branch", "--show-current").strip()
        self.git("push", "--quiet", "-u", "origin", branch)
        self.assertIn(f"[ok]   up to date with origin/{branch}", self.doctor()[1])
        self.git("commit", "--quiet", "--allow-empty", "-m", "two")
        self.assertIn(f"1 commit(s) ahead of origin/{branch}, not yet pushed", self.doctor()[1])

    def test_a_project_using_specs_is_checked_too(self):
        self.setup_kb()
        os.makedirs(os.path.join(self.project, "docs", "specs"))
        result = self.kb("doctor", cwd=self.project)
        self.assertIn(f"[ok]   project {self.project} uses kb specs/AGENTS.md\n", result.stdout)
        self.assertNotIn("project docs, specs and agent files look consistent", result.stdout)
        self.assertIn("[todo] no AGENTS.md\n           kb agents init\n", result.stdout)

    def test_signed_out_of_a_forge(self):
        self.setup_kb()
        self.fake("gh", "sys.exit(1)")
        code, out = self.doctor()
        self.assertEqual(code, 1)
        self.assertIn("[todo] gh is installed but not authenticated\n           gh auth login\n", out)


class SetupTest(Case):
    def test_it_prepares_the_repo_and_can_be_run_again(self):
        out = self.setup_kb()
        for line in ("installed pre-commit hook", "search index built", "initialized a local bd store"):
            self.assertIn(f"[ok]   {line}", out)
        hook = self.read(".git/hooks/pre-commit")
        self.assertTrue(hook.startswith("#!/bin/sh\n# pkb-managed-hook"), hook)
        again = self.setup_kb()
        for line in ("pre-commit hook\n", "search index refreshed", "local bd (beads) store"):
            self.assertIn(f"[ok]   {line}", again)
        self.write(".git/hooks/pre-commit", hook + "# older\n")
        self.assertIn("[ok]   refreshed pre-commit hook path", self.setup_kb())
        self.entry("how-to/bad.md", "nope")
        self.git("add", "how-to/bad.md")
        with self.assertRaises(subprocess.CalledProcessError):
            self.git("commit", "-m", "bad entry")
        # nothing optional is turned on unasked, even with --yes
        self.assertFalse(os.path.lexists(os.path.join(self.home, ".claude", "skills", "kb")))
        self.assertEqual([c for c in self.calls("launchctl") if c[0] != "print"], [])

    def test_someone_elses_hook_is_left_alone(self):
        self.write(".git/hooks/pre-commit", "#!/bin/sh\necho mine\n")
        self.assertIn("exists and isn't our hook -- leaving it alone", self.setup_kb())
        self.assertEqual(self.read(".git/hooks/pre-commit"), "#!/bin/sh\necho mine\n")

    def test_a_new_machine_gets_a_central_repo(self):
        out = self.setup_kb(cwd=self.tmp)
        self.assertIn("[ok]   created central kb at ~/.pkb (none found)", out)
        central = os.path.join(self.home, ".pkb")
        self.assertTrue(os.path.isdir(os.path.join(central, ".git")))
        self.assertTrue(os.path.exists(os.path.join(central, ".git", "hooks", "pre-commit")))

    def test_a_skill_link_from_an_older_install_is_repointed(self):
        link = os.path.join(self.home, ".claude", "skills", "kb")
        os.makedirs(os.path.dirname(link))
        os.symlink(os.path.join(self.tmp, "old", "skills", "kb"), link)
        self.assertIn("repointed kb skill -> ", self.setup_kb())
        with open(os.path.join(link, "SKILL.md"), encoding="utf-8") as f:
            self.assertIn("name: kb", f.read())
        self.assertIn("[ok]   Claude Code skill (~/.claude/skills/kb)", self.setup_kb())

    def test_missing_tools_are_installed_with_brew(self):
        os.remove(os.path.join(self.bin, "bd"))
        self.fake("brew")
        out = self.ok("setup", "--yes")
        (call,), = [self.calls("brew")]
        self.assertEqual(call[0], "install")
        self.assertEqual(call[1:], sorted(call[1:]))
        self.assertLessEqual({"beads", "sops"}, set(call[1:]))
        self.assertIn(f"[ok]   installed missing deps via brew: {', '.join(call[1:])}", out)
        self.fake("brew", "sys.exit('no network')")
        result = self.kb("setup", "--yes")
        self.assertEqual(result.returncode, 1)
        self.assertIn("failed: no network", result.stdout)


if __name__ == "__main__":
    unittest.main()
