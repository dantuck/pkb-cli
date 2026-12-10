"""index, search (keyword), recent, tags -- and writes keeping the index current."""
import os
import unittest

from .test_validate_show import FixtureTestCase

A, B, J = "2026-01-02-0900", "2026-01-02-0901", "2026-01-03-0900"


class SearchCase(FixtureTestCase):
    def setUp(self):
        super().setUp()
        self.write("how-to/a.md", title='"Rotate keys"', tags="[Ops, home-lab]",
                   body="\n# Rotate keys\n\n- open the [vault](https://example.invalid) with `care`\n"
                        "- **zephyr** credentials\n")
        self.write("reference/b.md", id=B, type="reference", title='"Ports"', tags="[]",
                   updated='"2026-02-01T09:00:00+00:00"', body="\n# Ports\n\nzephyr listens on 4173\n")
        self.write("journal/j.md", id=J, type="journal", extension="journal", title='"2026-01-03"', tags="[]",
                   body="\nzephyr broke today\n")

    def ids(self, *args):
        return sorted(row["id"] for row in self.json("search", *args))


class IndexTest(SearchCase):
    def test_counts_what_changed(self):
        self.without_semantic()
        self.assertEqual(self.ok("index"), "index: 3 added, 0 updated, 0 pruned, 0 unchanged\n")
        os.remove(os.path.join(self.root, "journal", "j.md"))
        self.write("how-to/a.md", updated='"2026-03-01T00:00:00+00:00"')
        self.assertEqual(self.ok("index"), "index: 0 added, 1 updated, 1 pruned, 1 unchanged\n")
        self.assertEqual(self.ok("index", "--full"), "index: 2 added, 0 updated, 0 pruned, 0 unchanged\n")

    def test_a_corrupt_index_is_reported_by_search_and_rebuilt_by_index(self):
        with open(os.path.join(self.root, ".pkb", "fts.db"), "w", encoding="utf-8") as f:
            f.write("not a database, but long enough to be looked at " * 20)
        self.assertIn("run `kb index` to rebuild it", self.fails("search", "zephyr"))
        result = self.kb("index")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("rebuilding it", result.stdout + result.stderr)
        self.assertEqual(self.ids("zephyr"), [A, B])


class SearchTest(SearchCase):
    def setUp(self):
        super().setUp()
        self.ok("index")

    def test_json_rows_and_excerpts(self):
        rows = self.json("search", "credentials")
        self.assertEqual(rows, [{"id": A, "title": "Rotate keys", "type": "how-to", "path": "how-to/a.md",
                                 "excerpt": "open the vault with care zephyr credentials"}])

    def test_plain_output(self):
        self.assertEqual(self.ok("search", "credentials", "--plain"),
                         f"[how-to     ] {A}  Rotate keys\n    how-to/a.md\n"
                         + self.fzf_hint("\n(install fzf for an interactive picker)\n"))
        self.assertEqual(self.ok("search", "nothinglikethis"), "no results\n")
        self.assertEqual(self.ok("search", "nothinglikethis", "--json"), "[]\n")

    def test_prefixes_filters_and_scope(self):
        self.assertEqual(self.ids("zeph"), [A, B])
        self.assertEqual(self.ids("zeph", "--all"), [A, B, J])
        self.assertEqual(self.ids("zeph", "--type", "reference"), [B])
        self.assertEqual(self.ids("zeph", "--tag", "ops"), [A])
        self.assertEqual(self.ids("zeph", "--tag", "home-lab"), [A])
        self.assertEqual(self.ids("zeph", "--tag", "home"), [])
        self.assertEqual(self.ids('"zephyr listens"', "--keyword"), [B])
        self.assertEqual(self.ids("zephyr OR ports"), [A, B])

    def test_text_that_is_not_valid_query_syntax_is_searched_as_words(self):
        self.assertEqual(self.ids('zephyr "listens'), [B])
        self.assertEqual(self.ids("zephyr-credentials"), [A])

    def test_without_an_index(self):
        os.remove(os.path.join(self.root, ".pkb", "fts.db"))
        result = self.kb("search", "zephyr")
        self.assertEqual((result.returncode, result.stdout.splitlines()[0]),
                         (1, "no FTS index found. Run `kb index` first, or use ripgrep directly:"))
        self.assertEqual(self.fails("recent"), "no index found -- run `kb index` first")

    def test_recent_is_core_notes_newest_first(self):
        rows = self.json("recent")
        self.assertEqual([r["id"] for r in rows], [B, A])
        self.assertEqual(rows[0], {"id": B, "title": "Ports", "type": "reference", "path": "reference/b.md",
                                   "updated": "2026-02-01T09:00:00+00:00", "excerpt": "zephyr listens on 4173"})
        self.assertEqual(self.ok("recent", "--limit", "1"), f"[reference  ] {B}  Ports\n    reference/b.md\n")

    def test_tags(self):
        self.assertEqual(self.json("tags"), ["Ops", "home-lab"])
        self.assertEqual(self.ok("tags"), "Ops\nhome-lab\n")


class WritesKeepTheIndexCurrentTest(SearchCase):
    def setUp(self):
        super().setUp()
        self.ok("index")

    def test_new_edit_tag_mv_rm(self):
        entry = self.new("how-to", "Fresh", "--body", "quokka")
        self.assertEqual(self.ids("quokka"), [entry["id"]])
        self.ok("edit", entry["id"], "--body", "wombat")
        self.assertEqual((self.ids("quokka"), self.ids("wombat")), ([], [entry["id"]]))
        self.ok("tag", entry["id"], "add", "marsupial")
        self.assertEqual(self.ids("wombat", "--tag", "marsupial"), [entry["id"]])
        self.ok("mv", entry["id"], "--type", "reference")
        self.assertEqual(self.ids("wombat", "--type", "reference"), [entry["id"]])
        self.ok("rm", entry["id"])
        self.assertEqual(self.ids("wombat"), [])

    def test_journal_and_inbox(self):
        self.ok("journal", "2026-02-02", "-m", "numbat")
        self.assertEqual(len(self.ids("numbat", "--all")), 1)
        self.write("inbox/i.md", id="2026-01-04-0900", type="inbox", extension="inbox", body="\nbilby\n")
        self.ok("inbox", "2026-01-04-0900", "promote", "how-to")
        self.assertEqual(self.ids("bilby"), ["2026-01-04-0900"])


if __name__ == "__main__":
    unittest.main()
