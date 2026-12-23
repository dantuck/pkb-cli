#!/usr/bin/env bash
# Install `kb`, the pkb-cli command, from its latest release.
#
#   curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash -s -- --beta
#   curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash -s -- --no-install
#
# --beta installs the newest release including betas, and joins the beta channel (`kb config
# channel beta`), so that `kb update` keeps taking betas. `kb config channel stable` leaves it.
# --no-install is passed on to `kb setup`, which then installs no other tools (no Homebrew packages).
#
# This installs the TOOL only. It has no opinion about your personal pkb data
# repo (tutorials/how-to/journal/inbox/sources/etc) -- that's a separate,
# typically private repo. Clone it yourself, then run `kb setup` from inside
# it to wire up validation, search indexing, and sync.
#
# `kb` is one program: it is downloaded, checked against its checksum, put in
# ~/.local/bin (or $PKB_CLI_BIN_DIR) and followed by `kb setup --yes`. It needs
# only curl. Override the source with $PKB_CLI_REPO (an "owner/repo" GitHub
# slug) and the version with $PKB_CLI_REF (a release tag; with --beta it is still a beta install). Safe to re-run:
# replaces the binary and refreshes its services. Update later with `kb update`.
set -euo pipefail

REPO="${PKB_CLI_REPO:-dantuck/pkb-cli}"
BIN_DIR="${PKB_CLI_BIN_DIR:-$HOME/.local/bin}"
DOWNLOADS="${PKB_CLI_DOWNLOADS:-https://github.com}"
API="${PKB_CLI_API:-https://api.github.com}"

fail() {
  echo "error: $*" >&2
  exit 1
}

BETA=""
SETUP=(--yes)
for option in "$@"; do
  case "$option" in
    --beta) BETA=yes ;;
    --no-install) SETUP+=(--no-install) ;;
    *) fail "unknown option '$option' -- there are --beta (install the newest beta and join the beta channel) and --no-install" ;;
  esac
done

# The newest release by version, betas included: a stable release can be newer than a beta made
# before it, and the list is in the order they were made. A beta sorts before its own release.
newest_tag() {
  grep -o '"tag_name": *"[^"]*"' | sed 's/.*"\([^"]*\)"$/\1/' |
    awk '{
      tag = $0; v = tag; sub(/^v/, "", v)
      split(v, parts, "-"); split(parts[1], n, ".")
      beta = (parts[2] != "") ? 0 : 1
      pre = 0; if (beta == 0) { split(parts[2], b, "."); pre = b[2] + 0 }
      printf "%06d.%06d.%06d.%d.%06d %s\n", n[1], n[2], n[3], beta, pre, tag
    }' | sort | tail -n 1 | cut -d ' ' -f 2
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

NOTE=""
if [ -n "$BETA" ] && [ -z "${PKB_CLI_REF:-}" ]; then
  listed="$(curl -fsSL "$API/repos/$REPO/releases?per_page=30")" ||
    fail "couldn't list the releases at $API -- nothing was installed"
  PKB_CLI_REF="$(printf '%s\n' "$listed" | newest_tag || true)"
  [ -n "$PKB_CLI_REF" ] || fail "couldn't find a release of $REPO -- nothing was installed"
  case "$PKB_CLI_REF" in
    *-*) ;;
    *) NOTE="no beta is newer than the stable release yet" ;;
  esac
fi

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
    fail "couldn't download $FROM/$file -- see https://github.com/$REPO/releases for what there is"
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
[ -z "$NOTE" ] || echo "$NOTE"
[ -z "$BETA" ] || "$KB" config channel beta

"$KB" setup "${SETUP[@]}"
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
