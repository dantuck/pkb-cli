"""todo and bd: output, due labels, what is passed to bd -- against a stand-in bd."""
import json
import os
import unittest
from datetime import datetime, timedelta, timezone

from .fake_bd import BD
from .harness import KbTestCase


def ago(**delta):
    return (datetime.now(timezone.utc) - timedelta(**delta)).isoformat(timespec="seconds")


class TodoCase(KbTestCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)

    def add(self, title, *args):
        return self.json("todo", "-a", title, *args)


class ListTest(TodoCase):
    def test_empty(self):
        self.assertEqual(self.ok("todo"), "no open todos\n")
        self.assertEqual(self.ok("todo", "--all"), "no todos\n")
        self.assertEqual(self.ok("todo", "--json"), "[]\n")

    def test_plain_list_with_due_labels_and_hint(self):
        self.add("late", "--priority=1", "--due", ago(days=3, hours=1))
        self.add("soon", "-p", "1", "--due", ago(hours=-2, minutes=-5))
        self.add("whenever", "-p", "1")
        self.add("first", "-p", "0")
        self.add("done")
        self.ok("bd", "close", "kb-5")
        rows = [f"{'kb-4':<10} P0  first", f"{'kb-1':<10} P1  late  (overdue 3d)",
                f"{'kb-2':<10} P1  soon  (due in 2h)", f"{'kb-3':<10} P1  whenever"]
        hint = ('\nact on one: kb bd show kb-4  |  kb bd close kb-4  |  kb bd comment kb-4 "..."'
                "  |  kb todo snooze kb-4 1h" + self.fzf_hint("  (install fzf for an interactive picker)"))
        self.assertEqual(self.ok("todo"), "\n".join(rows) + "\n" + hint + "\n")
        self.assertIn(f"{'kb-5':<10} P2  done [closed]\n", self.ok("todo", "--all"))

    def test_a_snooze_shows_how_long_is_left(self):
        self.add("later")
        self.ok("todo", "snooze", "kb-1", "1h")
        self.assertRegex(self.ok("todo", "--all"), r"later  \(snoozed \d+d\)\n")

    def test_a_failing_bd_is_reported(self):
        self.fake("bd", "sys.stderr.write('boom\\n'); sys.exit(1)")
        result = self.kb("todo")
        self.assertEqual((result.returncode, result.stderr), (1, "error: bd list failed: boom\n"))


class AddTest(TodoCase):
    def test_every_option_reaches_bd(self):
        out = self.ok("todo", "-a", "fix it", "-d", "why", "-p", "1", "-t", "bug", "-l", "a,b", "--due", "2h")
        self.assertEqual(out, "Created kb-1\n")
        self.assertEqual(self.calls("bd")[-1], ["-C", self.root, "create", "--title", "fix it", "--type", "bug",
                                                "--priority", "1", "--description", "why", "--labels", "a,b",
                                                "--due", "+2h"])
        self.assertEqual(self.json("todo", "--add=two")["id"], "kb-2")
        self.assertEqual(self.calls("bd")[-1][-1], "--json")

    def test_minutes_become_a_time_since_bd_reads_m_as_months(self):
        self.add("x", "--due", "90 min")
        due = datetime.fromisoformat(self.calls("bd")[-1][-2])
        self.assertAlmostEqual((due - datetime.now(timezone.utc)).total_seconds(), 5400, delta=60)

    def test_no_title_opens_bds_form_but_not_with_json(self):
        self.ok("todo", "-a")
        self.assertEqual(self.calls("bd")[-1], ["-C", self.root, "create-form"])
        self.assertIn("needs a TITLE", self.fails("todo", "-a"))


class VerbTest(TodoCase):
    def setUp(self):
        super().setUp()
        self.add("thing")
        self.state = os.path.join(self.home, ".local", "state", "pkb-cli", "reminded.json")
        os.makedirs(os.path.dirname(self.state))
        with open(self.state, "w", encoding="utf-8") as f:
            json.dump({"kb-1": "2026-01-01T00:00:00+00:00", "kb-9": "x"}, f)

    def reminded(self):
        with open(self.state, encoding="utf-8") as f:
            return sorted(json.load(f))

    def test_snooze_and_unsnooze(self):
        self.assertEqual(self.ok("todo", "snooze", "kb-1", "3d"),
                         "snoozed kb-1 until 3d -- it will come back and remind you then\n")
        self.assertEqual(self.calls("bd")[-2:], [["-C", self.root, "defer", "kb-1", "--until", "+3d"],
                                                 ["-C", self.root, "update", "kb-1", "--due", "+3d"]])
        self.assertEqual(self.reminded(), ["kb-9"])
        self.assertEqual(self.json("todo", "unsnooze", "kb-1"), {"action": "unsnooze", "id": "kb-1"})
        self.assertEqual(self.ok("todo", "unsnooze", "kb-1"), "ok kb-1\n")

    def test_due(self):
        self.assertEqual(self.ok("todo", "due", "kb-1", "friday"), "kb-1: due friday\n")
        self.assertEqual(self.reminded(), ["kb-9"])
        self.assertEqual(self.ok("todo", "due", "kb-1", "clear"), "kb-1: due date cleared\n")
        self.assertEqual(self.json("todo", "due", "kb-1", "none"), {"action": "due", "id": "kb-1", "due": None})

    def test_errors(self):
        self.assertEqual(self.fails("todo", "snooze", "nope", "1h"), "snooze failed: no such issue")
        result = self.kb("todo", "frob")
        self.assertEqual(result.returncode, 2)
        self.assertIn("usage: kb todo snooze ID WHEN", result.stderr)


class BdTest(TodoCase):
    def test_passes_arguments_and_exit_code_through(self):
        self.add("x")
        self.assertEqual(self.ok("bd", "close", "kb-1", "--reason", "--json"), "ok kb-1\n")
        self.assertEqual(self.calls("bd")[-1], ["-C", self.root, "close", "kb-1", "--reason", "--json"])
        self.assertEqual(self.kb("bd", "close", "nope").returncode, 1)


if __name__ == "__main__":
    unittest.main()
