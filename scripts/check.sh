#!/usr/bin/env bash
# Everything that can be checked on this machine, before pushing. CI adds Linux, Windows and the Worker.
#
# tests/blackbox/rust-passing.txt names the black-box tests the Rust kb already passes, one per line
# (e.g. tests.blackbox.test_entries.EntryTest). They must keep passing: add to it as pieces are ported.
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s\n' "$*"; }

step "ruff"
if command -v ruff >/dev/null; then ruff check .; else uvx ruff check .; fi

step "python tests (includes the black-box suite against the Python kb)"
python3 -m unittest discover -s tests

step "rust: format, lint, test, build"
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --locked --release

step "black-box tests the Rust kb must pass"
ported=$(grep -vE '^[[:space:]]*(#|$)' tests/blackbox/rust-passing.txt || true)
if [ -z "$ported" ]; then
  echo "none ported yet"
else
  # shellcheck disable=SC2086  # one test name per word
  KB_BIN=target/release/kb python3 -m unittest $ported
fi

printf '\nall checks passed\n'
