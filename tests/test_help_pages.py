import argparse
import os
import unittest

from pkb_cli import cli

PAGES = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "src", "help.txt")


def commands(parser, path=()):
    for action in parser._actions:
        if isinstance(action, argparse._SubParsersAction):
            for name, child in action.choices.items():
                yield "-".join((*path, name))
                yield from commands(child, (*path, name))


class HelpPagesTest(unittest.TestCase):
    def test_the_rust_kb_has_a_page_for_every_command(self):
        with open(PAGES, encoding="utf-8") as f:
            pages = [line[4:] for line in f.read().splitlines() if line.startswith("=== ")]
        self.assertEqual(sorted(pages), sorted(["kb", *commands(cli.build_parser())]),
                         "run scripts/gen-help.py")


if __name__ == "__main__":
    unittest.main()
