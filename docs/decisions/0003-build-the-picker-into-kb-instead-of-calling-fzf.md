---
id: 0003
title: "Build the picker into kb instead of calling fzf"
status: accepted
created: "2026-12-10T14:49:36.425065-07:00"
updated: "2026-12-10T14:49:36.425065-07:00"
tags: [pkb-cli]
---

# Build the picker into kb instead of calling fzf

## Context

Python `kb` opens `fzf` for its pickers and prints plain lists without it. The port to Rust
([spec 0004](../specs/0004-port-kb-to-rust-and-migrate-existing-installs.md)) is meant to leave one
binary with nothing else to install.

## Decision

Write a small picker inside `kb`, on `nucleo-matcher` for ranking and `crossterm` for the terminal,
and do not call `fzf` at all.

## Consequences

- Pickers work on every machine, Windows included, with nothing to install.
- There is picker code of our own to maintain: layout, keys, preview and multi-select.
- `fzf` settings and colours (`FZF_DEFAULT_OPTS`) no longer apply, and ranking differs slightly.
- `nucleo-matcher` is licensed MPL-2.0.

## Alternatives considered

- Keep calling `fzf`: least work, but it is a second thing to install on each machine.
- Use `fzf` when installed and our own otherwise: keeps users' settings, but means two pickers to
  maintain and test.
- `skim`, an `fzf` clone as a library: complete, but adds several hundred packages.
- `nucleo-picker`: needs a newer Rust than the project uses.
