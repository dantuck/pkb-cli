---
id: 0007
title: "Jotlet installs kb as its single program"
status: implementing
created: "2026-12-22T18:56:51.379110-07:00"
updated: "2026-12-22T19:07:33.975621-07:00"
tags: []
---

# Jotlet installs kb as its single program

## Problem

`kb` is now a single program, installed by `install.sh`. Jotlet's **Install** button still installs
the old Python package (`uv tool install git+...`), and downloads `uv` first if neither `uv` nor
`pipx` is there. Jotlet's privacy page and demo say the same. A new user gets a slower install of
something they do not need.

The button cannot just run `install.sh`: the script ends with `kb setup --yes`, which installs
optional tools with Homebrew, and Jotlet promises to install no Homebrew package.

## Goals

- Jotlet's **Install** installs the `kb` binary, the same way the README does.
- Jotlet, its website and its docs say what really happens.

## Non-goals

- Moving a Python `kb` that works. `kb update` already moves it to the binary (spec 0004).
- Changing what `install.sh` does when no option is given.

## Requirements

- R1: `install.sh --no-install` installs `kb` and runs `kb setup --yes --no-install`.
  - Accept: a test in `tests/test_install_sh.py`; without the option, setup runs as before.
- R2: With no `kb`, Jotlet's **Install** runs `install.sh --no-install`, then nothing needs `uv`,
  `pipx` or Python.
  - Accept: on an account with only `git`, Install leaves a binary at `~/.local/bin/kb`, `~/.pkb`
    exists, and no Homebrew package or `uv` was installed.
- R3: The welcome screen shows the command before you run it, and it also works pasted into Terminal.
  - Accept: tests of the steps in `setup.rs`; pasting it gives the same result.
- R4: A failed download or checksum says so and leaves no `kb` behind.
  - Accept: the existing `install.sh` tests.
- R5: With a `kb` that is too old, Install still runs `kb update`, which moves a Python install to
  the binary.
  - Accept: a test of the steps.
- R6: The privacy page, the demo and `reference/actions.md` describe the binary download.
  - Accept: no mention of `uv` or `pipx` as a way Jotlet installs `kb`.

## Design

**pkb-cli.** `install.sh` takes `--no-install`, alone or with `--beta`, and passes it to `kb setup`.
It reaches users when merged to `main`, with no `kb` release. That must happen before the Jotlet
release: the script on `main` today rejects an option it does not know, so Install would fail.

**Jotlet.** The one install step becomes
`curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash -s -- --no-install`,
which runs setup too. The `uv` step and the `installer` check go. Released as 0.21.1.

**Rejected:** Jotlet downloading and checking the binary itself (a second copy of what `install.sh`
does, which would drift); running `install.sh` as it is (installs Homebrew packages unasked);
changing only the website (it would then be wrong about the app).

## Tasks

- [x] T1: pkb-cli: `install.sh --no-install`, with a test and the README (R1, R4) [bd:kb-qwyi]
- [x] T2: Jotlet: the welcome screen's steps, with tests (R2, R3, R5) [bd:kb-0oeu]
- [x] T3: Jotlet: privacy page, demo and reference (R6) [bd:kb-prkp]
- [ ] T4: Try it on a clean account, then release Jotlet 0.21.1 (R2) [bd:kb-6pvj]

## Open questions

- None.
