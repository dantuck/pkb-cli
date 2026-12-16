"""journal and inbox in detail: exact files, output and commits."""
import os
import re
import unittest
from datetime import datetime, timedelta, timezone

from .harness import KbTestCase, as_python_says_it
from .test_validate_show import FixtureTestCase


def today():
    return datetime.now(timezone.utc).date()  # the harness runs kb with TZ=UTC


class JournalCase(KbTestCase):
    def path(self, day):
        return f"journal/{day[:4]}/{day[5:7]}/{day}.md"

    def day(self, day, body="x\n", tags="[]", entry_id=None):
        full = os.path.join(self.root, self.path(day))
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(f'---\nid: {entry_id or day + "-0900"}\ncreated: "{day}T09:00:00+00:00"\n'
                    f'updated: "{day}T09:00:00+00:00"\ntype: journal\nextension: journal\nsource: manual\n'
                    f'source_id: null\ntags: {tags}\nlinks: []\ntitle: {day}\n---\n\n{body}')


class JournalAddTest(JournalCase):
    def test_creates_the_day_then_appends(self):
        added = self.json("journal", "2026-01-02", "-m", "one thing")
        self.assertEqual(added, {"added": True, "date": "2026-01-02", "path": self.path("2026-01-02"),
                                 "time": added["time"]})
        self.assertRegex(added["time"], r"^\d\d:\d\d$")
        self.ok("journal", "2026-01-02", "--add", "two\nlines")
        stamp = r'"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{6}\+00:00"'
        self.assertRegex(self.read(self.path("2026-01-02")), re.compile(
            rf'\A---\nid: 2026-01-02-\d{{4}}\ncreated: {stamp}\nupdated: {stamp}\ntype: journal\n'
            r'extension: journal\nsource: manual\nsource_id: null\ntags: \[\]\nlinks: \[\]\ntitle: "?2026-01-02"?\n'
            r'---\n\n# 2026-01-02\n\n- \d\d:\d\d  one thing\n\n## \d\d:\d\d\n\ntwo\nlines\n\Z'))
        self.assertEqual(self.git("log", "-1", "--format=%s"), "journal: 2026-01-02\n")
        self.ok("validate")

    def test_plain_output_and_today(self):
        self.assertEqual(self.ok("journal", "-m", "now"), f"added -> {self.path(today().isoformat())}\n")

    def test_a_date_taken_as_the_text_is_refused(self):
        self.assertIn("put the date first", self.fails("journal", "-m", "2026-01-02"))

    def test_empty_text_opens_the_editor(self):
        self.fake("ed", "open(args[-1], 'w').write('from the editor\\n')")
        self.env["EDITOR"] = "ed --wait"
        self.json("journal", "2026-01-02", "-m")
        self.assertIn("  from the editor\n", self.read(self.path("2026-01-02")))
        self.assertEqual(self.calls("ed")[0][0], "--wait")
        self.fake("ed", "open(args[-1], 'w').write('\\n\\n')")
        self.assertEqual(self.json("journal", "2026-01-02", "-m"), {"added": False})


class JournalReadTest(JournalCase):
    def test_json_shows_one_day_without_creating_it(self):
        self.assertEqual(self.ok("journal", "2026-01-02", "--json"), "null\n")
        self.day("2026-01-02", body="# 2026-01-02\n")
        shown = self.json("journal", "2026-01-02")
        self.assertEqual((shown["id"], shown["path"]), ("2026-01-02-0900", self.path("2026-01-02")))
        self.assertEqual(shown["body"], "\n# 2026-01-02\n")

    def test_list_pages_back(self):
        for day in ("2026-01-02", "2026-02-03", "2025-12-31"):
            self.day(day)
        self.assertEqual(self.ok("journal", "list"), "2026-02-03\n2026-01-02\n2025-12-31\n")
        listed = self.json("journal", "list", "--before", "2026-02-01", "--limit", "1")
        self.assertEqual([(e["date"], e["path"]) for e in listed], [("2026-01-02", self.path("2026-01-02"))])
        self.assertEqual(self.fails("journal", "list", "--limit", "0"), "--limit must be at least 1")

    def test_by_tag(self):
        self.day("2026-01-02", tags="[homelab]")
        self.day("2026-01-03")
        self.assertEqual(self.ok("journal", "--tag", "homelab"), f"2026-01-02  {self.path('2026-01-02')}\n")
        self.assertEqual(self.ok("journal", "--tag", "none"), "no journal entries tagged 'none'\n")

    def test_opening_today_shows_what_to_look_back_on(self):
        week_ago = (today() - timedelta(days=7)).isoformat()
        self.day(week_ago)
        out = self.ok("journal", "--plain")
        self.assertEqual(out, f"on this day:\n  1 week ago   {week_ago}  {self.path(week_ago)}\n\n"
                              f"recent entries:\n  {week_ago}  {self.path(week_ago)}\n\n")
        self.assertTrue(os.path.exists(os.path.join(self.root, self.path(today().isoformat()))))
        self.assertEqual(self.ok("journal", "2026-01-02"), "")


