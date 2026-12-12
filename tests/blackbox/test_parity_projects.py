"""Scenarios for project docs: specs, decision records, agent files, added folders and the project itself."""
import os
import unittest

from .scenario import Scenario

SPEC_WITH_TASKS = """---
id: "0003"
title: "Hand written"
status: draft
created: "2026-01-01"
updated: "2026-01-01"
tags: []
---

# Hand written

## Problem

Something.

## Requirements

- R1: It works.

## Tasks

- [ ] T1: First thing (R1)
- [ ] T2: Second thing
- [x] T3: Done thing
"""


class SpecScenario(Scenario):
    def test_lifecycle_lookups_and_the_ways_they_fail(self):
        p = self.project
        for args in (("new", "Add the thing", "--problem", "It is missing"), ("new", "Second one", "--tags", "x,y"),
                     ("new", "Add the thing"), ("new",), ("list",), ("list", "--json"), ("list", "--status", "draft"),
                     ("list", "--status", "bogus"), ("show", "1"), ("show", "0002"), ("show", "second"), ("show", "thing"),
                     ("show", "99"), ("show", "nothing-like-it"), ("status", "1"), ("status", "1", "--json"),
                     ("status", "1", "approved"), ("status", "1", "bogus"), ("status", "2", "implementing"),
                     ("status", "2", "done"), ("status", "2", "approved", "--force"), ("status", "2", "superseded"),
                     ("status", "2", "superseded", "--by", "99"), ("status", "2", "superseded", "--by", "1"),
                     ("status", "1", "done", "--expect-sha256", "abc"), ("task", "1", "T1"), ("task", "1", "T9"),
                     ("task", "99", "T1"), ("resume",), ("resume", "--json")):
            self.step("spec", *args, cwd=p)
        self.put("docs/specs/0003-hand-written.md", SPEC_WITH_TASKS, root=p)
        for args in (("list",), ("task", "3", "T1"), ("task", "3", "1"), ("task", "3", "T1", "--undo"), ("task", "3", "T1", "--undo"),
                     ("task", "3", "T3"), ("task", "3", "T9"), ("task", "3", "x"), ("status", "3", "approved"), ("status", "3", "implementing"),
                     ("resume",), ("resume", "--json"), ("list", "--json")):
            self.step("spec", *args, cwd=p)
        self.put("docs/specs/0004-no-accept.md", SPEC_WITH_TASKS.replace('"0003"', '"0004"').replace("Hand written", "No accept")
                 .replace("- R1: It works.", "- R1: It works.\n- Accept: nothing"), root=p)
        self.put("docs/specs/0003-duplicate-id.md", SPEC_WITH_TASKS.replace("Hand written", "Duplicate id"), root=p)
        for args in (("list",), ("renumber", "duplicate"), ("renumber", "1"), ("renumber", "99"), ("list",), ("status", "4", "approved")):
            self.step("spec", *args, cwd=p)
        self.put("docs/specs/not-a-spec.md", "no frontmatter here\n", root=p)
        self.put("docs/specs/0009-broken.md", "---\nid: [\n---\n", root=p)
        self.step("spec", "list", cwd=p)
        self.step("spec", "list", "--json", cwd=p)
        self.step("docs", "check", cwd=p)
        self.tree(p, skip=(".git",))
        self.check("specs")

    def test_decision_records_and_docs_pages(self):
        p = self.project
        for args in (("adr", "new", "Use a queue"), ("adr", "new", "Use a queue", "--tags", "a"), ("adr", "list"), ("adr", "list", "--json"),
                     ("adr", "status", "1", "accepted"), ("adr", "status", "1", "superseded", "--by", "2"), ("adr", "status", "2"),
                     ("adr", "show", "1"), ("adr", "show", "9"), ("adr", "renumber", "2"), ("adr", "task", "1", "T1"),
                     ("docs", "new", "how-to", "Rotate keys"), ("docs", "new", "how-to", "Rotate keys"), ("docs", "new", "poem", "x"),
                     ("docs", "new", "tutorial"), ("docs", "search", "rotate"), ("docs", "search", "rotate", "--json"),
                     ("docs", "search", "nothingmatches"), ("docs", "search", "rotate", "--limit", "1"), ("docs", "search"),
                     ("docs", "check"), ("docs", "check", "--json"), ("project", "status"), ("project", "init"), ("project", "init"),
                     ("project", "status", "--json"), ("project", "bogus")):
            self.step(*args, cwd=p)
        self.put("docs/how-to/orphan.md", "---\nid: 2026-01-01-0001\ntitle: Orphan\n---\n\n" + "1. step\n" * 12, root=p)
        self.put("docs/reference/dup.md", "---\nid: 2026-01-01-0001\ntitle: Dup\n---\nsee [gone](missing.md)\n", root=p)
        self.step("docs", "check", cwd=p)
        self.step("docs", "check", "--json", cwd=p)
        self.step("project", "status", "--json", cwd=p)
        self.tree(p, skip=(".git",))
        self.check("adr-docs")

    def test_a_folder_that_is_not_a_project(self):
        outside = os.path.join(self.tmp, "elsewhere")
        os.makedirs(outside)
        for args in (("spec", "list"), ("spec", "new", "x"), ("adr", "list"), ("docs", "check"), ("project", "status"),
                     ("project", "status", "--dir", outside), ("project",), ("agents", "check"), ("agents", "init"),
                     ("spec", "list", "--dir", "/nonexistent/path"), ("spec",), ("adr",), ("docs",), ("agents",)):
            self.step(*args, cwd=outside)
        self.check("not-a-project")


