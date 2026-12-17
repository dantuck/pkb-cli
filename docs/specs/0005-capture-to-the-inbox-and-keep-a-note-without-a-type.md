---
id: 0005
title: "Capture to the inbox, and keep a note without a type"
status: done
created: "2026-12-14T18:49:59.742493-07:00"
updated: "2026-12-17T11:15:28.947191-07:00"
tags: [pkb-cli, jotlet]
---

# Capture to the inbox, and keep a note without a type

## Problem

Writing a note means choosing one of the four Diataxis types first. The inbox could hold it until
later, but only sync writes there. And an idea, a list or rough meeting notes may fit none of the
four: it can go to the journal or be discarded, but cannot stay a note of its own. Left in the
inbox, it is flagged by `kb triage` once it is older than `inbox_triage_days` (14 by default).

## Goals

- Write a note without choosing a type, and file it later.
- Keep a note that fits no type, without it being flagged or filed under a date.
- Leave the inbox meaning "not decided yet".

## Non-goals

- Classifying notes automatically.
- Folders, notebooks or any further types. There is one untyped kind.
- Capture or Keep in `kb web`, for now.
- Changing what sync puts in the inbox.

## Requirements

Capture:

- R1: `kb new inbox <title>` creates an inbox item, with `--body`, `--tags`, `--links` and `--json`
  as for the four types.
  - Accept: the file is in `inbox/` with `type` and `extension` both `inbox`, passes `kb validate`,
    and is listed by `kb inbox`. It can be promoted, redirected and discarded.
- R2: Jotlet's New Note saves to the inbox unless you pick a type.
  - Accept: the picker starts on Inbox each time a new note is started, ⌘↩ runs `kb new inbox`,
    and the four types can still be picked. A restored draft keeps the type it had. An inbox note
    starts with the cursor in its content; picking a type moves it to the title.
- R3: An inbox capture needs no title.
  - Accept: with the title empty, the first non-blank line of the content becomes the title, cut to
    60 characters, and the content is kept whole. With both empty, nothing is saved. A typed note
    still needs a title.

Keep:

- R4: `kb inbox <id> keep` files an item as a note with no Diataxis type.
  - Accept: it moves to `notes/` with `type` and `extension` both `note`, keeping its id, title,
    body, tags and links, and passes `kb validate`. `kb triage` and the inbox count ignore it. The
    interactive picker offers keep too.
- R5: A kept note is one of your own notes.
  - Accept: `kb search` without `--all` and `kb recent` return it, and `--type note` narrows to it.
    `kb edit`, `kb tag`, `kb link` and `kb rm` work on it.
- R6: A kept note can be given a type later.
  - Accept: `kb mv <id> --type how-to` moves it to `how-to/` with `extension` null. `kb mv` can
    rename a kept note, but cannot turn a typed entry into a kept one.
- R7: Jotlet offers Keep wherever it offers Promote.
  - Accept: a key and a button, in the Inbox tab and on an item being read, shown in the help. A
    kept note can be read, edited, renamed, re-filed and deleted there like a typed note, and shows
    up in "similar notes" and `[[` suggestions.

Both:

- R8: With a `kb` that is too old, Jotlet says to run `kb update`.
  - Accept: nothing is lost: the unsaved note stays in the form.

## Design

- **Capture reuses `kb new`.** `inbox` becomes a fifth value of its type argument. A separate
  `kb capture` command was rejected: it would take the same options and do the same work.
- **A kept note is its own type, `note`, in `notes/`.** It follows the existing rule that
  `extension` matches `type` for anything outside the four. Rejected:
  - Leaving untyped notes in the inbox: they are flagged for ever, and the count stops meaning
    "needs attention".
  - A flag on an inbox item that silences triage: two states in one folder, and every reader of the
    inbox must check the flag.
  - Using the journal: the note is buried under a date and has no title of its own.
- **This changes a design principle.** `docs/explanation/design.md` says there are four types, "full
  stop", and that nothing else becomes a fifth. A kept note is a fifth kind of note. The Diataxis
  types stay the only *classification*; `note` means "not classified, on purpose". This needs a
  decision record, and the principle reworded.
- **You reach `note` through the inbox only.** `kb new note` is not offered, so capture has one
  path and keeping is a choice made after looking at the item.
- **Older copies of `kb`.** A repo shared between machines will hold a type that an older `kb`
  rejects in `kb validate` and its pre-commit hook. Update every machine before keeping a note.
- **Jotlet** passes the title and body to `kb` as `new --flag=value … -- inbox <title>`, as for
  other user text, and renders bodies only through `renderMarkdown`.

Capture (R1 to R3) does not depend on Keep and does not touch the principle, so it ships first.

## Tasks

pkb-cli, capture:

- [x] T1: Add `inbox` to `kb new`, with docs (`reference/cli.md`, `how-to/triage-the-inbox.md`) (R1) [bd:kb-5bns]

jotlet, after that release:

- [x] T2: Default New Note to Inbox, take the title from the first line, and handle an older `kb`; [bd:kb-51ce]
  update `docs/reference/actions.md`, the in-app help and the demo backend (R2, R3, R8)

pkb-cli, keep:

- [x] T3: Write the decision record, and reword the principle in `explanation/design.md` [bd:kb-vzut]
- [x] T4: Add the `note` type and `notes/` folder to validation, indexing, search and recent, with [bd:kb-a1cl]
  the schema and layout reference pages (R4, R5)
- [x] T5: Add `keep` to `kb inbox` and its picker (R4) [bd:kb-o238]
- [x] T6: Let `kb mv` rename and re-file a kept note (R6) [bd:kb-pc2r]

jotlet, after that release:

- [x] T7: Add Keep and treat kept notes as your own notes, with docs, help and demo backend [bd:kb-i76u]
  (R7, R8)

## Decided

- The action is "Keep" and the type is `note`.
- A new note always starts on Inbox, so capture never depends on what you did last.
- This is built after spec 0004 (the Rust port), in Rust only.
- `kb web` gets capture and Keep later, not in these releases.
