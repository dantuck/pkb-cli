#!/usr/bin/env bash
# Run the black-box tests the Rust kb must pass (tests/blackbox/rust-passing.txt) against the
# release build. Used by scripts/check.sh and by CI.
set -euo pipefail
cd "$(dirname "$0")/.."

ported=$(grep -vE '^[[:space:]]*(#|$)' tests/blackbox/rust-passing.txt || true)
if [ -z "$ported" ]; then
  echo "none ported yet"
else
  # shellcheck disable=SC2086  # one test name per word
  KB_BIN=target/release/kb python3 -m unittest $ported
fi
