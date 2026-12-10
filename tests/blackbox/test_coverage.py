"""Every command kb lists is either exercised here or named as still to do."""
import glob
import os
import re
import unittest

from .harness import KbTestCase

# Shrinks to nothing before spec 0004's T2 is done.
NOT_YET_COVERED = {
    "sync", "push", "todo", "remind", "bd", "secrets", "config", "setup", "web", "service",
    "sync-service", "doctor", "health", "update",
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
        covered = set(re.findall(r'(?:ok|json|fails|kb|run_in)\(\s*"([a-z-]+)"', source))
        covered |= {"new"} if "self.new(" in source else set()
        self.assertEqual(commands - covered - {"help"}, NOT_YET_COVERED - covered)
        self.assertEqual(covered & NOT_YET_COVERED, set(), "take these off NOT_YET_COVERED")


if __name__ == "__main__":
    unittest.main()
