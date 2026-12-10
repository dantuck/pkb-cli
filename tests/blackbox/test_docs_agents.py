"""project, docs and agents: what is scaffolded, checked and found in a code project."""
import json
import os
import unittest

from .harness import KbTestCase

BLOCK = """<!-- kb:begin (managed by `kb agents init`; edit outside this block) -->
## Docs and specs (Diataxis + spec-driven)

Project docs live in `docs/`, organised by [Diataxis](https://diataxis.fr/):
`tutorials/` (learning), `how-to/` (tasks), `reference/` (facts), `explanation/` (why).
Put new docs in the quadrant that matches the reader's need; do not mix them.

- Specs: `docs/specs/NNNN-slug.md`. Decisions: `docs/decisions/NNNN-slug.md`.
- **Start of every session:** run `kb spec resume` and continue the active spec.
- **Before non-trivial work:** find a spec (`kb spec list`) or write one (`kb spec new "<title>"`).
  Get it approved by the user before implementing. Never start from an unapproved spec.
- Move it forward with `kb spec status <id> approved|implementing|done`. Tick finished work
  with `kb spec task <id> <T-id>` as you go, not at the end.
- Record a significant choice with `kb adr new "<title>"`, and link it from the spec.
- Change behaviour: update the spec first, then the code. Update `reference/` and `how-to/`
  docs in the same change. `kb docs search "<q>"` finds existing pages, `kb docs new <type> "<title>"`
  adds one in the right quadrant, `kb docs check` flags misfiled or unlinked pages.
- Add `--json` to `kb` commands and parse the result.

## Tasks and status

The spec holds the plan; TODOs hold the work and its status. Use both.

- Once a spec is approved, run `kb spec todos <id>`. The issues go in this project's own beads
  store if it has one (use `bd` for them), otherwise in kb's shared list (use `kb bd`), labelled
  `my-app`.
- Starting a task: `kb bd update <bd-id> --claim`. Note progress and blockers with
  `kb bd comment <bd-id> "..."`.
- Finishing a task: `kb spec task <spec-id> <T-id>`, which ticks the spec and closes its issue.
  Do not close a spec's issue by hand.
- Work too small for a spec still gets a TODO: `kb todo -a "title" -l my-app`.
- At the start of a session, check `kb todo --json` for open `my-app` issues too.
<!-- kb:end -->
"""

HOW_TO = """# Deploy it

Use this guide to ...

## Prerequisites

## Steps

1. 

## Troubleshooting
"""

STUB = "@AGENTS.md\n\n## Claude Code\n\n"
CREATED = ["docs/tutorials/.gitkeep", "docs/how-to/.gitkeep", "docs/reference/.gitkeep", "docs/explanation/.gitkeep",
           "docs/specs/README.md", "docs/decisions/README.md", "docs/README.md"]


class ProjectCase(KbTestCase):
    def run_kb(self, *args):
        return self.ok(*args, cwd=self.project)

    def get(self, *args):
        return self.json(*args, cwd=self.project)

    def put(self, rel, text):
        path = os.path.join(self.project, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)

    def text(self, rel):
        return self.read(rel, root=self.project)


class ProjectTest(ProjectCase):
    def test_init_once(self):
        self.assertEqual(self.get("project", "init"), {"root": self.project, "created": CREATED})
        self.assertEqual(self.run_kb("project", "init"), "docs tree already in place\n")
        self.assertIn("- [specs/](specs/): what we are building next", self.text("docs/README.md"))
        self.assertIn("Lifecycle: draft, approved", self.text("docs/specs/README.md"))

    def test_status(self):
        self.put("docs/how-to/a.md", "# a\n")
        self.get("spec", "new", "x")
        self.get("adr", "new", "y")
        self.put("docs/specs/0001-twin.md", self.text("docs/specs/0001-x.md"))
        out = self.get("project", "status")
        self.assertEqual(out["quadrants"], {"tutorials": None, "how-to": 1, "reference": None, "explanation": None})
        self.assertEqual((out["specs"], out["decisions"]), ({"draft": 2}, 1))
        self.assertEqual(out["duplicate_ids"],
                         {"spec": {"0001": ["docs/specs/0001-twin.md", "docs/specs/0001-x.md"]}})
        self.assertEqual(self.run_kb("project", "status"), "\n".join(
            [f"project: {self.project}", "  docs/tutorials: missing", "  docs/how-to: 1 page(s)",
             "  docs/reference: missing", "  docs/explanation: missing", "  specs: 2 draft", "  decisions: 1"]
            + [f"  ! {f['issue']} -> {f['fix']}" for f in out["agents"]["findings"]]
            + ["  ! duplicate spec id 0001: docs/specs/0001-twin.md, docs/specs/0001-x.md -> "
               "kb spec renumber <slug>"]) + "\n")


