---
id: 0002
title: "Rewrite kb in Rust and move installs through a Python bridge"
status: accepted
created: "2026-12-10T09:59:00.747895-07:00"
updated: "2026-12-10T09:59:00.747895-07:00"
tags: [pkb-cli]
---

# Rewrite kb in Rust and move installs through a Python bridge

## Context

`kb` depends on a Python install whose version changes its behaviour. Installed copies update
themselves with `uv` or `pipx` from the latest git tag. See
[spec 0004](../specs/0004-port-kb-to-rust-and-migrate-existing-installs.md).

## Decision

Rewrite `kb` in Rust. Move existing installs with a bridge release that is still installable by
`uv`, keeps the Python `kb` until the binary is verified, and then removes it.

## Consequences

- One binary, with no Python to manage.
- About 11,000 lines to port, and two implementations to keep in step until cutover.
- The repo stays `uv`-installable after cutover.
- Releases need per-platform builds, and possibly code signing.

## Alternatives considered

- Stay in Python: far less work; spec 0003 already addresses the certificate failure.
- Build with `maturin` so `uv` installs Rust from git: needs a Rust toolchain on every machine.
- Ask users to reinstall by hand: simplest, but leaves services and hooks pointing at nothing.
