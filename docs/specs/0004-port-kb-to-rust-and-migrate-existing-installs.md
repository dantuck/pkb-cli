---
id: 0004
title: "Port kb to Rust and migrate existing installs"
status: implementing
created: "2026-12-10T09:59:00.706117-07:00"
updated: "2026-12-14T19:05:14.889167-07:00"
tags: [pkb-cli]
---

# Port kb to Rust and migrate existing installs

## Problem

`kb` needs Python and `uv` or `pipx` on every machine, and its behaviour changes with the Python
version underneath it (see spec 0003). A single native binary removes both. Existing installs must
get there through the `kb update` they already have.

## Goals

- `kb` is a native Rust binary with the same commands, output and data.
- An existing install moves to it with `kb update`, with nothing to repair by hand.
- A failed move leaves a working `kb`.

## Non-goals

- New features, or changes to commands, `--json` output or the data repo format. The one exception
  is the picker (R10).
- Rewriting the Cloudflare Worker or the web pages. They are embedded in the binary as they are.

## What an existing install does today

`kb update` reads the latest release tag, runs `uv tool install --force git+...@vX.Y.Z` (or `pipx`),
then runs `kb service refresh` and `kb remind push deploy --ask` from what it just installed. A
source checkout runs `git pull` instead. So a release that cannot be installed by `uv` breaks every
install that has not moved yet.

These point at the Python install and would break when it is removed:

- launchd and systemd units (`python -m pkb_cli ...`).
- The pre-commit hook in each data repo (`python -m pkb_cli.validate_frontmatter`).
- The Claude Code skill, a symlink into the installed package.

## Requirements

- R1: A trial binary runs on the machine `kb` is developed on, and reaches `api.github.com` through the
  operating system's certificates.
  - Accept: it downloads, runs and reaches `api.github.com` on the development Mac (done: 200 OK).
    It was meant to be tried on the work computer too, behind Zscaler. That is not being done, by
    decision: if it works on this machine, that is enough. What stays unproven is Zscaler. R7 is the
    backstop: if the binary cannot download or run there, the Python `kb` stays and says why.
- R2: The binary matches the Python `kb`.
  - Accept: one black-box test suite passes against both, covering every command, `--json` output
    and files written. The web UI, sync, reminders and semantic search are included.
- R3: HTTPS is verified by the operating system.
  - Accept: update, sync and reminders work on the Zscaler network with no extra to install.
- R4: Releases carry a binary and checksum for each supported platform, tagged `vX.Y.Z` as now.
- R5: `kb update` from any released Python version ends on the binary.
  - Accept: tested from the current release and from the oldest one still in use, with `uv` and
    with `pipx`.
- R6: The move repoints services, known pre-commit hooks and the skill before removing Python.
  - Accept: after it, `kb doctor` is clean, and committing in a data repo runs validation.
- R7: A failed move changes nothing that matters.
  - Accept: with the download blocked, a bad checksum, or a binary that will not start, the Python
    `kb` still works, says why, and tries again on the next update.
- R8: The binary updates itself.
  - Accept: `kb update` verifies the checksum and replaces itself, keeping the old binary if the
    new one fails to start.

- R9: The Rust code is built test-first.
  - Accept: each behaviour starts as a failing test, seen to fail, before the code that passes it.
    CI runs `cargo test` on every platform. The T1 trial binary is throwaway and exempt.
- R10: The interactive picker is part of `kb`; `fzf` is not needed.
  - Accept: with no `fzf` on `PATH`, on macOS, Linux and Windows, `search`, `journal`, `inbox`,
    `todo`, `tag` and `link` open the picker where Python `kb` opened `fzf`: only with a terminal
    on both ends, and not with `--plain` or `--json`.
  - Accept: it filters as you type, previews the highlighted item, selects several with Tab, takes
    typed text as a new tag, and leaves with Esc or Ctrl-C having changed nothing.
  - Accept: `kb setup` and `kb doctor` no longer suggest installing `fzf`.