class DocsTest(ProjectCase):
    def test_new(self):
        self.assertEqual(self.get("docs", "new", "how-to", " Deploy it "),
                         {"type": "how-to", "title": "Deploy it", "path": "docs/how-to/deploy-it.md"})
        self.assertEqual(self.text("docs/how-to/deploy-it.md"), HOW_TO)
        self.assertEqual(self.fails("docs", "new", "how-to", "Deploy it", cwd=self.project),
                         "docs/how-to/deploy-it.md already exists")
        self.assertEqual(self.fails("docs", "new", "how-to", " ", cwd=self.project), "title is empty")
        self.assertEqual(self.run_kb("docs", "new", "tutorial", "Start"), "docs/tutorials/start.md\n")

    def test_check_without_docs(self):
        self.assertEqual(self.get("docs", "check"),
                         [{"path": "docs", "issue": "no docs/ directory (run `kb project init`)"}])
        self.assertEqual(self.run_kb("docs", "check"),
                         "kb docs check\n\n  [todo] docs: no docs/ directory\n           kb project init\n\n"
                         "1 item needs attention.\n")

    def test_check_finds_problems(self):
        self.run_kb("project", "init")
        self.assertEqual(self.run_kb("docs", "check"), "kb docs check\n\nAll clear.\n")
        self.put("docs/loose.md", "# loose\n")
        self.put("docs/reference/steps.md", "1. a\n2. b\n3. c\n4. d\n5. e\n[x](nowhere.md#a) [y](https://z) [z](#h)\n")
        self.put("docs/specs/notes.md", "x\n")
        self.put("docs/decisions/0001-a.md", "---\nid: 0001\n---\n\nx\n")
        self.put("docs/decisions/0001-b.md", "---\nid: 0001\n---\n\nx\n")
        found = self.get("docs", "check")
        self.assertEqual(sorted((f["path"], f["issue"]) for f in found), [
            ("docs/decisions/0001-a.md",
             "duplicate adr id 0001 (also docs/decisions/0001-b.md); run `kb adr renumber <slug>`"),
            ("docs/loose.md", "not filed under a Diataxis quadrant"),
            ("docs/reference/steps.md", "broken link: nowhere.md#a"),
            ("docs/reference/steps.md", "not linked from any README index"),
            ("docs/reference/steps.md", "numbered steps in reference/: looks like a how-to"),
            ("docs/specs/notes.md", "no NNNN- prefix, so kb spec/adr cannot see it")])
        self.assertTrue(self.run_kb("docs", "check").endswith("6 items need attention.\n"))

    def test_equal_matches_keep_the_order_the_folders_are_walked_in(self):
        for folder in ("tutorials", "how-to", "reference", "explanation", "specs", "decisions", "zz", "aa"):
            self.put(f"docs/{folder}/page.md", "# Same\n")
        walked = [os.path.relpath(os.path.join(directory, "page.md"), self.project)
                  for directory, _, names in os.walk(os.path.join(self.project, "docs")) if names]
        self.assertEqual([h["path"] for h in self.get("docs", "search", "same")], walked)

    def test_search(self):
        self.put("docs/how-to/rate.md", "# Rate limit\n\nthe limit is 5\n")
        self.put("docs/reference/other.md", "intro\nrate and limit\n")
        hits = self.get("docs", "search", "limit", "RATE")
        self.assertEqual(hits[0], {"path": "docs/how-to/rate.md", "title": "Rate limit", "score": 13, "line": 1,
                                   "snippet": "# Rate limit"})
        self.assertEqual((hits[1]["title"], hits[1]["line"], hits[1]["score"]), ("other.md", 2, 2))
        self.assertEqual(self.run_kb("docs", "search", "limit", "--limit", "1"),
                         "docs/how-to/rate.md:1  Rate limit\n    # Rate limit\n")
        self.assertEqual(self.run_kb("docs", "search", "absent"), "no matches\n")


