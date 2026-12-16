"""Capture to the inbox, and keep a note without a type (spec 0005). The Python kb has neither."""
import os
import unittest

from .harness import KbTestCase

ONLY_THE_BINARY = unittest.skipUnless(os.environ.get("KB_BIN"), "only the binary has capture and Keep")


@ONLY_THE_BINARY
class CaptureTest(KbTestCase):
    def capture(self, title="An idea", *args):
        return self.json("new", "inbox", title, *args)

    def test_it_lands_in_the_inbox_and_validates(self):
        target = self.new(title="Target")
        entry = self.capture("An idea", "--body", "try it", "--tags", "ops", "--links", target["id"])
        self.assertEqual(entry["path"], os.path.join(self.root, "inbox", f"{entry['id']}-an-idea.md"))
        fields = self.frontmatter(entry["path"])
        self.assertEqual((fields["type"], fields["extension"], fields["tags"]), ("inbox", "inbox", "[ops]"))
        self.assertEqual(fields["links"], f"[{target['id']}]")
        self.assertIn("try it", self.read(entry["path"]))
        self.assertEqual([item["id"] for item in self.json("inbox")], [entry["id"]])
        self.ok("validate")

    def test_it_can_be_promoted_and_discarded(self):
        promoted = self.json("inbox", self.capture()["id"], "promote", "how-to")
        self.assertTrue(promoted["path"].startswith("how-to/"), promoted)
        self.json("inbox", self.capture("Another")["id"], "discard")
        self.assertEqual(self.json("inbox"), [])
        self.ok("validate")

    def test_redirecting_it_does_not_repeat_the_title(self):
        redirected = self.json("inbox", self.capture("An idea", "--body", "try it")["id"], "redirect")
        text = self.read(redirected["path"])
        self.assertIn("## An idea\n\ntry it\n", text)
        self.assertNotIn("\n# An idea", text)


@ONLY_THE_BINARY
class KeepTest(KbTestCase):
    def setUp(self):
        super().setUp()
        self.without_semantic()

    def keep(self, title="Meeting notes", *args):
        item = self.json("new", "inbox", title, *args)
        return self.json("inbox", item["id"], "keep")

    def found(self, *args):
        return [row["id"] for row in self.json(*args)]

    def test_it_moves_to_notes_keeping_everything(self):
        target = self.new(title="Target")
        kept = self.keep("Meeting notes", "--body", "agreed to wait", "--tags", "ops", "--links", target["id"])
        self.assertEqual((kept["action"], kept["type"]), ("keep", "note"))
        self.assertEqual(kept["path"], f"notes/{kept['id']}-meeting-notes.md")
        fields = self.frontmatter(kept["path"])
        self.assertEqual((fields["type"], fields["extension"], fields["tags"]), ("note", "note", "[ops]"))
        self.assertEqual((fields["id"], fields["links"]), (kept["id"], f"[{target['id']}]"))
        self.assertIn("agreed to wait", self.read(kept["path"]))
        self.assertEqual(self.json("inbox"), [])
        self.assertEqual(self.kb("triage").returncode, 0)
        self.ok("validate")

    def test_it_is_one_of_your_own_notes(self):
        how_to = self.new(title="Meeting how-to")
        kept = self.keep()
        self.assertIn(kept["id"], self.found("search", "meeting"))
        self.assertEqual(self.found("search", "meeting", "--type", "note"), [kept["id"]])
        self.assertIn(kept["id"], self.found("recent"))
        self.json("tag", kept["id"], "add", "ops")
        self.json("link", kept["id"], "add", how_to["id"])
        self.json("edit", kept["id"], "--body", "changed")
        self.ok("validate")
        self.json("rm", kept["id"])
        self.assertFalse(os.path.exists(os.path.join(self.root, kept["path"])))

    def test_it_can_be_renamed_and_given_a_type(self):
        kept = self.keep()
        renamed = self.json("mv", kept["id"], "--title", "Standup")
        self.assertTrue(renamed["path"].endswith(f"notes/{kept['id']}-standup.md"), renamed)
        self.assertEqual(self.frontmatter(renamed["path"])["extension"], "note")
        moved = self.json("mv", kept["id"], "--type", "how-to")
        self.assertTrue(moved["path"].endswith(f"how-to/{kept['id']}-standup.md"), moved)
        self.assertEqual(self.frontmatter(moved["path"])["extension"], "null")
        self.ok("validate")

    def test_only_the_inbox_leads_to_a_note(self):
        entry = self.new(title="Typed")
        for args in (["new", "note", "x"], ["mv", entry["id"], "--type", "note"]):
            result = self.kb(*args)
            self.assertEqual(result.returncode, 2, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
