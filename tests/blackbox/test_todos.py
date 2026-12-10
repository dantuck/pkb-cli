"""todo, bd, remind -- against a stand-in bd."""
import unittest

from .fake_bd import BD
from .harness import KbTestCase

PAST = "2020-01-01T09:00:00+00:00"


class TodoTest(KbTestCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)

    def titles(self, *args):
        return [i["title"] for i in self.json("todo", *args)]

    def test_add_list_and_close(self):
        self.json("todo", "-a", "low", "-p", "3")
        self.json("todo", "-a", "urgent", "-p", "0")
        self.assertEqual(self.titles(), ["urgent", "low"])
        self.assertIn("urgent", self.ok("todo", "--plain"))
        self.ok("bd", "close", "kb-2")
        self.assertEqual(self.titles(), ["low"])
        self.assertEqual(sorted(self.titles("--all")), ["low", "urgent"])
        self.assertIn(["-C", self.root, "close", "kb-2"], self.calls("bd"))

    def test_snooze_hides_a_todo_until_unsnoozed(self):
        self.json("todo", "-a", "later")
        self.ok("todo", "snooze", "kb-1", "1h")
        self.assertEqual(self.titles(), [])
        self.assertEqual(self.titles("--all"), ["later"])
        self.ok("todo", "unsnooze", "kb-1")
        self.assertEqual(self.titles(), ["later"])

    def test_due_sets_and_clears_the_date(self):
        self.json("todo", "-a", "dated")
        self.ok("todo", "due", "kb-1", PAST)
        self.assertEqual(self.json("todo")[0]["due_at"], PAST)
        self.ok("todo", "due", "kb-1", "none")
        self.assertIsNone(self.json("todo")[0]["due_at"])

    def test_remind_lists_what_is_due_and_announces_it_once(self):
        self.json("todo", "-a", "overdue thing", "--due", PAST)
        self.json("todo", "-a", "no date")
        listed = self.ok("remind")
        self.assertIn("overdue thing", listed)
        self.assertNotIn("no date", listed)
        self.assertIn("overdue thing", self.ok("remind", "check"))
        self.assertNotIn("overdue thing", self.ok("remind", "check"))

    def test_without_bd_it_says_so(self):
        import os
        os.remove(os.path.join(self.bin, "bd"))
        result = self.kb("todo")
        self.assertEqual(result.returncode, 1)
        self.assertIn("bd", result.stderr)


if __name__ == "__main__":
    unittest.main()
