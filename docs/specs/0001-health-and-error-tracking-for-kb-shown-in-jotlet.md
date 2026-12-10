---
id: 0001
title: "Health and error tracking for kb, shown in Jotlet"
status: done
created: "2026-12-10T06:42:49.413378-07:00"
updated: "2026-12-10T08:23:15.531841-07:00"
tags: [pkb-cli, jotlet]
---

# Health and error tracking for kb, shown in Jotlet

## Problem

`kb` runs sync, reminders and the web UI in the background, and their failures are silent.

- Sync prints errors for sources that were never configured (GitHub, GitLab) on every run, and
  exits non-zero because of them. A real failure, such as memos being unreachable, looks the same.
- Log lines carry no timestamps, so an old failure cannot be told from a current one.
- Logs are never rotated (`kb-sync.log` is about 40,000 lines).
- `kb doctor` does not say when sync last succeeded, and only prints text.

## Goals

- See at a glance, in Jotlet, whether `kb` is working.
- See recent errors, grouped and dated, and copy them.
- Fix the common failures without opening a terminal.

## Non-goals

- Errors from other apps (Lantern, mealq, binmark).
- Jotlet's problem reports, which have their own `/admin` page.
- Sending logs or errors anywhere off the machine.
- Jotlet reading log files or launchd itself. It only runs `kb`.

## Requirements

- R1: A sync source that is not configured is skipped, not failed.
  - Accept: with only memos and beads configured, `kb sync` exits 0 and says GitHub and GitLab were
    skipped. `kb sync github` by name still fails and says what to set.
- R2: Each background run records when it ran, whether it succeeded and its error messages, per
  sync source.
  - Accept: after a run with memos unreachable, the record shows memos failed, beads succeeded, and
    each source's last success time.
- R3: Logs are timestamped and bounded.
  - Accept: new log lines start with an ISO 8601 time, and no log grows past 1 MB plus one old copy.
- R4: `kb health --json` returns service state, last run and last success per job, errors from the
  last 7 days grouped with a count and first and last time, and the `kb doctor` findings.
  - Accept: it only reads, returns within 2 seconds offline, and its output contains no tokens or
    URL query strings.
- R5: Jotlet has a Health screen showing R4, with Copy on each error.
  - Accept: with an older `kb`, it says to run `kb update`; the rest of Jotlet works as before.
- R6: The menu bar icon is marked when a job is failing.
  - Accept: the mark appears after 3 failed runs in a row and clears on the next success. Being
    offline for one run does not trigger it. It is distinct from the update dot.
- R7: The Health screen can sync now, restart services and update `kb`.
  - Accept: each shows its result, and a failure shows `kb`'s own message.
- R8: The warning explains itself.
  - Accept: while the icon is marked, the panel says which job keeps failing in plain words and
    opens the Health screen from there; the icon's tooltip says the same; the Health screen names
    each failing job's likely cause and what to try.

## Design

- **Run records, not log parsing.** Each job writes a small JSON file under `.pkb/` (git-excluded),
  keeping 7 days. `kb health` reads that. Parsing the existing logs was rejected: they are untimed
  and their format is not a contract.
- **A new `kb health` command** rather than `kb doctor --json`, because doctor answers "is this set
  up correctly" and health also answers "has it been working". It reuses `health.doctor_checks`.
- **Redaction happens when the record is written**, so nothing downstream sees secrets.
- **Jotlet** adds fixed commands to `src-tauri/src/kb.rs` (`health`, `sync`, `service refresh`),
  reuses the update path in `setup.rs`, and polls on the five-minute cycle that overdue TODOs use.
  The Health screen opens from the help screen and the icon menu, not as a sixth tab.
- Error text is untrusted (it can quote remote servers): render it as plain text.

## Tasks

pkb-cli, released first:

- [x] T1: Skip unconfigured sources in `kb sync` (R1) [bd:kb-eit]
- [x] T2: Write run records for sync and remind, with redaction (R2) [bd:kb-90v]
- [x] T3: Timestamp and rotate the service logs, including `kb web` (R3) [bd:kb-6n0]
- [x] T4: Add `kb health --json` and document it in `docs/reference/cli.md` (R4) [bd:kb-7sa]

jotlet, after that release:

- [x] T5: Add the Health screen and its demo backend data (R5) [bd:kb-2no]
- [x] T6: Mark the menu bar icon when a job is failing (R6) [bd:kb-808]
- [x] T7: Add the sync, restart and update buttons (R7) [bd:kb-tsg]
- [x] T8: Update `docs/reference/actions.md` and the in-app help [bd:kb-4gh]

## Open questions

- Should a failing job also send a notification, or is the icon mark enough? Proposed: icon only.
- `kb web` runs continuously, so it has no "runs". Proposed: report whether it is running, plus
  unhandled server errors, ignoring dropped connections.
