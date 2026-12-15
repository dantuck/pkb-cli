#!/usr/bin/env python3
"""What the beta workflow needs (spec 0006): the next beta's version, and a build that says it.

  scripts/beta.py next BASE < tags     print BASE-beta.N, N one more than the last beta of BASE,
                                       from the repository's tag names, one per line
  scripts/beta.py stamp VERSION [FILE] write VERSION as the version in pyproject.toml, which is
                                       where the binary reads its version from

Standard library only, and Python 3.9: it runs on a bare runner.
"""
import re
import sys

BASE = re.compile(r"^\d+\.\d+\.\d+$")
VERSION = re.compile(r"^\d+\.\d+\.\d+(-beta\.\d+)?$")
STABLE_TAG = re.compile(r"^v(\d+)\.(\d+)\.(\d+)$")


def numbers(version):
    return tuple(int(part) for part in version.split("."))


def next_beta(base, tags):
    """BASE-beta.N for the next N, or raise ValueError if BASE can't have betas."""
    if not BASE.match(base):
        raise ValueError(f"the base version must look like 1.2.3, not '{base}'")
    stable = [tuple(map(int, match.groups())) for match in map(STABLE_TAG.match, tags) if match]
    # a beta sorts before its own release, so one for a version already out would never be offered
    if stable and numbers(base) <= max(stable):
        latest = ".".join(map(str, max(stable)))
        raise ValueError(f"{base} is not newer than the stable release {latest}; a beta of it would never be offered")
    found = [int(match.group(1)) for match in (re.fullmatch(rf"v{re.escape(base)}-beta\.(\d+)", tag) for tag in tags)
             if match]
    return f"{base}-beta.{max(found, default=0) + 1}"


def stamp(version, path="pyproject.toml"):
    """Put `version` on pyproject.toml's version line, and change nothing else."""
    if not VERSION.match(version):
        raise ValueError(f"the version must look like 1.2.3 or 1.2.3-beta.1, not '{version}'")
    try:
        with open(path, encoding="utf-8", newline="") as f:
            lines = f.read().splitlines(keepends=True)
    except OSError as why:
        raise ValueError(f"can't read {path}: {why}") from why
    for at, line in enumerate(lines):
        if line.startswith('version = "'):
            lines[at] = f'version = "{version}"' + line[len(line.rstrip("\r\n")):]
            break
    else:
        raise ValueError(f"no version line in {path}")
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.write("".join(lines))


def main(argv):
    try:
        if len(argv) == 3 and argv[1] == "next":
            print(next_beta(argv[2], [line.strip() for line in sys.stdin if line.strip()]))
        elif len(argv) in (3, 4) and argv[1] == "stamp":
            stamp(argv[2], *argv[3:])
        else:
            print(__doc__, file=sys.stderr)
            return 2
    except ValueError as why:
        print(f"error: {why}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
