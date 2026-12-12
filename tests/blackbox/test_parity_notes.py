"""Scenarios for the journal and for search, including the inputs that go wrong."""
import os
import unittest

from .scenario import Scenario


class JournalScenario(Scenario):
    def test_days_lists_filters_and_monthly_rollups(self):
        self.without_semantic()
        for args in (("2026-01-15", "-m", "first note"), ("2026-01-15", "-m", "second note", "--tag", "work"),
                     ("2026-01-20", "-m", "later", "--tag", "work", "--tag", "home"), ("2026-02-03", "-m", "feb note"),
                     ("2025-12-31", "-m", "old note"), ("2026-01-15", "-m"), ("2026-01-16", "--json"), ("2026-01-15", "--json"),
                     ("list",), ("list", "--json"), ("list", "--limit", "2"), ("list", "--before", "2026-02-01"),
                     ("list", "--before", "2026-02-01", "--json"), ("list", "--before", "nonsense"), ("list", "--limit", "x"),
                     ("--tag", "work"), ("--tag", "nothing"), ("2026-01-15",), ("today", "-m", "now"), ("-m", "bare"),
                     ("2026-01-15", "-m", "unicode café ünïcode ✓"), ("2026-13-01",), ("2026-02-30", "-m", "x"),
                     ("rollup", "2026-01"), ("rollup", "2026-01"), ("rollup", "2026-01", "--json"), ("rollup", "2026-03"),
                     ("rollup", "2026-03", "--json"), ("rollup", "nonsense"), ("rollup", "2026-13"), ("rollup", "2026-1")):
            self.step("journal", *args)
        self.put("reference/journal-summaries/2026-02.md",
                 '---\nid: 2026-02-28-0001\ncreated: "2026-02-28T00:00:00+00:00"\nupdated: "2026-02-28T00:00:00+00:00"\n'
                 'type: reference\nextension: journal\nsource: manual\nsource_id: null\ntags: []\nlinks: []\ntitle: "old rollup"\n---\nold\n')
        self.step("journal", "rollup", "2026-02")
        os.makedirs(os.path.join(self.root, "journal", "2024", "05"))
        self.step("journal", "rollup", "2024-05")
        self.put("journal/2024/05/notes.txt", "not an entry")
        self.step("journal", "rollup", "2024-05", "--json")
        self.step("validate")
        self.step("search", "note", "--all")
        self.tree()
        self.check("journal")


class SearchScenario(Scenario):
    def test_filters_syntax_errors_and_a_missing_index(self):
        self.without_semantic()
        self.entry("how-to/ssh.md", "2026-01-01-0001", "SSH keys rotation", extra="")
        self.put("how-to/vault.md", '---\nid: 2026-01-01-0002\ncreated: "2026-01-01T00:00:00+00:00"\nupdated: "2026-01-01T00:00:00+00:00"\n'
                 'type: how-to\nextension: null\nsource: manual\nsource_id: null\ntags: [ops, vault]\nlinks: []\ntitle: "Vault tokens"\n---\n\nrotate the tokens monthly with c++ tooling\n')
        self.put("tutorials/start.md", '---\nid: 2026-01-01-0003\ncreated: "2026-01-01T00:00:00+00:00"\nupdated: "2026-01-01T00:00:00+00:00"\n'
                 'type: tutorial\nextension: null\nsource: manual\nsource_id: null\ntags: [ops]\nlinks: []\ntitle: "Getting started"\n---\n\nrotate your first key it\'s easy\n')
        self.entry("inbox/idea.md", "2026-01-01-0004", "Rotate idea", type="inbox", extra="")
        self.step("search", "rotate")  # no index yet
        self.step("search", "rotate", "--json")
        self.step("index")
        for args in (("rotate",), ("rotate", "--type", "tutorial"), ("rotate", "--tag", "ops"), ("rotate", "--tag", "nothing"),
                     ("rotate", "--all"), ("rotate", "--all", "--type", "how-to"), ("rotate", "--keyword"), ("rotate", "--plain"),
                     ("rotate", "--json"), ("rotate", "--project", "nothing"), ("rot*",), ("rotate keys",), ("rotate OR vault",),
                     ('"rotate the"',), ('"unterminated',), ("AND",), ("NOT",), ("foo:bar",), ("c++",), ("it's",), ("-x",), ("*",),
                     ("(",), ("a b c d e f g",), ("ROTATE",), ("ünïcode",), ("rotate", "--type", "bogus"), ("",), ("   ",),
                     ("rotate", "--limit", "1"), ("--json", "rotate", "--tag", "ops", "--type", "tutorial")):
            self.step("search", *args)
        os.remove(os.path.join(self.root, ".pkb", "fts.db"))
        self.step("search", "rotate")
        self.put(".pkb/fts.db", "this is not a database")
        self.step("search", "rotate")
        self.step("recent")
        self.step("index")
        self.step("search", "rotate")
        self.tree()
        self.check("search")


if __name__ == "__main__":
    unittest.main()
