# pkb-cli

`kb`, a CLI for a Diataxis-based personal knowledge base, in Python with no runtime dependencies.
Test with `python3 -m unittest discover -s tests -v`, lint with `ruff check .`. `CONTRIBUTING.md`
has the setup and code map.

## Previewing the phone page

After changing anything in `pkb_cli/templates/worker/public/`, run
`scripts/dev-worker.py` (fake TODOs, token `demo`, http://localhost:4198) and check
the page in a browser before calling it done: the list, the settings shelf, and
offline (stop the script and reload). `scripts/dev-web.sh` does the same for `kb web`.
Stop the preview when finished.

<!-- kb:begin (managed by `kb agents init`; edit outside this block) -->
## Docs and specs (Diataxis + spec-driven)

Project docs live in `docs/`, organised by [Diataxis](https://diataxis.fr/):
`tutorials/` (learning), `how-to/` (tasks), `reference/` (facts), `explanation/` (why).
Put new docs in the quadrant that matches the reader's need; do not mix them.

- Specs: `docs/specs/NNNN-slug.md`. Decisions: `docs/decisions/NNNN-slug.md`.
- **Start of every session:** run `kb spec resume` and continue the active spec.
- **Before non-trivial work:** find a spec (`kb spec list`) or write one (`kb spec new "<title>"`).
  Get it approved by the user before implementing. Never start from an unapproved spec.
- Move it forward with `kb spec status <id> approved|implementing|done`. Tick finished work
  with `kb spec task <id> <T-id>` as you go, not at the end. `kb spec todos <id>` mirrors open
  tasks into bd issues (ticking a task closes its issue).
- Record a significant choice with `kb adr new "<title>"`, and link it from the spec.
- Change behaviour: update the spec first, then the code. Update `reference/` and `how-to/`
  docs in the same change. `kb docs search "<q>"` finds existing pages, `kb docs new <type> "<title>"`
  adds one in the right quadrant, `kb docs check` flags misfiled or unlinked pages.
- Add `--json` to `kb` commands and parse the result.
<!-- kb:end -->

## Tasks and status (kb)

The spec holds the plan; `kb` TODOs hold the work and its status. Use both.

- Once a spec is approved, run `kb spec todos <id>`, then label each new issue:
  `kb bd update <bd-id> --add-label pkb-cli`. All projects share one TODO list, and spec ids
  repeat between them.
- This repo has no `.beads` store, so `kb spec todos` fails here for now. Until that is fixed,
  create each TODO with `kb todo -a "[<spec>/<T-id>] ..." -l pkb-cli,spec-<spec>`, add `[bd:<id>]` to
  the end of its task line, and close it with `kb bd close <id>` after ticking the task.
- Starting a task: `kb bd update <bd-id> --claim`. Note progress and blockers with
  `kb bd comment <bd-id> "..."`.
- Finishing a task: `kb spec task <spec-id> <T-id>`, which ticks the spec and closes the issue.
  Do not close a spec's issue by hand.
- Work too small for a spec still gets a TODO: `kb todo -a "title" -l pkb-cli`.
- At the start of a session, check `kb todo --json` for this project's open issues as well as
  running `kb spec resume`.
- Notes and journal entries are tagged `pkb-cli`: `kb journal -m "..."` then
  `kb tag <id> add pkb-cli`, or `kb new <type> "title" --tags pkb-cli`.