class RollupTest(JournalCase):
    def test_collects_a_month_and_keeps_its_id(self):
        self.day("2026-01-02", body="# 2026-01-02\n\nfirst\n", tags="[b, a]")
        self.day("2026-01-05", body="# 2026-01-05\n\n", tags="[b]")
        done = self.json("journal", "rollup", "2026-01")
        path = os.path.join(self.root, "journal", "summaries", "2026-01.md")
        self.assertEqual(done, {"id": done["id"], "path": path, "month": "2026-01", "entries": 2})
        text = self.read(path)
        self.assertIn("links: [2026-01-02-0900, 2026-01-05-0900]\n", text)
        self.assertIn("tags: [journal-summary]\n", text)
        self.assertTrue(text.endswith(
            "---\n\n# Journal summary: 2026-01\n\n2 entries.\ntags: b (2), a (1)\n\n---\n\n"
            "## 2026-01-02\n\nfirst\n\n## 2026-01-05\n\n(no content)\n"), text)
        self.assertEqual(self.json("journal", "rollup", "2026-01")["id"], done["id"])
        self.ok("validate")

    def test_errors(self):
        self.assertEqual(self.fails("journal", "rollup", "january"), "invalid month 'january' -- expected YYYY-MM")
        self.assertEqual(self.fails("journal", "rollup", "2026-03"), "no journal entries found for 2026-03")


class InboxFullTest(FixtureTestCase):
    ID = "2026-01-05-0900"

    def setUp(self):
        super().setUp()
        created = (datetime.now(timezone.utc) - timedelta(days=20, hours=1)).isoformat()
        self.write("inbox/idea.md", id=self.ID, type="inbox", extension="inbox", title='"An idea"',
                   created=f'"{created}"', body="\ntry it\n\n")
        self.created, self.day = created, created[:10]
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", "fixtures")

    def test_listing(self):
        self.assertEqual(self.json("inbox"), [{"id": self.ID, "name": "idea.md", "title": "An idea",
                                               "age_days": 20, "created": self.created}])
        self.assertEqual(self.ok("inbox", "--plain"), f"  20d  {'idea.md':<30} An idea\n"
                         + self.fzf_hint("\n(install fzf for an interactive picker: promote/redirect/discard)\n"))
        os.remove(os.path.join(self.root, "inbox", "idea.md"))
        self.assertEqual(self.ok("inbox"), "inbox is empty\n")

    def test_promote(self):
        path = f"how-to/{self.ID}-an-idea.md"
        self.assertEqual(self.json("inbox", self.ID, "promote", "how-to"),
                         {"action": "promote", "id": self.ID, "type": "how-to", "path": path})
        self.assertIn("type: how-to\nextension: null\n", self.read(path))
        self.assertFalse(os.path.exists(os.path.join(self.root, "inbox", "idea.md")))
        self.assertEqual(self.git("log", "-1", "--format=%s"), "inbox promote: An idea -> how-to\n")

    def test_redirect(self):
        path = f"journal/{self.day[:4]}/{self.day[5:7]}/{self.day}.md"
        self.assertEqual(self.ok("inbox", self.ID, "redirect"), f"redirected -> {path}\n")
        self.assertTrue(self.read(path).endswith(f"# {self.day}\n\n## An idea\n\ntry it\n"))
        self.assertEqual(self.git("log", "-1", "--format=%s"), "inbox redirect: An idea\n")

    def test_discard(self):
        self.assertEqual(self.json("inbox", self.ID, "discard"), {"action": "discard", "name": "idea.md"})
        self.assertEqual(self.git("log", "-1", "--format=%s"), "inbox discard: idea.md\n")

    def test_errors(self):
        self.assertEqual(as_python_says_it(self.fails("inbox", self.ID)),
                         f"`kb inbox {self.ID}` needs an action: promote <type> | redirect | discard")
        self.assertEqual(self.fails("inbox", "1999-01-01-0000", "discard"),
                         "no inbox item with id '1999-01-01-0000'")
        self.assertEqual(self.fails("inbox", self.ID, "promote"), f"`kb inbox {self.ID} promote` needs a Diataxis "
                         "type: tutorial, how-to, reference, explanation")


if __name__ == "__main__":
    unittest.main()
