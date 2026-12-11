# How to search by meaning

`kb search` matches words and also *meaning* -- "remote access to my home network" finds the
Tailscale note even if it never uses those words. It runs a small embedding model inside the `kb`
process: no server, no daemon, and no network at search time.

## Get the model

There is nothing to install. The model (about 30 MB) is fetched once, by:

```bash
kb index     # fetches the model if it's missing, then embeds every entry
```

`kb setup` does the same. Afterwards, plain `kb search "..."` combines keyword and meaning matches.

## Use

```bash
kb search "tests that fail randomly"            # keyword + semantic, fused
kb search "baking" --semantic                   # meaning only (errors if unavailable)
kb search "tailscale" --keyword                 # exact FTS5 match only
```

## Keep it up to date

You normally don't have to. Every command that writes (`new`, `journal -m`,
`tag`, `mv`, `rm`, `inbox`, `sync`, the web UI) re-embeds just what changed.
If the vectors are missing — a fresh clone, an entry hand-edited outside `kb`
— `kb search` builds them first and says so on stderr. `kb doctor` reports
`N/M entries embedded`. `kb index --full` rebuilds the keyword index from
scratch and reuses any vector whose text and model haven't changed.

## Keep it entirely offline

Only `kb index` and `kb setup` may fetch the model, and only when it isn't
already on disk. If your network blocks Hugging Face, copy the model directory
over by any approved route and point kb at it:

```bash
export PKB_SEMANTIC_MODEL=/path/to/potion-base-8M     # a local directory
kb index
```

Without the model, `kb search` falls back to keyword search and tells you why;
nothing breaks. To turn the feature off in a data repo, set
`semantic.enabled: false` in `.pkb/config.yml` (see [config
reference](../reference/config.md)).
