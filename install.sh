#!/usr/bin/env bash
# Install `kb`, the pkb-cli command, from its latest release.
#
#   curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash
#
# This installs the TOOL only. It has no opinion about your personal pkb data
# repo (tutorials/how-to/journal/inbox/sources/etc) -- that's a separate,
# typically private repo. Clone it yourself, then run `kb setup` from inside
# it to wire up validation, search indexing, and sync.
#
# `kb` is one program: it is downloaded, checked against its checksum, put in
# ~/.local/bin (or $PKB_CLI_BIN_DIR) and followed by `kb setup --yes`. It needs
# only curl. Override the source with $PKB_CLI_REPO (an "owner/repo" GitHub
# slug) and the version with $PKB_CLI_REF (a release tag). Safe to re-run:
# replaces the binary and refreshes its services. Update later with `kb update`.
set -euo pipefail

REPO="${PKB_CLI_REPO:-dantuck/pkb-cli}"
BIN_DIR="${PKB_CLI_BIN_DIR:-$HOME/.local/bin}"
DOWNLOADS="${PKB_CLI_DOWNLOADS:-https://github.com}"

fail() {
  echo "error: $*" >&2
  exit 1
}

EXE=""
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) ASSET=kb-aarch64-apple-darwin ;;
  Linux/x86_64) ASSET=kb-x86_64-unknown-linux-musl ;;
  MINGW*/x86_64 | MSYS*/x86_64)
    ASSET=kb-x86_64-pc-windows-msvc.exe
    EXE=.exe
    ;;
  *) fail "there is no kb binary for $(uname -s) on $(uname -m) -- build it with cargo from https://github.com/$REPO" ;;
esac
KB="$BIN_DIR/kb$EXE"

# A Python kb (uv or pipx) has services and git hooks pointing into it, which only
# its own update knows how to move. uv and pipx leave a Python script on PATH.
for found in "$KB" "$(command -v kb || true)"; do
  if [ -f "$found" ] && head -n 1 "$found" 2>/dev/null | grep -q '^#!.*python'; then
    fail "kb is already installed with Python (uv or pipx) at $found -- run \`kb update\` to move it to the binary"
  fi
done

if [ -n "${PKB_CLI_REF:-}" ]; then
  FROM="$DOWNLOADS/$REPO/releases/download/$PKB_CLI_REF"
else
  FROM="$DOWNLOADS/$REPO/releases/latest/download"
fi

mkdir -p "$BIN_DIR"
# beside where it will live, so that putting it there is one rename
WORK="$(mktemp -d "$BIN_DIR/.kb-install.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

echo "downloading $ASSET from $REPO"
for file in "$ASSET" "$ASSET.sha256"; do
  curl -fsSL -o "$WORK/$file" "$FROM/$file" ||
    fail "couldn't download $FROM/$file -- a new release gets its binaries a few minutes after it appears"
done

if command -v sha256sum >/dev/null 2>&1; then
  digest="$(sha256sum "$WORK/$ASSET")"
else
  digest="$(shasum -a 256 "$WORK/$ASSET")"
fi
[ "${digest%% *}" = "$(cut -d ' ' -f 1 "$WORK/$ASSET.sha256")" ] ||
  fail "the download doesn't match its checksum -- nothing was installed"

chmod +x "$WORK/$ASSET"
version="$("$WORK/$ASSET" --version 2>/dev/null || true)"
case "$version" in
  "kb "*) ;;
  *) fail "the downloaded kb wouldn't start here -- nothing was installed" ;;
esac

again=""
[ -e "$KB" ] && again=yes
mv -f "$WORK/$ASSET" "$KB"
echo "installed $version at $KB"

"$KB" setup --yes
if [ -n "$again" ]; then
  # restart anything still running the old binary
  "$KB" service refresh || true
fi

echo
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "$BIN_DIR isn't on your PATH -- add it, then open a new shell." ;;
esac
echo "next: clone your own pkb data repo (private, separate from this tool),"
echo "then run 'kb setup' from inside it."
