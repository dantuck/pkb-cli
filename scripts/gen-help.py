#!/usr/bin/env python3
"""Write src/help.txt, the help pages the Rust kb prints, from the Python kb's argument parser.
Run after changing a command's help."""
import argparse
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
os.environ["COLUMNS"] = "80"

from pkb_cli import cli  # noqa: E402


def pages(parser, path=()):
    """(name, parser) for the parser and every command under it; aliases get a page each."""
    yield "-".join(path) or "kb", parser
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            for name, child in action.choices.items():
                yield from pages(child, (*path, name))


def main():
    out = []
    for name, parser in pages(cli.build_parser()):
        # the heading Python 3.10 and later use, whichever Python runs this
        text = parser.format_help().replace("\noptional arguments:\n", "\noptions:\n")
        out.append(f"=== {name}\n{text}")
    with open(os.path.join(ROOT, "src", "help.txt"), "w", encoding="utf-8") as f:
        f.write("".join(out))


if __name__ == "__main__":
    main()