class AgentFilesScenario(Scenario):
    def test_agents_files_hooks_and_guards(self):
        p = self.project
        for args in (("check",), ("check", "--json"), ("init",), ("init",), ("init", "--json"), ("check",), ("check", "--json")):
            self.step("agents", *args, cwd=p)
        self.put("CLAUDE.md", "# My own notes\n\nkeep this\n", root=p)
        for args in (("check",), ("init",), ("init", "--link"), ("init", "--link"), ("check",)):
            self.step("agents", *args, cwd=p)
        self.step("agents", "init", "--hook", cwd=p)
        self.step("agents", "init", "--hook", cwd=p)
        self.step("agents", "init", "--guard", cwd=p)
        self.step("agents", "init", "--guard", "--hook", "--json", cwd=p)
        self.step("agents", "check", cwd=p)
        for text in ("{not json", "[]", '{"hooks": []}', '{"hooks": {"SessionStart": "no"}}', '{"permissions": []}',
                     '{"permissions": {"ask": "x"}}', '{"hooks": {"SessionStart": []}}', "{}"):
            self.put(".claude/settings.json", text, root=p)
            self.step("agents", "init", "--hook", cwd=p)
            self.step("agents", "init", "--guard", cwd=p)
            self.step("agents", "check", cwd=p)
        self.put("AGENTS.md", "# Mine\n\nno managed block\n", root=p)
        self.step("agents", "check", cwd=p)
        self.step("agents", "init", cwd=p)
        os.remove(os.path.join(p, "CLAUDE.md"))
        self.step("agents", "check", cwd=p)
        self.step("agents", "check", "--json", cwd=p)
        self.tree(p, skip=(".git",))
        self.check("agents")


class FoldersScenario(Scenario):
    def test_adding_scanning_and_ignoring_folders(self):
        code = os.path.join(self.tmp, "code")
        for name in ("alpha", "beta", "nested/gamma", "plain"):
            self.put(os.path.join("code", name, "docs", "how-to", "page.md"), f"---\nid: 2026-01-0{len(name)}-0001\ntitle: {name} page\n---\nhello {name}\n", root=self.tmp)
        self.put("code/plain/README.md", "just a readme\n", root=self.tmp)
        self.put("code/notes/one.md", "---\ntitle: One\n---\nnotes body\n", root=self.tmp)
        self.put("code/notes/sub/two.md", "no frontmatter\n", root=self.tmp)
        self.put("code/notes/binary.md", "x\0y", root=self.tmp)
        for args in (("list",), ("list", "--json"), ("add", os.path.join(code, "alpha")), ("add", os.path.join(code, "alpha")),
                     ("add", os.path.join(code, "alpha"), "--name", "second"), ("add", os.path.join(code, "beta"), "--name", "alpha"),
                     ("add", os.path.join(code, "beta"), "--name", "b b"), ("add", "/nonexistent"), ("add", os.path.join(code, "alpha", "docs", "how-to", "page.md")),
                     ("add", os.path.join(code, "notes")), ("add", os.path.join(code, "notes", "sub")), ("list",), ("list", "--json"),
                     ("pages", "alpha"), ("pages", "alpha", "--json"), ("pages", "nothing"), ("pages", "notes"), ("pages",),
                     ("scan", code), ("scan", code, "--json"), ("scan", code, "--depth", "1"), ("scan", code, "--depth", "0"),
                     ("scan", "/nonexistent"), ("scan", os.path.join(code, "alpha", "docs", "how-to", "page.md")),
                     ("scan", code, "--add"), ("scan", code, "--add", "--json"), ("list",),
                     ("ignore",), ("ignore", "--json"), ("ignore", os.path.join(code, "nested")), ("ignore", "nothing"),
                     ("ignore", "alpha"), ("ignore",), ("scan", code), ("list",), ("unignore", os.path.join(code, "nested")),
                     ("unignore", "nothing"), ("unignore",), ("ignore",), ("rm", "alpha"), ("rm", "alpha"), ("rm",), ("list",),
                     ("scan", code, "--depth", "x"), ("scan", code, "--add")):
            self.step("folders", *args)
        for args in (("search", "hello"), ("search", "hello", "--project", "beta"), ("search", "hello", "--project", "zzz"),
                     ("search", "notes"), ("show", "2026-01-05-0001"), ("show", "2026-01-04-0001", "--json"), ("show", "beta:page")):
            self.step(*args)
        self.check("folders")


if __name__ == "__main__":
    unittest.main()
