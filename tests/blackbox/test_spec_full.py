"""spec and adr: files, lifecycle, tasks, and the bd issues linked to them."""
import hashlib
import os
import re
import unittest

from .fake_bd import BD
from .harness import KbTestCase

SPEC_BODY = """# Add: login

## Problem

What is wrong or missing today, and for whom? Link the explanation/ page if one exists.

## Goals

-

## Non-goals

-

## Requirements

Each requirement is testable. State how you will know it is met.

- R1:
  - Accept:

## Design

The approach, and what you rejected. Record big choices as ADRs (`kb adr new`).

## Tasks

Small, ordered, each finishable in one sitting. `kb spec task <id> T1` ticks one off; ids (T1, T2, ...) are assigned on first use and never change.

- [ ]

## Open questions

-
"""

ADR_BODY = """# Use a vault

## Context

What forces are at play? What is the decision about?

## Decision

What we will do.

## Consequences

What gets easier, what gets harder, what we now owe.

## Alternatives considered

-
"""

READY = """---
id: 0001
title: "Ready"
status: draft
created: "2026-01-01T00:00:00+00:00"
updated: "2026-01-01T00:00:00+00:00"
tags: []
---

# Ready

## Requirements

- R1: it works
  - Accept: it does

## Tasks

- [ ] first
  - [x] T5: second [bd:kb-9]
- [ ] third
"""


