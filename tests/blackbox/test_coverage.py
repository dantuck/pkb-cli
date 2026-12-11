"""Every command kb lists is exercised here, or named as exempt with the reason."""
import glob
import os
import re
import unittest

from .harness import KbTestCase

# Commands whose behaviour is meant to change, so there is nothing to compare against.
EXEMPT = {
    "update": "the binary updates itself (R8), so there is nothing to compare: see test_update",
}


class CoverageTest(KbTestCase):
    def test_every_command_is_covered_or_listed(self):
        commands = set(re.findall(r"^    ([a-z][a-z-]*)", self.ok("help"), re.M))
        self.assertIn("search", commands)
        here = os.path.dirname(os.path.abspath(__file__))
        source = ""
        for path in glob.glob(os.path.join(here, "test_*.py")):
            if not path.endswith("test_coverage.py"):
                with open(path, encoding="utf-8") as f:
                    source += f.read()
        covered = set(re.findall(r'(?:ok|json|fails|kb|run_in|check_service)\(\s*"([a-z-]+)"', source))
        covered |= set(re.findall(r'kb_argv\(\), "([a-z-]+)"', source))  # long-running ones
        covered |= {"new"} if "self.new(" in source else set()
        self.assertEqual(commands - covered - {"help"} - set(EXEMPT), set(), "commands with no black-box test")


if __name__ == "__main__":
    unittest.main()
