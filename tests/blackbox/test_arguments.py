"""What kb says to arguments it can't take, and the shorter ways of writing ones it can."""
import unittest

from .harness import KbTestCase

KINDS = "(choose from 'tutorial', 'how-to', 'reference', 'explanation')"


class RejectedTest(KbTestCase):
    def rejects(self, args, error, command=None):
        result = self.kb(*args)
        who = "kb" if command == "" else f"kb {command or args[0]}"
        # Python releases differ on whether the choices in a message are quoted
        said = [line.split("(choose from ")[0] + line.partition("(choose from ")[2].replace("'", "")
                for line in (result.stderr.splitlines()[-1], f"{who}: error: {error}")]
        # the lists are unquoted by now, so the binary's extra choice reads `, inbox)`
        said[0] = said[0].replace(", inbox)", ")").replace(", note)", ")")
        self.assertEqual((result.returncode, result.stdout, said[0]), (2, "", said[1]), result.stderr)
        self.assertTrue(result.stderr.startswith(f"usage: {who} "), result.stderr)

    def test_something_missing(self):
        self.rejects(["new"], "the following arguments are required: type, title")
        self.rejects(["show"], "the following arguments are required: id")
        self.rejects(["edit", "x"], "the following arguments are required: --body")
        self.rejects(["new", "how-to", "t", "--tags"], "argument --tags: expected one argument")
        self.rejects(["search", "q", "--type", "--all"], "argument --type: expected one argument")
        self.rejects(["spec", "new"], "the following arguments are required: title", "spec new")

    def test_something_wrong(self):
        self.rejects(["new", "note", "t"], f"argument type: invalid choice: 'note' {KINDS}")
        self.rejects(["mv", "x", "--type=note"], f"argument --type: invalid choice: 'note' {KINDS}")
        self.rejects(["recent", "--limit", "ten"], "argument --limit: invalid int value: 'ten'")
        self.rejects(["search", "q", "--keyword", "--semantic"],
                     "argument --semantic: not allowed with argument --keyword")
        self.rejects(["sync", "nope"], "argument source: invalid choice: 'nope' "
                                       "(choose from 'beads', 'github', 'gitlab', 'memos', 'all')")
        self.rejects(["rm", "x", "--force=yes"], "argument --force: ignored explicit argument 'yes'")
        self.rejects(["search", "q", "--p", "x"], "ambiguous option: --p could match --project, --plain")

    def test_something_extra(self):
        for args, extra in ((["tags", "now"], "now"), (["recent", "--bogus"], "--bogus"),
                            (["show", "a", "b", "c"], "b c"), (["sync", "--json"], "--json")):
            self.rejects(args, f"unrecognized arguments: {extra}", "")


class AcceptedTest(KbTestCase):
    def test_shorter_spellings(self):
        self.ok("new", "how-to", "A title", "--tag=ops", "--bo", "- a list item")
        self.ok("index")
        [entry] = self.json("recent", "--lim=1")
        self.assertEqual(entry["title"], "A title")
        shown = self.json("show", entry["id"])
        self.assertEqual(shown["frontmatter"]["tags"], ["ops"])
        self.assertIn("- a list item", shown["body"])
        self.ok("journal", "-mstuck together")
        self.assertIn("stuck together", self.ok("journal", "--json"))
        self.ok("edit", entry["id"], "--body=--not a flag")
        self.assertEqual(self.json("show", entry["id"])["body"].strip(), "--not a flag")


if __name__ == "__main__":
    unittest.main()
