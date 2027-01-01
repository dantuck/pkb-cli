---
id: 0008
title: "Attach images and files to journal entries and notes"
status: implementing
created: "2027-01-01T14:29:55.864284-07:00"
updated: "2027-01-01T14:51:17.446007-07:00"
tags: [pkb-cli, jotlet]
---

# Attach images and files to journal entries and notes

## Problem

A screenshot, PDF or other file cannot be added to a journal entry or note. Only synced memos bring
attachments, which are kept in `sources/memos/assets/<entry>/` and linked from the entry's Markdown.
Jotlet cannot show those images either: it loads only its own and `data:` images.

## Goals

- Attach images and files to journal entries and to your own notes, from Jotlet or the CLI.
- See attached images in Jotlet and `kb web`.
- Keep attachments with the notes, so they are committed and move between machines with them.

## Non-goals

- Editing, resizing or annotating images.
- Searching inside attached files.
- Uploading from `kb web` or the phone page, for now.
- Git LFS or storage outside the data repo.

## Requirements

kb:

- R1: `kb attach <id> <file>...` copies each file to `assets/<id>/` and appends a Markdown link to the
  entry, rooted at `/assets/<id>/`: shown inline for images, a plain link for other files. `today`
  or a date names
  a journal entry, which is created if needed.
  - Accept: the entry passes `kb validate`, the source file is untouched, a second file with the
    same name does not overwrite the first, and an unsafe name cannot leave the folder.
- R2: `--no-append` only copies and returns the Markdown; `--json` returns path and Markdown.
  - Accept: the entry is unchanged and the returned link resolves.
- R3: A file over the size limit (10 MB, setting `attach.max_mb`) is refused, and nothing changes.
- R4: `kb web` serves and shows attachments, without letting an attached file run script. `kb rm`
  and discarding an inbox item remove the entry's attachments unless another entry links to them.

Jotlet:

- R5: In a journal entry, a note being edited or a new note, you can attach by pasting an image,
  dropping files on the panel, or choosing **Attach file** (a file picker).
  - Accept: the link appears where you were typing. For a new note the files are listed, and are
    attached once it is saved. Cancelling leaves nothing behind.
- R6: Attached images, including synced memo images, show in the entry.
  - Accept: only files inside the data repo's two attachment folders are read. Remote images stay
    blocked.
- R7: Clicking an attached image or PDF opens it in the default app; any other file, SVG included
  (it could run script in a browser), is shown in Finder and never run.
- R8: With a `kb` that is too old, Jotlet says to run `kb update`, and nothing typed is lost.

## Design

- **`kb` owns the files.** Jotlet passes paths to `kb attach`, after `--`. A pasted image is written
  to a temporary file first, which is removed afterwards.
- **`assets/<entry-id>/`, linked from the repo root,** the same shape as the memo attachments.
  Writing into `sources/` was rejected: it is a read-only mirror of other systems.
- **Committed to git.** Simple and synced, but history keeps every file for good, which the size
  limit bounds. [Decision 0005](../decisions/0005-keep-attached-files-in-the-data-repo-s-git-history.md) records this.
- **Images reach Jotlet through a read-only protocol** limited to the attachment folders, added to
  the CSP's `img-src`. Text still renders only through `renderMarkdown`. Passing `data:` URLs through
  the Markdown was rejected: it loads every image into the page's text.
- **The panel must stay open** while the file picker is up or files are dragged over from Finder,
  though it normally hides when it loses focus. Dragging needs a short trial first; if it cannot be
  made to work unpinned, dropping is supported on a pinned panel only.

## Tasks

pkb-cli:

- [x] T1: Write the decision record on storing attachments in git [bd:kb-md75]
- [x] T2: Add `kb attach` with the size limit, and its reference and how-to pages (R1 to R3) [bd:kb-cujp]
- [x] T3: Serve attachments in `kb web`, and remove them with `kb rm` (R4) [bd:kb-upqe]

jotlet, after that release:

- [ ] T4: Show attached images and open attached files (R6, R7) [bd:kb-5w3p]
- [ ] T5: Attach by paste and file picker, with docs, help and demo backend (R5, R8) [bd:kb-6a2o]
- [ ] T6: Attach by drag and drop (R5) [bd:kb-570k]

## Open questions

- Is committing files to git with a 10 MB limit right for you? (Proposed: yes.)
- Photos keep their metadata, including location. Should `kb attach` strip it? (Proposed: no.)
