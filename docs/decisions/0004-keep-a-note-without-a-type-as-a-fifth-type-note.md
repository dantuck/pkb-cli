---
id: 0004
title: "Keep a note without a type as a fifth type, note"
status: accepted
created: "2026-12-16T14:32:54.140007-07:00"
updated: "2026-12-16T14:33:08.756032-07:00"
tags: []
---

# Keep a note without a type as a fifth type, note

## Context

An idea, a list or rough meeting notes may fit none of the four Diataxis types. Such a note could be
logged in the journal or discarded, but could not stay a note of its own: left in the inbox, `kb
triage` flags it once it is old. The design principles said four types, "full stop"
([spec 0005](../specs/0005-capture-to-the-inbox-and-keep-a-note-without-a-type.md)).

## Decision

Add one type, `note`, in `notes/`, with `extension: note`. It means "not classified, on purpose". It
is reached through the inbox only (`kb inbox <id> keep`), and `kb mv <id> --type` gives it a
Diataxis type later. The four types remain the only classification.

## Consequences

- The inbox means "not decided yet" again.
- A kept note is one of your own notes: `kb search` and `kb recent` return it.
- An older `kb` rejects the type in `kb validate` and its pre-commit hook, so every machine sharing
  a repo must be updated before the first note is kept.

## Alternatives considered

- Leave untyped notes in the inbox: flagged for ever, and the count stops meaning "needs attention".
- A flag on an inbox item that silences triage: two states in one folder, which every reader of the
  inbox must check.
- The journal: the note is buried under a date and has no title of its own.