class SpecCase(KbTestCase):
    def spec(self, *args):
        return self.ok(*args, cwd=self.project)

    def get(self, *args):
        return self.json(*args, cwd=self.project)

    def put(self, name, text, kind="specs"):
        path = os.path.join(self.project, "docs", kind, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return path

    def text(self, path):
        return self.read(path, root=self.project)


class NewTest(SpecCase):
    def test_the_file_that_is_written(self):
        out = self.get("spec", "new", "Add: login", "--tags", "a, b")
        self.assertEqual(out, {"id": "0001", "title": "Add: login", "status": "draft",
                               "path": "docs/specs/0001-add-login.md"})
        text = self.text(out["path"])
        stamp = re.search(r'created: "(.*)"', text).group(1)
        self.assertEqual(text, f'---\nid: 0001\ntitle: "Add: login"\nstatus: draft\ncreated: "{stamp}"\n'
                               f'updated: "{stamp}"\ntags: [a, b]\n---\n\n{SPEC_BODY}')
        self.assertEqual(self.spec("spec", "new", "Next"), "docs/specs/0002-next.md\n")
        adr = self.get("adr", "new", "Use a vault")
        self.assertEqual((adr["status"], self.text(adr["path"]).split("---\n\n", 1)[1]), ("proposed", ADR_BODY))

    def test_problem_headings_are_escaped(self):
        out = self.get("spec", "new", "P", "--problem", "  broken\n## Tasks\n")
        self.assertIn("## Problem\n\nbroken\n\\## Tasks\n\n## Goals", self.text(out["path"]))

    def test_refusals(self):
        self.assertEqual(self.fails("spec", "new", " ", cwd=self.project), "title is empty")
        self.assertIn("invalid tag(s): a b", self.fails("spec", "new", "x", "--tags", "a b", cwd=self.project))


class ReadTest(SpecCase):
    def setUp(self):
        super().setUp()
        self.path = self.put("0001-ready.md", READY)
        self.put("0002-other-ready.md", READY.replace("id: 0001", "id: 0002").replace('"Ready"', '"Other"'))
        self.put("2026-01-02-notes.md", READY)

    def test_list_show_and_status(self):
        self.assertEqual(self.spec("spec", "list"),
                         f"0001  {'draft':<12} Ready  [1/3]\n0002  {'draft':<12} Other  [1/3]\n")
        self.assertEqual(self.get("spec", "list", "--status", "done"), [])
        self.assertEqual(self.spec("adr", "list"), "no adrs\n")
        shown = self.get("spec", "show", "1")
        self.assertEqual(shown, {"id": "0001", "title": "Ready", "status": "draft",
                                 "path": "docs/specs/0001-ready.md", "tasks": {"done": 1, "total": 3},
                                 "content": READY, "sha256": hashlib.sha256(READY.encode()).hexdigest()})
        self.assertEqual(self.spec("spec", "show", "other"), self.text("docs/specs/0002-other-ready.md") + "\n")
        self.assertEqual(self.spec("spec", "status", "0001"), f"0001  {'draft':<12} Ready  [1/3]\n")

    def test_references_that_do_not_pick_one(self):
        self.assertEqual(self.fails("spec", "show", "9", cwd=self.project), "no spec matches '9'")
        self.assertEqual(self.fails("spec", "show", "ready", cwd=self.project),
                         "'ready' is ambiguous: 0001-ready.md, 0002-other-ready.md (use a longer slug fragment)")

    def test_works_from_a_subfolder_or_with_dir(self):
        self.assertEqual(len(self.json("spec", "list", "--dir", os.path.join(self.project, "docs"))), 2)
        self.assertEqual(len(self.json("spec", "list", cwd=os.path.join(self.project, "docs", "specs"))), 2)

    def test_resume(self):
        self.assertEqual(self.spec("spec", "resume"), 'no active specs; `kb spec new "<title>"` to start one\n')
        self.assertEqual(self.spec("spec", "resume", "--quiet"), "")
        self.spec("spec", "status", "1", "approved")
        self.spec("spec", "status", "2", "approved")
        self.spec("spec", "status", "2", "implementing")
        self.assertEqual([s["id"] for s in self.get("spec", "resume")], ["0002", "0001"])
        self.assertTrue(self.spec("spec", "resume").startswith(
            f"0002  {'implementing':<12} Other  [1/3]\n  docs/specs/0002-other-ready.md\n  next: T6: first\n\n0001  "))

    def test_every_added_folder(self):
        self.ok("folders", "add", self.project, "--name", "app")
        out = self.json("spec", "list", "--all")
        self.assertEqual((out["problems"], [s["id"] for s in out["specs"]]), ([], ["0001", "0002"]))
        self.assertEqual(out["specs"][0]["next_task"], {"id": "T6", "text": "first"})
        self.assertEqual((out["specs"][0]["project"], out["specs"][0]["root"]), ("app", self.project))
        self.assertIn(f"{'app':<20} 0001", self.ok("spec", "list", "--all"))


class LifecycleTest(SpecCase):
    def test_gates(self):
        self.get("spec", "new", "x")
        self.assertEqual(self.fails("spec", "status", "1", "approved", cwd=self.project),
                         "spec is not ready: Requirements has no filled-in 'R<n>: ...' item; "
                         "Tasks has no checkbox items (--force to override)")
        self.assertEqual(self.fails("spec", "status", "1", "implementing", cwd=self.project),
                         "cannot go draft -> implementing; next step is 'approved' (--force to override)")
        self.assertIn("invalid spec status 'nope'", self.fails("spec", "status", "1", "nope", cwd=self.project))
        self.assertEqual(self.spec("spec", "status", "1", "done", "--force"), "0001: draft -> done\n")

    def test_approving_pins_task_ids_and_done_needs_every_task(self):
        self.put("0001-ready.md", READY)
        out = self.get("spec", "status", "1", "approved")
        self.assertEqual((out["status"], out["previous"]), ("approved", "draft"))
        self.assertIn("- [ ] T6: first\n  - [x] T5: second [bd:kb-9]\n- [ ] T7: third\n",
                      self.text("docs/specs/0001-ready.md"))
        self.spec("spec", "status", "1", "implementing")
        self.assertEqual(self.fails("spec", "status", "1", "done", cwd=self.project),
                         "2 task(s) still unchecked (--force to override)")

    def test_superseded_and_a_stale_hash(self):
        self.get("adr", "new", "old")
        self.get("adr", "new", "new")
        self.spec("adr", "status", "1", "superseded", "--by", "2")
        self.assertIn("superseded_by: 0002\n---", self.text("docs/decisions/0001-old.md"))
        self.assertEqual(self.fails("adr", "status", "2", "accepted", "--expect-sha256", "0", cwd=self.project),
                         "the file changed since it was read; read it again")

    def test_renumber(self):
        self.put("0001-ready.md", READY)
        self.put("0001-twin.md", READY)
        self.assertIn("or `renumber` to fix duplicate ids", self.fails("spec", "show", "1", cwd=self.project))
        self.assertEqual(self.get("spec", "renumber", "twin"),
                         {"id": "0002", "previous": "0001", "path": "docs/specs/0002-twin.md"})
        self.assertIn("id: 0002\n", self.text("docs/specs/0002-twin.md"))


class TaskTest(SpecCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)
        self.put("0001-ready.md", READY)

    def test_tick_and_untick(self):
        self.assertEqual(self.spec("spec", "task", "1", "6"), "[x] T6: first  (2/3)\n")
        self.assertEqual(self.get("spec", "task", "1", "t6", "--undo"),
                         {"id": "0001", "task": "T6", "text": "first", "done": False,
                          "progress": {"done": 1, "total": 3}})
        self.assertEqual(self.fails("spec", "task", "1", "T9", cwd=self.project),
                         "no task T9 in spec 0001 (have: T6, T5, T7)")

    def test_a_linked_issue_is_closed_and_reopened_in_the_projects_store(self):
        self.fake("bd", "print('ok')")
        self.assertTrue(self.get("spec", "task", "1", "T5")["bd_synced"])
        self.assertEqual(self.calls("bd")[-1], ["-C", self.project, "close", "kb-9"])
        self.assertEqual(self.get("spec", "task", "1", "T5", "--undo")["bd"], "kb-9")
        self.assertEqual(self.calls("bd")[-1], ["-C", self.project, "reopen", "kb-9"])

    def test_todos_makes_one_issue_per_open_task(self):
        out = self.get("spec", "todos", "1")
        self.assertEqual(out, {"id": "0001", "created": [{"task": "T6", "bd": "kb-1"}, {"task": "T7", "bd": "kb-2"}]})
        create = [c for c in self.calls("bd") if "create" in c][0]
        self.assertEqual(create, ["-C", self.project, "create", "--title", "[0001/T6] first", "--type", "task",
                                  "--priority", "2", "--description", "docs/specs/0001-ready.md task T6",
                                  "--labels", "spec-0001", "--json"])
        self.assertIn("- [ ] T6: first [bd:kb-1]\n", self.text("docs/specs/0001-ready.md"))
        self.assertEqual(self.spec("spec", "todos", "1"), "every open task already has a bd issue\n")

    def test_todos_without_a_project_store_go_to_the_shared_list_under_the_projects_name(self):
        self.fake("bd", "if 'where' in args: sys.exit(1)\n" + BD)
        self.env["HOME"] = self.home
        os.makedirs(os.path.join(self.home, ".pkb", ".pkb"))
        self.spec("spec", "todos", "1")
        create = [c for c in self.calls("bd") if "create" in c][0]
        self.assertEqual((create[1], create[-2]), (os.path.join(self.home, ".pkb"), "my-app,spec-0001"))

    def test_todos_without_bd(self):
        os.remove(os.path.join(self.bin, "bd"))
        self.assertEqual(self.fails("spec", "todos", "1", cwd=self.project), "bd (beads) is not installed")


if __name__ == "__main__":
    unittest.main()
