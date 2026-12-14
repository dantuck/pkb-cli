#!/usr/bin/env python3
"""Write what the Rust kb takes from the Python kb's argument parser: src/help.txt, the help pages,
and src/args.json, the arguments each command accepts. Run after changing a command."""
import argparse
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
os.environ["COLUMNS"] = "80"

from pkb_cli import cli  # noqa: E402


# Where the binary differs: it has meaning search and the picker built in. Each must still match
# something, so that a reworded page cannot slip past.
RUST_WORDING = [
    ("when the optional `semantic` extra is installed", "when the search model is available"),
    ("(needs the `semantic` extra)", "(needs the search model)"),
    ("if fzf is installed and you're in a real terminal", "in a real terminal"),
    ("when fzf is installed and you're in a real terminal", "in a real terminal"),
    ("an fzf picker", "a picker"),
    ("fzf + a terminal make", "a terminal would make"),
    ("rg, fzf, sops", "rg, sops"),
]


def pages(parser, path=()):
    """(name, parser) for the parser and every command under it; aliases get a page each."""
    yield "-".join(path) or "kb", parser
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            for name, child in action.choices.items():
                yield from pages(child, (*path, name))


def arguments(parser):
    """The command's arguments, as src/argcheck.rs reads them."""
    groups = {id(a): n for n, group in enumerate(parser._mutually_exclusive_groups) for a in group._group_actions}
    options, positionals, sub = [], [], None
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            name = action.metavar if isinstance(action.metavar, str) else action.dest
            sub = {"name": name, "required": action.required, "choices": list(action.choices)}
        elif not isinstance(action, (argparse._HelpAction, argparse._VersionAction)):
            entry = {"int": action.type is int, "float": action.type is float, "choices": list(action.choices) if action.choices else None,
                     "required": action.required}
            if action.option_strings:
                value = {0: "none", "?": "maybe", None: "one"}[action.nargs]
                options.append({**entry, "flags": action.option_strings, "value": value, "group": groups.get(id(action))})
            else:
                name = action.metavar if isinstance(action.metavar, str) else action.dest
                positionals.append({**entry, "name": name, "nargs": action.nargs})
    return {"options": options, "positionals": positionals, "sub": sub}


def main():
    out, takes = [], {}
    for name, parser in pages(cli.build_parser()):
        takes[name] = arguments(parser)
        # the heading Python 3.10 and later use, whichever Python runs this
        text = parser.format_help().replace("\noptional arguments:\n", "\noptions:\n")
        out.append(f"=== {name}\n{text}")
    text = "".join(out)
    for python, rust in RUST_WORDING:
        if python not in text:
            sys.exit(f"no help page says {python!r} any more -- update RUST_WORDING")
        text = text.replace(python, rust)
    with open(os.path.join(ROOT, "src", "help.txt"), "w", encoding="utf-8") as f:
        f.write(text)
    with open(os.path.join(ROOT, "src", "args.json"), "w", encoding="utf-8") as f:
        json.dump(takes, f, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main()
