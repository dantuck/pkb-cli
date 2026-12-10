---
id: 0002
title: "Specs in Jotlet: list, approve and capture"
status: implementing
created: "2026-12-10T06:54:36.438581-07:00"
updated: "2026-12-10T08:33:54.926584-07:00"
tags: [pkb-cli, jotlet]
---

# Specs in Jotlet: list, approve and capture

## Problem

Specs live in each project's `docs/specs/`. To see what is waiting for approval or being built, you
run `kb spec list` in one project at a time. Jotlet can read a spec through Projects, but shows no
status or progress and cannot act on it.

## Goals

- See every project's open specs in one place.
- Read a spec and approve it yourself, from Jotlet.
- Capture an idea as a draft spec, to be fleshed out later.

## Non-goals

- Editing spec text in Jotlet. Use an editor or an agent.
- Ticking tasks, or moving a spec to implementing or done. The agent doing the work does that.
- Specs in folders that are not added under Projects.
- Decision records.

## Requirements

- R1: `kb spec list --all` lists specs from every added folder.
  - Accept: with two folders holding specs, `--json` returns both, each with project, id, title,
    status, task progress and next task. A missing folder or unreadable spec is reported and does
    not stop the rest.
- R2: Jotlet shows open specs (draft, approved, implementing), drafts first.
  - Accept: each row shows project, title, status and progress; Return opens the spec. With an
    older `kb`, Jotlet says to run `kb update`.
- R3: A draft can be approved from the spec being read.
  - Accept: it takes a second press to confirm. If `kb` refuses (the spec is not ready), its
    message is shown. If the file changed since it was opened, nothing is approved.
- R4: A draft spec can be created from a project, a title and a few lines on the problem.
  - Accept: the new file has the text under "Problem", status draft, and appears in the list.
    Nothing is committed to the project's repo.

## Design

- **`kb` does the work.** It already knows the added folders and the spec format. Jotlet looping
  over folders and calling `kb spec list --dir` for each was rejected: one process per project, and
  the rule for what counts as a project would live in two places.
- **Two additions to `kb`:** `spec status --expect-sha256` (as `kb edit` has), so you never approve
  text you did not read, and `spec new --problem`.
- **In Jotlet** the list opens from Projects, not as a new tab. Spec text is untrusted and goes
  through `renderMarkdown`.
- Approving in Jotlet complements `kb agents init --guard`, which makes an agent ask first.

## Tasks

pkb-cli, released first:

- [x] T1: Add `kb spec list --all` over the added folders (R1) [bd:kb-mxn]
- [x] T2: Add `--expect-sha256` to `kb spec status` and return the hash when a spec is read (R3) [bd:kb-ffb]
- [x] T3: Add `--problem` to `kb spec new` (R4) [bd:kb-f6c]

jotlet, after that release:

- [x] T4: Add the spec list and reading view, with demo backend data (R2) [bd:kb-eeu]
- [x] T5: Add Approve (R3) [bd:kb-1si]
- [x] T6: Add new-spec capture (R4) [bd:kb-jzk]
- [x] T7: Update `docs/reference/actions.md` and the in-app help [bd:kb-zba]

## Open questions

- Should drafts waiting for approval show a count on the menu bar icon? Proposed: no.
- Build this before or after the rest of spec 0001? Proposed: after, as both change Jotlet's menus.
