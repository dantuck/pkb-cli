#!/usr/bin/env bash
# List the Python kb code that the black-box suite never reaches (spec 0004, T14): what is left to
# compare with the Rust binary. Needs uv. Prints the files with gaps, and writes the missing lines
# to $OUT (default: a temporary folder).
set -euo pipefail
cd "$(dirname "$0")/.."
repo=$PWD
out=${OUT:-$(mktemp -d)}
mkdir -p "$out/data"
uv venv -q "$out/venv"
uv pip install -q --python "$out/venv/bin/python" coverage
cat > "$out/cov.rc" <<RC
[run]
branch = True
parallel = True
data_file = $out/data/cov
source = $repo/pkb_cli
sigterm = True
RC
# every Python process in the venv, including the git hook and the web server, records coverage
site=$("$out/venv/bin/python" -c "import sysconfig; print(sysconfig.get_paths()['purelib'])")
echo "import os; os.environ.setdefault('COVERAGE_PROCESS_START', '$out/cov.rc'); import coverage; coverage.process_startup()" > "$site/zz_cov.pth"
# the tests of the binary's own update, migrate and pickers fail here: they are written for the binary
KB_BIN="$out/venv/bin/python -m pkb_cli" python3 -m unittest discover -s tests/blackbox -t . > "$out/run.log" 2>&1 || true
tail -3 "$out/run.log"
(cd "$out/data" && "$out/venv/bin/python" -m coverage combine --rcfile="$out/cov.rc" --data-file="$out/combined" ./cov.* > /dev/null)
"$out/venv/bin/python" -m coverage report --rcfile="$out/cov.rc" --data-file="$out/combined" --skip-empty --sort=cover |
  sed "s#$repo/pkb_cli/##"
"$out/venv/bin/python" -m coverage json --rcfile="$out/cov.rc" --data-file="$out/combined" -o "$out/cov.json" -q
echo "missing lines: $out/cov.json"
