---
id: 0006
title: "A beta channel for kb releases"
status: implementing
created: "2026-12-14T19:07:30.770910-07:00"
updated: "2026-12-14T22:39:41.266955-07:00"
tags: [pkb-cli]
---

# A beta channel for kb releases

## Problem

Every release goes to everyone who runs `kb update`. There is no way to let a few people try a change
first, or to ask someone to test a fix before it reaches everybody. The binary (spec 0004) makes this
easier to do than it was with Python: a release is one file per platform and a checksum.

## Goals

- A maintainer can publish a beta by hand, from any branch or commit, without touching `main` or the
  stable release.
- Someone joins the beta with one command, and leaves with one.
- Stable users never see a beta, and nobody gets one by accident.

## Non-goals

- Automatic betas on every merge, or nightly builds. A beta is cut when someone decides to.
- Betas for the Python `kb`. Only the binary has channels; the bridge release stays stable-only.
- Migrating data between beta and stable. A beta may write what stable does not read; the release page
  says so (see Open questions).

## Requirements

- R1: A beta is a GitHub pre-release that a maintainer starts by hand, and stable users do not see it.
  - Accept: running the beta workflow publishes `vX.Y.Z-beta.N` as a pre-release with the binary and
    checksum for every platform in `binaries`. GitHub's `releases/latest`, which `kb update` and
    `install.sh` read on stable, still returns the previous stable release.
- R2: One command joins the beta and one leaves it.
  - Accept: `kb config channel beta` saves the choice, `kb config channel` shows it and where it
    came from, and `kb config channel stable` goes back. `install.sh --beta` installs the newest beta
    and joins it. The choice is per machine, like `kb config editor`.
- R3: On the beta channel `kb update` takes the newest release, pre-releases included; on stable it takes
  only stable releases.
  - Accept: against a fake releases API with `0.30.0`, `0.31.0-beta.1` and `0.31.0-beta.2`, stable
    updates to `0.30.0` and beta to `0.31.0-beta.2`. With no beta published, a beta user gets the
    stable release and is told there is no beta yet.
- R4: Versions are ordered correctly, and `kb update` never moves backwards.
  - Accept: `0.31.0-beta.1` < `0.31.0-beta.2` < `0.31.0` < `0.31.1-beta.1`. A beta user on
    `0.31.0-beta.2` moves to `0.31.0` when it is released. A stable user who is running a beta build
    stays on it until a stable release is newer, and is told so.
- R5: The binary says which version and channel it is.
  - Accept: `kb --version` prints `kb 0.31.0-beta.2` for a beta build. The Manage panel's update JSON (`GET /api/admin/update`) has a `channel` and
    `kb doctor` shows it. The binaries workflow checks the version it built is the one
    that was asked for.
- R6: The Python `kb` stays identical, and never installs a beta.
  - Accept: `kb config` accepts `channel` in the Python `kb` too, so the help pages and errors keep
    matching (spec 0004 R2). The value is stored and has no effect there. The black-box suite passes
    against both.

## Design

- **Publishing.** A new workflow, `beta.yml`, is started by hand (`workflow_dispatch`) with a base
  version such as `0.31.0` and optionally a ref. It finds the next free `-beta.N` for that base, builds
  with the existing `binaries` workflow (which already takes a ref), and creates a pre-release with
  the files. Nothing is committed: the tag is created on the ref that was built.
- **Choosing the version.** `scripts/beta.py next BASE` reads the tag names and prints `BASE-beta.N`. It
  refuses a base that is not newer than the last stable release, because a beta sorts before its own
  release and would never be offered. `scripts/beta.py stamp VERSION` does the rewrite below. Both are
  tested (`tests/test_beta_script.py`).
- **Version in the binary.** `build.rs` reads the version from `pyproject.toml`. For a beta the workflow
  rewrites that one line in its own checkout before building, so the binary reports
  `0.31.0-beta.2` and the repository is untouched. The `check` job in `binaries` compares against the
  version it was given, not the one committed.
- **Finding releases.** Stable keeps `releases/latest`. Beta lists `releases?per_page=30`, drops drafts,
  and takes the highest version by the order in R4, not the first one listed, because the list is in
  creation order and a stable release can be newer than a beta made after it.
- **Version order.** The comparison in `src/update.rs` (`numbers`) ignores everything after the digits,
  so today it would call `0.31.0-beta.2` newer than `0.31.0`. It is replaced by a proper ordering:
  the numbers, then a version with a pre-release part sorts before the same version without one, and
  pre-releases compare by their dot-separated parts. This comes first, and is tested on its own.
- **The setting.** `channel` lives in the machine-local config next to `editor`. `PKB_CLI_CHANNEL`
  overrides it, which is what the tests use.
- **Rejected: a beta track in release-please.** It would give automatic changelogs for betas, but
  needs a second long-lived branch and a second manifest, and every beta would be tied to a merge.
  A solo maintainer wants to decide when. Rejected too: a separate repository or nightly builds.
  Record the choice as an ADR when this is approved.
- **Safety.** The move from Python (spec 0004) always takes the stable release. A beta only ever
  replaces a binary, with the same checksum check, and a failed update leaves the old binary.

## Tasks

- [x] T1: Order versions with pre-releases correctly, tested alone first (R4) [bd:kb-s5o1]
- [x] T2: `kb config channel`, in the binary and in the Python `kb` (R2, R6) [bd:kb-a2vn]
- [x] T3: `kb update` picks the release for the channel, and reports the channel (R3, R4, R5) [bd:kb-cxpc]
- [x] T4: Stamp a version into the build, and the `beta.yml` workflow (R1, R5) [bd:kb-ujua]
- [x] T5: `install.sh --beta` (R2) [bd:kb-gq3n]
- [x] T6: Docs: a how-to to join and leave, `reference/config.md` and `reference/cli.md`, the release steps (R2) [bd:kb-1pd5]
- [ ] T7: Publish one real beta, join it, update, and leave (R1 to R5) [bd:kb-jm4a]

## Open questions

- What does the release page say about data? A beta could write something stable does not read. Suggest a
  fixed warning in every beta's notes, and a one-time note the first time someone joins.
- Does release-please mind `vX.Y.Z-beta.N` tags and pre-releases? The repo uses a manifest, which should pin
  the last release, but this is checked with the first real beta (T7): the release PR must still propose
  the right version.
- When joining, should `kb update` run at once, or only say a beta is available?
- Should `kb update --channel beta` exist as a one-time choice that does not save? Not planned.
- T7 publishes to the real repository, and someone has to be asked to try it. By decision it waits for
  `rust-port` to be merged to `main` (spec 0004): a manual workflow can only be started from the default
  branch, and the first beta should be a beta of the Rust `kb`. Publishing it still needs approval then.
