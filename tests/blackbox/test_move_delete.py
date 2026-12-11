"""mv and rm."""
import os
import unittest

from .test_modify import A, B, OLD, ModifyTestCase

MISSING = "1999-01-01-0000"


class MoveTest(ModifyTestCase):
    def exists(self, path):
        return os.path.exists(os.path.join(self.root, path))

    def test_changes_type_and_title(self):
        moved = self.json("mv", A, "--type", "explanation", "--title", "Why keys")
        path = f"explanation/{A}-why-keys.md"
        self.assertEqual(moved, {"id": A, "path": path})
        self.assertFalse(self.exists("how-to/a.md"))
        fm = self.frontmatter(path)
        self.assertEqual((fm["type"], fm["title"], fm["created"]), ("explanation", '"Why keys"', f'"{OLD}"'))
        self.assertNotEqual(fm["updated"], f'"{OLD}"')
        self.assertTrue(self.read(path).endswith("---\n\n# Rotate\n\nsteps\n"))
        self.assertEqual(self.last_commit(), f"mv: {A} -> explanation")
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_either_alone_and_plain_output(self):
        self.assertEqual(self.run_ok("mv", A, "--type", "tutorial"), f"-> tutorials/{A}-rotate-keys.md\n")
        self.assertEqual(self.json("mv", A, "--title", "New")["path"], f"tutorials/{A}-new.md")

    def test_nothing_to_change_leaves_the_file_where_it_is(self):
        before = self.read("how-to/a.md")
        self.assertEqual(self.json("mv", A, "--type", "how-to")["path"], "how-to/a.md")
        self.assertEqual(self.read("how-to/a.md"), before)

    def test_errors(self):
        self.assertEqual(self.fails("mv", A), "need --type and/or --title")
        self.assertEqual(self.fails("mv", MISSING, "--title", "x"), f"no entry with id '{MISSING}'")
        self.write("inbox/i.md", id="2026-01-03-0900", type="inbox", extension="inbox")
        self.assertEqual(
            self.fails("mv", "2026-01-03-0900", "--title", "x"),
            "'2026-01-03-0900' is type 'inbox' -- kb mv only handles core content "
            "(tutorial, how-to, reference, explanation); inbox items use `kb inbox <id> promote`")
        self.assertEqual(self.kb("mv", A, "--type", "journal").returncode, 2)


class DeleteTest(ModifyTestCase):
    def exists(self, path):
        return os.path.exists(os.path.join(self.root, path))

    def test_deletes_and_commits(self):
        self.assertEqual(self.json("rm", A), {"id": A, "path": "how-to/a.md", "backlinks_cleared": 0})
        self.assertFalse(self.exists("how-to/a.md"))
        self.assertEqual(self.last_commit(), f"rm: {A}")
        self.assertEqual(self.run_ok("rm", B), "deleted reference/b.md\n")

    def test_a_linked_entry_needs_force_which_cleans_the_links(self):
        self.json("link", A, "add", B)
        self.assertEqual(self.fails("rm", B), f"'{B}' is linked from 1 entry(ies) ({A}) "
                         "-- pass --force to delete anyway (their links will be cleaned up)")
        self.assertTrue(self.exists("reference/b.md"))
        self.assertEqual(self.run_ok("rm", B, "--force"), "deleted reference/b.md (1 backlink(s) cleaned up)\n")
        self.assertIn("links: []\n", self.read("how-to/a.md"))
        self.ok("validate")

    def test_force_cleans_the_links_of_a_read_only_stub(self):
        # a synced inbox stub is left read-only, and it can link to the entry (kb-4bt)
        self.write("inbox/stub.md", id="2026-01-03-0900", type="inbox", extension="inbox", links=f"[{B}]")
        stub = os.path.join(self.root, "inbox", "stub.md")
        os.chmod(stub, 0o444)
        self.assertEqual(self.json("rm", B, "--force")["backlinks_cleared"], 1)
        self.assertFalse(self.exists("reference/b.md"))
        self.assertIn("links: []\n", self.read("inbox/stub.md"))
        self.assertEqual(os.stat(stub).st_mode & 0o777, 0o444)

    def test_missing_entry(self):
        self.assertEqual(self.fails("rm", MISSING), f"no entry with id '{MISSING}'")


if __name__ == "__main__":
    unittest.main()