## Design

- **Picker.** `nucleo-matcher` (the Helix editor's fuzzy matcher) ranks the lines and `crossterm`
  draws them. Previews are read by `kb` itself, except a todo's, which is `bd show`. `fzf` is not
  used even when installed, so its settings do not apply. Decision record:
  [0003](../decisions/0003-build-the-picker-into-kb-instead-of-calling-fzf.md).
- **Release assets.** Each release carries `kb-aarch64-apple-darwin`,
  `kb-x86_64-unknown-linux-musl` and `kb-x86_64-pc-windows-msvc.exe`, each the program itself
  (nothing to unpack) with a `<name>.sha256` beside it in `sha256sum` format. They are attached a
  few minutes after the release appears, so an updater must treat a missing one as "not yet".
  The version is the one in `pyproject.toml`. Intel Macs are not built; Linux on ARM is not yet.
- **Self-update.** `kb update` reads the latest release from GitHub's API and takes this
  platform's asset and checksum from it. The download goes beside the running program; it replaces
  it only after the checksum matches and `<new> --version` reports that release. Anything else
  leaves the old program in place. The new program then rewrites the Claude Code skill if it was
  installed, refreshes the services and offers the Worker deploy, as `kb update` does now. A `kb`
  built in a checkout is told to rebuild instead. `PKB_CLI_REPO` picks the repository and
  `PKB_CLI_API` the API address.
- **Port, then cut over once.** Rust is built beside `pkb_cli/` on the `rust-port` branch. Nothing
  ships to users until R2 passes.
- **Bridge release.** The cutover release is still a Python package that `uv` can install, holding
  the whole Python `kb` plus a `migrate` step. `kb service refresh`, which old updates already run,
  starts it. It downloads the binary, checks it, repoints everything, then uninstalls the Python
  tool. If any step fails, the Python `kb` stays.
- **The move, in order.** The bridge's `kb migrate` (run by `kb service refresh`, and by hand)
  1. downloads this version's binary and checksum with `curl` and checks both, and that it starts;
  2. swaps the binary in for the `uv`/`pipx` link on `PATH`, keeping the link's target;
  3. runs the binary's `kb migrate`, which repoints the services, the skill, and the pre-commit
     hook of every repo it knows (the central one, the current one, those named by service units);
  4. on any failure puts the link back, so the Python `kb` is as it was;
  5. otherwise uninstalls the Python tool, puts the binary back where the uninstall removed it,
     and leaves a shim at the old interpreter's path that runs `kb validate`.
  The shim is what keeps hooks in repos nobody knew of working: they `exec` that interpreter. The
  binary's own `kb migrate` does step 3 alone, for source builds, and never removes anything.
- **After the bridge**, the root `pyproject.toml` stays installable as a small downloader, for
  installs that skipped the bridge. It cannot be removed while old installs may exist.
- **Downloads in the bridge** must work behind Zscaler without `system-certs`, so they use the
  operating system's tools (`curl`) rather than Python's TLS.
- **Source checkouts** are told to build with `cargo` and run `kb migrate` themselves.
- Decision record: [0002](../decisions/0002-rewrite-kb-in-rust-and-move-installs-through-a-python-bridge.md).

- **Meaning search** is built in, on `model2vec-rs`, the library Python's `model2vec` encodes with,
  so vectors in `.pkb/fts.db` and the model cache are shared. Without Python's optional extra there
  is no off state: `kb index` and `kb setup` fetch the model (about 30 MB) unless
  `semantic.enabled: false`.

### How parity is measured (T14)

Passing the suite shows the behaviours someone wrote a test for, so `scripts/parity-coverage.sh`
runs the black-box suite against the Python `kb` under coverage and lists the Python code it never
reaches. Each gap is closed by a test that passes on both, or named as a difference on purpose with
its reason, such as the fzf pickers (R10), `migrate`, `update` and meaning search. Behaviour that
only runs on one OS is checked on that OS in CI. The gap list is reported by file, and the aim is
an empty list apart from the named differences.

Where it stands: 20 scenarios replay about 590 commands and requests against recordings made by the
Python `kb`, and the suite reaches 82% of its lines (88% without `migrate`, `updater` and `semantic`).
The scenarios found a dozen crashes and wrong answers in the Python `kb`, fixed in both, and a handful
of gaps in the Rust one. What the suite still does
not reach, and why:

| Python code | Why it is not compared |
| --- | --- |
| the fzf pickers in `cli.py` (`_todo_interactive`, `_search_interactive`, `_inbox_interactive`, `_journal_interactive`, `_fzf_select` and friends) | Replaced by the built-in picker (R10), which has its own tests in `test_picker.py` |
| `migrate.py`, `updater.py` | Python only, by design: the binary has its own `update` and `migrate` (T9, T10, T11) |
| `semantic.py` and the semantic parts of `search.py`, `health.py` | Meaning search is built into the binary (T7) and the model is fetched, so it is tested in `test_semantic.py` instead |
| `service.py` (systemd on Linux, launchd on macOS), `notifier.py`, `reminders.py` | Each OS runs only its own branch, so CI runs it on that OS, in `test_service.py` and `test_remind.py` |
| `worker_deploy.py`, the network half of `sync_memos.py` | Need a Cloudflare account or a live server; tested with fakes |
| the HTTP error page for a method with no route (`PUT /api/health`) | Python's built-in HTML page; the Rust server answers 404 in JSON |
| how a failure is worded (connection refused, bad JSON) | The operating system's and each language's own text; the error line and exit code still match |
| `pkb_cli/__init__.py`, the `__main__` guard and similar one-liners | Nothing to compare |

The scenarios skip the fzf hint lines, the update line of `doctor`, the meaning-search lines, and the
`pipx` advice, because the binary does those differently on purpose.

## Tasks

- [x] T1: Trial binary built by CI, and run on the development machine (R1) [bd:kb-b7x]
- [x] T2: Black-box test suite that passes against the Python `kb` (R2) [bd:kb-vz3]
- [x] T3: Port the data repo core: entries, frontmatter, ids, links, validation, index, search (R2) [bd:kb-l53]
- [x] T4: Port todos, specs, decision records, project docs and agent files (R2) [bd:kb-e7x]
- [x] T5: Port sync, reminders, notifications and the Worker deploy (R2, R3) [bd:kb-wm5]
- [x] T6: Port the web UI server, services, setup and doctor (R2) [bd:kb-vyy]
- [x] T7: Port semantic search (R2) [bd:kb-au6]
- [x] T8: Publish binaries and checksums on release (R4) [bd:kb-kdw]
- [x] T9: Self-update (R8) [bd:kb-4do]
- [ ] T10: `migrate` step and bridge release (R5, R6, R7) [bd:kb-s6p]
- [x] T11: Test upgrades from old versions, including failures (R5, R7) [bd:kb-jo3]
- [x] T12: Update the install script and docs [bd:kb-ili]
- [x] T13: Build the picker into `kb` and drop `fzf` (R10) [bd:kb-x1r]
- [x] T14: Close the black-box coverage gaps, so every behaviour of the Python `kb` is compared (R2) [bd:kb-2d0]

## Open questions

- Which platforms? Intel Macs are not needed. What is the work computer, and is Windows needed?
- Will the work computer run an unsigned binary? On a Mac, is an Apple developer signature needed?
- ~~Can hooks in data repos that `kb` does not know about be found?~~ Not all of them, so the move
  leaves a shim at the old interpreter's path that runs `kb validate` (see The move, in order). It
  is tried against real `uv` and a repo kb had not been told about. `uv tool list` then warns about
  a "malformed tool" there, which is the price.
- What is the oldest version still installed anywhere?
- Spec 0003 (`system-certs`) is not yet confirmed at work. Ship it first, so the work computer can
  update at all?
