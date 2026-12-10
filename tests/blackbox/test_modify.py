"""tag, link, links, edit: rewriting an existing entry."""
import hashlib
import json
import os
import stat
import unittest

from .test_validate_show import FixtureTestCase

A, B = "2026-01-02-0900", "2026-01-02-0901"
OLD = "2026-01-02T09:00:00+00:00"


class ModifyTestCase(FixtureTestCase):
    def setUp(self):
        super().setUp()
        self.write("how-to/a.md", title='"Rotate: keys"')
        self.write("reference/b.md", id=B, type="reference", title='"B"', tags="[]")

    def last_commit(self):
        return self.git("log", "-1", "--format=%s").strip()

    def run_ok(self, *args):
        result = self.kb(*args)
        self.assertEqual((result.returncode, result.stderr), (0, ""), result.stdout)
        return result.stdout


class TagTest(ModifyTestCase):
    def test_show_add_and_remove(self):
        self.assertEqual(self.json("tag", A), {"id": A, "tags": ["ops", "vault"]})
        self.assertEqual(self.run_ok("tag", A), "ops, vault\n")
        self.assertEqual(self.run_ok("tag", B), "(no tags)\n")
        self.assertEqual(self.json("tag", A, "add", "ops", "new"),
                         {"id": A, "tags": ["ops", "vault", "new"], "changed": True})
        self.assertEqual(self.last_commit(), f"tags: {A}")
        self.assertEqual(self.run_ok("tag", A, "rm", "ops", "vault", "new"), f"tags for {A}: (none)\n")

    def test_a_change_rewrites_the_file_and_nothing_else(self):
        self.run_ok("tag", A, "add", "new")
        fm = self.frontmatter("how-to/a.md")
        self.assertEqual((fm["created"], fm["tags"]), (f'"{OLD}"', "[ops, vault, new]"))
        self.assertNotEqual(fm["updated"], f'"{OLD}"')
        self.assertTrue(self.read("how-to/a.md").endswith("---\n\n# Rotate\n\nsteps\n"))

    def test_no_change_writes_nothing(self):
        before = self.read("how-to/a.md")
        self.assertEqual(self.run_ok("tag", A, "add", "ops"), f"no change -- tags for {A}: ops, vault\n")
        self.assertEqual(self.json("tag", A, "rm", "absent")["changed"], False)
        self.assertEqual(self.read("how-to/a.md"), before)

    def test_errors(self):
        self.assertEqual(self.fails("tag", "1999-01-01-0000"), "no entry with id '1999-01-01-0000'")
        self.assertEqual(self.fails("tag", A, "add"), f"`kb tag {A} add` needs at least one tag")
        self.assertIn("`kb tag` needs an entry id", self.fails("tag"))


class LinkTest(ModifyTestCase):
    def test_add_show_and_remove(self):
        self.assertEqual(self.json("link", A, "add", B), {"id": A, "links": [B], "changed": True})
        self.assertEqual(self.last_commit(), f"links: {A}")
        expected = {"id": B, "path": "reference/b.md", "forward": [],
                    "backlinks": [{"id": A, "title": "Rotate: keys", "path": "how-to/a.md"}]}
        self.assertEqual(self.json("links", B), expected)
        self.assertEqual(self.json("link", B), expected)
        self.assertEqual(self.run_ok("links", A),
                         f"{A}  (how-to/a.md)\n\nforward links (1):\n  -> {B}\n\nbacklinks (0):\n")
        self.assertEqual(self.run_ok("links", B).splitlines()[-1], f"  <- {A}  Rotate: keys  (how-to/a.md)")
        self.assertEqual(self.run_ok("link", A, "rm", B), f"links for {A}: (none)\n")

    def test_errors(self):
        self.assertEqual(self.fails("link", A, "add", "1999-01-01-0000"),
                         "unknown id(s), not found in this repo: 1999-01-01-0000")
        self.assertEqual(self.fails("links", "1999-01-01-0000"), "no entry with id '1999-01-01-0000'")
        self.assertEqual(self.fails("link", A, "rm"), f"`kb link {A} rm` needs at least one target id")


class EditTest(ModifyTestCase):
    def test_replaces_the_body(self):
        saved = self.json("edit", A, "--body", "new text\n")
        self.assertEqual(saved, {"id": A, "title": "Rotate: keys", "body": "new text\n"})
        self.assertTrue(self.read("how-to/a.md").endswith("---\n\nnew text\n"))
        self.assertEqual(self.last_commit(), f"edit: {A}")
        self.assertEqual(self.run_ok("edit", A, "--body", "again"), f"saved {A}\n")

    def test_only_if_unchanged(self):
        body = self.json("show", A)["body"]
        before = self.read("how-to/a.md")
        self.assertEqual(self.fails("edit", A, "--body", "x", "--expect-sha256", "0" * 64),
                         "the entry changed since it was opened -- reopen it and edit again")
        self.assertEqual(self.read("how-to/a.md"), before)
        self.json("edit", A, "--body", "x", "--expect-sha256", hashlib.sha256(body.encode()).hexdigest())
        self.assertEqual(self.fails("edit", "1999-01-01-0000", "--body", "x"),
                         "no entry with id '1999-01-01-0000'")


class TitleTest(ModifyTestCase):
    def test_rewriting_an_entry_keeps_its_title(self):
        title = 'Café ☕ "quoted" a \\ b'
        entry = self.new("how-to", title)
        for tag in ("one", "two", "three"):
            self.json("tag", entry["id"], "add", tag)
        self.assertEqual(self.json("show", entry["id"])["frontmatter"]["title"], title)
        self.assertIn("Café ☕", self.read(entry["path"]).split("title: ")[1])

    def test_an_escaped_title_from_an_older_version_reads_and_rewrites_properly(self):
        self.write("how-to/old.md", id="2026-01-04-0900", title='"Caf\\u00e9"')
        self.assertEqual(self.json("show", "2026-01-04-0900")["frontmatter"]["title"], "Café")
        self.json("tag", "2026-01-04-0900", "add", "x")
        self.assertEqual(self.frontmatter("how-to/old.md")["title"], '"Café"')


class ReadOnlyTest(ModifyTestCase):
    def test_synced_mirrors_are_refused(self):
        self.write("sources/memos/m.md", id="2026-01-03-0900", type="source", extension="source",
                   source="memos", body="\ntext\n\n[Memo](https://example.invalid/m/1)\n")
        path = os.path.join(self.root, "sources", "memos", "m.md")
        os.chmod(path, stat.S_IRUSR | stat.S_IRGRP | stat.S_IROTH)
        self.addCleanup(os.chmod, path, 0o644)
        error = ("read-only: synced from Memo (https://example.invalid/m/1) -- edit it there instead")
        for args in (("tag", "2026-01-03-0900", "add", "x"), ("link", "2026-01-03-0900", "add", A),
                     ("edit", "2026-01-03-0900", "--body", "x")):
            result = self.kb(*args, "--json")
            self.assertEqual((result.returncode, json.loads(result.stderr)["error"]), (1, error), args)


if __name__ == "__main__":
    unittest.main()
