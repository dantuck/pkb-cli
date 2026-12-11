# pkb-cli

`kb`, a CLI for a Diataxis-based personal knowledge base: one Rust binary (`src/`), with the Python
original (`pkb_cli/`) kept to move existing installs (spec 0004). `scripts/check.sh` runs lint and
all the tests. `CONTRIBUTING.md` has the setup and code map.

## Rust port

Write Rust test-first (spec 0004, R9): add a failing test, run it and see it fail, then write the
code that passes it, then tidy.

## Previewing the phone page

After changing anything in `pkb_cli/templates/worker/public/`, run
`scripts/dev-worker.py` (fake TODOs, token `demo`, http://localhost:4198) and check
the page in a browser before calling it done: the list, the settings shelf, and
offline (stop the script and reload). `scripts/dev-web.sh` does the same for `kb web`.
Stop the preview when finished.

Notes and journal entries about this project are tagged `pkb-cli`: `kb journal -m "..."` then
`kb tag <id> add pkb-cli`, or `kb new <type> "title" --tags pkb-cli`.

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
  `pkb-cli`.
- Starting a task: `kb bd update <bd-id> --claim`. Note progress and blockers with
  `kb bd comment <bd-id> "..."`.
- Finishing a task: `kb spec task <spec-id> <T-id>`, which ticks the spec and closes its issue.
  Do not close a spec's issue by hand.
- Work too small for a spec still gets a TODO: `kb todo -a "title" -l pkb-cli`.
- At the start of a session, check `kb todo --json` for open `pkb-cli` issues too.
<!-- kb:end -->
