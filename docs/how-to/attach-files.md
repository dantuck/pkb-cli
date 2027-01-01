# Attach images and files

## Attach to an entry

```bash
kb attach today ~/Desktop/screenshot.png          # today's journal entry
kb attach 2026-08-20-0900 report.pdf diagram.png  # an entry, by id
```

Each file is copied to `assets/<id>/` in the data repo, linked at the end of the entry and committed.
Images are shown inline; other files are plain links. `kb web` shows and serves them.

To place a link yourself, add `--no-append`: the file is copied and the Markdown is printed.

## Limits

- A file may be at most 10 MB. To change that, set `attach.max_mb` in
  [`.pkb/config.yml`](../reference/config.md).
- Git history keeps every file, so deleting one does not make the repo smaller.
- Photos keep their metadata, including where they were taken.
- Synced entries under `sources/` are read-only: attach to your own entries.

## Remove

`kb rm <id>` and `kb inbox <id> discard` remove the entry's files, unless another entry links to one.
Removing a link from an entry leaves the file in place.
