"""journal, inbox, triage."""
import os
import unittest

from .harness import KbTestCase


class JournalTest(KbTestCase):
    def test_reading_a_day_does_not_create_it(self):
        self.assertIsNone(self.json("journal", "2026-01-02"))
        self.assertFalse(os.path.exists(os.path.join(self.root, "journal", "2026")))

    def test_add_appends_and_list_shows_newest_first(self):
        self.json("journal", "2026-01-02", "-m", "did a thing")
        self.json("journal", "2026-01-02", "-m", "did another")
        self.json("journal", "2026-02-03", "-m", "later on")
        body = self.json("journal", "2026-01-02")["body"]
        self.assertLess(body.index("did a thing"), body.index("did another"))
        listing = self.ok("journal", "list", "--json")
        self.assertLess(listing.index("2026-02-03"), listing.index("2026-01-02"))
        self.assertNotIn("2026-02-03", self.ok("journal", "list", "--before", "2026-02-01", "--json"))

    def test_rollup_collects_a_month(self):
        self.json("journal", "2026-01-02", "-m", "did a thing")
        self.json("journal", "rollup", "2026-01")
        self.assertIn("did a thing", self.read("journal/summaries/2026-01.md"))


class InboxTest(KbTestCase):
    ID = "2026-01-05-0900"

    def setUp(self):
        super().setUp()
        self.path = f"inbox/{self.ID}.md"
        with open(os.path.join(self.root, self.path), "w", encoding="utf-8") as f:
            f.write(f"""---
id: {self.ID}
created: "2026-01-05T09:00:00+00:00"
updated: "2026-01-05T09:00:00+00:00"
type: inbox
extension: inbox
source: manual
source_id: null
tags: []
links: []
title: "an idea"
---

try the new thing
""")

    def test_inbox_lists_items_and_triage_flags_old_ones(self):
        self.assertIn(self.ID, self.ok("inbox", "--plain", "--json"))
        triage = self.kb("triage", "--json")  # exits 1 while something is overdue
        self.assertEqual(triage.returncode, 1, triage.stderr)
        self.assertIn(self.ID, triage.stdout)

    def test_promote_moves_it_into_core_content(self):
        self.json("inbox", self.ID, "promote", "how-to")
        self.assertFalse(os.path.exists(os.path.join(self.root, self.path)))
        self.assertTrue(self.json("show", self.ID)["path"].startswith("how-to/"))

    def test_redirect_appends_it_to_that_days_journal(self):
        self.json("inbox", self.ID, "redirect")
        self.assertFalse(os.path.exists(os.path.join(self.root, self.path)))
        self.assertIn("try the new thing", self.json("journal", "2026-01-05")["body"])

    def test_discard_deletes_it(self):
        self.json("inbox", self.ID, "discard")
        self.assertFalse(os.path.exists(os.path.join(self.root, self.path)))


if __name__ == "__main__":
    unittest.main()