class AgentsTest(ProjectCase):
    def test_init_creates_then_leaves_alone(self):
        self.assertEqual(self.get("agents", "init"), {"root": self.project, "actions": [
            "created AGENTS.md", "created CLAUDE.md importing @AGENTS.md"]})
        self.assertEqual(self.text("AGENTS.md"),
                         "# my-app\n\nOne paragraph on what this project is, how to build and test it, and the "
                         "conventions an agent can't infer from the code.\n\n" + BLOCK)
        self.assertEqual(self.text("CLAUDE.md"), STUB)
        self.assertEqual(self.run_kb("agents", "init"), "already up to date\n")

    def test_init_updates_only_the_block_and_links_on_request(self):
        stale = "<!-- kb:begin (managed by `kb agents init`; edit outside this block) -->\nold\n<!-- kb:end -->\n"
        self.put("AGENTS.md", "mine\n\n" + stale + "after\n")
        self.put("CLAUDE.md", "rules\n")
        self.assertEqual(self.get("agents", "check")["findings"], [
            {"issue": "kb workflow block in AGENTS.md is out of date", "fix": "kb agents init"},
            {"issue": "CLAUDE.md does not import AGENTS.md, so the two can drift apart",
             "fix": "kb agents init --link"}])
        self.assertEqual(self.run_kb("agents", "init"), "updated kb block in AGENTS.md\n"
                         "CLAUDE.md exists without an @AGENTS.md import; rerun with --link to add one\n")
        self.assertEqual(self.text("AGENTS.md"), "mine\n\n" + BLOCK + "after\n")
        self.assertEqual(self.run_kb("agents", "init", "--link"), "added @AGENTS.md import to CLAUDE.md\n")
        self.assertEqual(self.text("CLAUDE.md"), "@AGENTS.md\n\nrules\n")

    def test_a_file_without_a_block_gains_one(self):
        self.put("AGENTS.md", "mine\n\n\n")
        self.run_kb("agents", "init")
        self.assertEqual(self.text("AGENTS.md"), "mine\n\n" + BLOCK)

    def test_hook_and_guard_merge_into_settings(self):
        self.put(".claude/settings.json", json.dumps({
            "model": "x", "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "kb spec resume"}]}]},
            "permissions": {"ask": ["Bash(rm *)"]}}))
        actions = self.get("agents", "init", "--hook", "--guard")["actions"]
        self.assertEqual(actions[2:], [
            "updated the SessionStart hook to `kb spec resume --quiet`",
            "added permission prompts for `kb spec ... approved` and `--force` to .claude/settings.json"])
        quiet = "command -v kb >/dev/null 2>&1 && kb spec resume --quiet || true"
        expected = {"model": "x", "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": quiet}]}]},
                    "permissions": {"ask": ["Bash(rm *)", "Bash(kb spec status * approved*)",
                                            "Bash(kb spec * --force*)"]}}
        self.assertEqual(self.text(".claude/settings.json"), json.dumps(expected, indent=2) + "\n")
        self.assertEqual(self.run_kb("agents", "init", "--hook", "--guard"), "already up to date\n")

    def test_invalid_settings_are_left_alone(self):
        self.put(".claude/settings.json", "{oops")
        actions = self.get("agents", "init", "--hook")["actions"]
        self.assertEqual(actions[-1],
                         ".claude/settings.json is not valid JSON; add the SessionStart hook by hand")
        self.assertEqual(self.text(".claude/settings.json"), "{oops")

    def test_check_report(self):
        os.makedirs(os.path.join(self.project, "docs", "specs"))
        self.assertEqual(self.get("agents", "check")["agents_md"], False)
        out = self.run_kb("agents", "check")
        self.assertTrue(out.startswith("kb agents check\n\n  [todo] no AGENTS.md\n           kb agents init\n"), out)
        self.assertTrue(out.endswith("\n3 items need attention.\n"), out)


if __name__ == "__main__":
    unittest.main()
