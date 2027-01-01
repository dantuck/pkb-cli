---
id: 0005
title: "Keep attached files in the data repo's git history"
status: accepted
created: "2027-01-01T14:39:20.907153-07:00"
updated: "2027-01-01T14:39:20.907153-07:00"
tags: []
---

# Keep attached files in the data repo's git history

## Context

Attached images and files ([spec 0008](../specs/0008-attach-images-and-files-to-journal-entries-and-notes.md))
have to live somewhere that moves with the notes. The data repo is a git repository that kb commits
to after every change, and synced memo attachments are already kept in it.

## Decision

Copy each file to `assets/<entry id>/` and commit it like any other change. Refuse a file over
`attach.max_mb` (10 MB by default).

## Consequences

- Attachments are backed up and move between machines with no extra setup.
- Git history keeps every file: deleting an attachment does not make the repo smaller.
- A file the data repo's `.gitignore` matches (such as `*.lock`) stays on one machine.

## Alternatives considered

- Git LFS: another tool to install on every machine, and a server that supports it.
- A folder outside git: nothing would sync or back it up.
- `sources/`: it is a read-only mirror of other systems.
