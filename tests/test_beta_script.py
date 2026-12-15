"""scripts/beta.py picks the next beta's version and puts it into a build (spec 0006, T4)."""
import os
import subprocess
import sys
import tempfile
import unittest

SCRIPT = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "scripts", "beta.py")

PYPROJECT = '''[build-system]
requires = ["setuptools"]

[project]
name = "pkb-cli"
version = "0.29.2"
description = "version = \\"9.9.9\\" in words"

[tool.ruff]
target-version = "py39"
'''


def run(*args, stdin=""):
    return subprocess.run([sys.executable, SCRIPT, *args], input=stdin, capture_output=True, text=True, timeout=30)


class NextBetaTest(unittest.TestCase):
    def next(self, base, *tags):
        return run("next", base, stdin="\n".join(tags) + "\n")

    def test_the_first_beta_of_a_version(self):
        done = self.next("0.30.0", "v0.29.2", "v0.29.1")
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "0.30.0-beta.1\n", ""))

    def test_no_tags_at_all(self):
        self.assertEqual(run("next", "1.0.0", stdin="").stdout, "1.0.0-beta.1\n")

    def test_the_next_number_after_the_last_beta_and_numbers_compare_as_numbers(self):
        self.assertEqual(self.next("0.30.0", "v0.29.2", "v0.30.0-beta.1", "v0.30.0-beta.2").stdout, "0.30.0-beta.3\n")
        self.assertEqual(self.next("0.30.0", "v0.30.0-beta.9", "v0.30.0-beta.10").stdout, "0.30.0-beta.11\n")

    def test_betas_of_other_versions_do_not_count(self):
        done = self.next("0.31.0", "v0.30.0-beta.4", "v0.31.0-rc.1", "v0.31.0-beta.1x", "notes", "v0.29.2")
        self.assertEqual(done.stdout, "0.31.0-beta.1\n")

    def test_a_version_already_released_is_refused(self):
        # its betas would sort before it, so nobody on stable would ever be offered them
        for tags in (("v0.30.0",), ("v0.30.0", "v0.30.0-beta.1"), ("v0.31.0",), ("v1.0.0", "v0.30.0-beta.1")):
            done = self.next("0.30.0", *tags)
            self.assertEqual((done.returncode, done.stdout), (1, ""), tags)
            self.assertIn("is not newer than the stable release", done.stderr)

    def test_a_beta_of_a_version_after_the_last_stable_one_is_fine(self):
        self.assertEqual(self.next("0.30.1", "v0.30.0", "v0.30.0-beta.2").stdout, "0.30.1-beta.1\n")

    def test_what_is_not_a_base_version_is_refused(self):
        for base in ("0.30", "v0.30.0", "0.30.0-beta.1", "", "0.30.0.1", "latest"):
            done = self.next(base, "v0.29.2")
            self.assertEqual((done.returncode, done.stdout), (1, ""), base)
            self.assertIn("base version must look like 1.2.3", done.stderr)


class StampTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(folder))
        self.path = os.path.join(folder, "pyproject.toml")
        with open(self.path, "w", encoding="utf-8") as f:
            f.write(PYPROJECT)

    def read(self):
        with open(self.path, encoding="utf-8") as f:
            return f.read()

    def test_only_the_version_line_changes(self):
        done = run("stamp", "0.30.0-beta.2", self.path)
        self.assertEqual((done.returncode, done.stdout, done.stderr), (0, "", ""))
        self.assertEqual(self.read(), PYPROJECT.replace('version = "0.29.2"', 'version = "0.30.0-beta.2"'))

    def test_a_version_that_is_not_a_release_or_a_beta_is_refused(self):
        for version in ("0.30.0-rc.1", "v0.30.0-beta.1", "0.30", "0.30.0-beta", "0.30.0-beta.1; rm -rf", ""):
            done = run("stamp", version, self.path)
            self.assertEqual(done.returncode, 1, version)
            self.assertIn("must look like", done.stderr)
        self.assertEqual(self.read(), PYPROJECT)

    def test_a_file_with_no_version_is_refused_and_left_alone(self):
        with open(self.path, "w", encoding="utf-8") as f:
            f.write("[project]\nname = 'x'\n")
        done = run("stamp", "0.30.0-beta.1", self.path)
        self.assertEqual(done.returncode, 1)
        self.assertIn("no version", done.stderr)
        self.assertEqual(self.read(), "[project]\nname = 'x'\n")

    def test_a_missing_file(self):
        done = run("stamp", "0.30.0-beta.1", self.path + ".nope")
        self.assertEqual(done.returncode, 1)
        self.assertIn("can't read", done.stderr)


if __name__ == "__main__":
    unittest.main()
