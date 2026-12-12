"""new, show, tags, tag, link, links, edit, mv, rm, recent, search, index, validate."""
import hashlib
import os
import unittest

from .harness import KbTestCase


class EntryTest(KbTestCase):
    def test_new_writes_an_entry_and_commits_it(self):
        entry = self.new("how-to", "Rotate keys", "--tags", "ops,security", "--body", "use the vault")
        self.assertEqual((entry["type"], entry["title"]), ("how-to", "Rotate keys"))
        self.assertIn("/how-to/", entry["path"])
        self.assertRegex(entry["id"], r"^\d{4}-\d{2}-\d{2}-\d{4}(-\d+)?$")
        fm = self.frontmatter(entry["path"])
        self.assertEqual(fm["id"].strip('"'), entry["id"])
        self.assertEqual(fm["type"], "how-to")
        self.assertIn("use the vault", self.read(entry["path"]))
        self.assertEqual(self.git("status", "--porcelain", "--", entry["path"]), "")

    def test_a_file_with_no_type_does_not_stop_the_index(self):
        # it is `kb validate`'s to report, as a file with no id already is
        entry = self.new("how-to", "Rotate keys")
        with open(os.path.join(self.root, "how-to", "typeless.md"), "w", encoding="utf-8") as f:
            f.write("---\nid: 2026-01-02-0900\ntitle: No type\n---\nbody\n")
        self.assertEqual(self.kb("index").returncode, 0)
        self.assertEqual(self.ok("tag", entry["id"], "add", "ops"), f"tags for {entry['id']}: ops\n")
        self.assertEqual(self.json("search", "No type"), [])
        self.assertIn("typeless.md: missing required field 'type'", self.kb("validate").stdout)

    def test_a_date_that_is_not_one(self):
        result = self.kb("journal", "2026-13-45")
        self.assertEqual((result.returncode, result.stdout, result.stderr),
                         (1, "", "error: invalid date '2026-13-45' -- expected YYYY-MM-DD\n"))

    def test_show_returns_frontmatter_and_body(self):
        entry = self.new("reference", "Ports", "--body", "4173 is the web UI")
        shown = self.json("show", entry["id"])
        self.assertEqual(shown["frontmatter"]["title"], "Ports")
        self.assertIn("4173 is the web UI", shown["body"])
        self.assertIn("4173 is the web UI", self.ok("show", entry["id"]))
        missing = self.kb("show", "1999-01-01-0000", "--json")  # a read command: plain-text error
        self.assertEqual((missing.returncode, missing.stdout), (1, ""))
        self.assertIn("1999-01-01-0000", missing.stderr)

    def test_tags_can_be_added_removed_and_listed(self):
        entry = self.new()
        self.json("tag", entry["id"], "add", "ops", "vault")
        self.json("tag", entry["id"], "rm", "vault")
        self.assertIn("ops", self.frontmatter(entry["path"])["tags"])
        self.assertNotIn("vault", self.frontmatter(entry["path"])["tags"])
        self.assertIn("ops", self.ok("tags"))
        self.assertNotIn("vault", self.ok("tags"))

    def test_links_are_forward_and_backward_and_guard_deletion(self):
        first, second = self.new(title="First"), self.new(title="Second")
        self.json("link", first["id"], "add", second["id"])
        self.assertIn(second["id"], self.frontmatter(first["path"])["links"])
        self.assertIn(first["id"], self.ok("links", second["id"]))
        self.fails("rm", second["id"])
        self.assertTrue(os.path.exists(os.path.join(self.root, second["path"])))
        self.json("rm", second["id"], "--force")
        self.assertFalse(os.path.exists(os.path.join(self.root, second["path"])))
        self.assertNotIn(second["id"], self.frontmatter(first["path"])["links"])

    def test_link_to_a_missing_entry_is_refused(self):
        entry = self.new()
        self.fails("link", entry["id"], "add", "1999-01-01-0000")

    def test_edit_replaces_the_body_only_if_unchanged(self):
        entry = self.new("how-to", "Draft", "--body", "old")
        body = self.json("show", entry["id"])["body"]
        stale = hashlib.sha256(b"something else").hexdigest()
        self.fails("edit", entry["id"], "--body", "new text", "--expect-sha256", stale)
        self.assertIn("old", self.read(entry["path"]))
        current = hashlib.sha256(body.encode()).hexdigest()
        self.json("edit", entry["id"], "--body", "new text", "--expect-sha256", current)
        self.assertIn("new text", self.read(entry["path"]))
        self.assertEqual(self.frontmatter(entry["path"])["title"].strip('"'), "Draft")

    def test_mv_changes_type_directory_and_title(self):
        entry = self.new("how-to", "Why we use a vault")
        self.json("mv", entry["id"], "--type", "explanation", "--title", "Why a vault")
        moved = self.json("show", entry["id"])
        self.assertTrue(moved["path"].startswith("explanation/"), moved)  # relative, unlike `new`
        self.assertEqual(moved["frontmatter"]["title"], "Why a vault")
        self.assertFalse(os.path.exists(os.path.join(self.root, entry["path"])))

    def test_recent_lists_newest_changes(self):
        self.new(title="Older")
        self.new(title="Newer")
        titles = [item["title"] for item in self.json("recent")]
        self.assertEqual(sorted(titles), ["Newer", "Older"])
        self.assertEqual(len(self.json("recent", "--limit", "1")), 1)

    def test_search_finds_by_word_prefix_and_filters(self):
        wanted = self.new("how-to", "Rotate keys", "--tags", "ops", "--body", "zephyr credentials")
        self.new("reference", "Other", "--body", "nothing here")
        self.ok("index", "--full")
        for args in (("zephyr",), ("zeph",), ("zephyr", "--type", "how-to"), ("zephyr", "--tag", "ops")):
            found = self.ok("search", *args, "--keyword", "--json")
            self.assertIn(wanted["id"], found, args)
        self.assertNotIn(wanted["id"], self.ok("search", "zephyr", "--keyword", "--type", "reference", "--json"))

    def test_validate_accepts_good_entries_and_names_bad_ones(self):
        entry = self.new()
        self.ok("validate")
        path = os.path.join(self.root, entry["path"])
        text = self.read(entry["path"]).replace("type: how-to", "type: nonsense")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        result = self.kb("validate")
        self.assertEqual(result.returncode, 1)
        self.assertIn(os.path.basename(entry["path"]), result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
