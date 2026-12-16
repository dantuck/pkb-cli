# How to triage the inbox

`inbox/` is a queue, not storage — see [explanation: design
principles](../explanation/design.md) for why nothing lives there
permanently. This is the day-to-day procedure for clearing it.

## Put something in it

```bash
kb new inbox "An idea" --body "try the new thing"
```

Use this when you don't want to choose a type yet. Sync writes here too.

## Check what's waiting

```bash
kb inbox
```

Lists current inbox contents with age, and opens an interactive
promote/keep/redirect/discard picker if you have `fzf` and a terminal (the Rust `kb` needs only the
terminal).

## Resolve one item

Every inbox file ends in one of four states:

```bash
kb inbox <id> promote how-to    # rewrite/move into core content (tutorials/how-to/reference/explanation)
kb inbox <id> keep              # keep as a note with no type, in notes/
kb inbox <id> redirect          # append into that day's journal entry instead
kb inbox <id> discard           # delete outright, not worth keeping
```

These also work non-interactively (no `fzf`/terminal needed), which is what
makes them scriptable.

Keep an idea, a list or rough meeting notes that fit none of the four types.
`kb search` and `kb recent` show kept notes, and `kb mv <id> --type how-to` files
one later. An older `kb` rejects the `note` type in `kb validate` and its
pre-commit hook, so update `kb` on every machine that shares the repo before
keeping your first note.

## Check for overdue items

```bash
kb triage
```

Read-only: flags anything older than the configured threshold (default 14
days). Pass `--json` for scripts or monitoring — run it on the same cadence
as ingestion so nothing quietly rots in the inbox.
