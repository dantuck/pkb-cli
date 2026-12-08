"""`kb tags` lists every tag in use."""
import contextlib
import io
import json
import os
import tempfile
import unittest
from unittest import mock

from pkb_cli import cli
from pkb_cli import pkb_common as pc


class TagsListTest(unittest.TestCase):
    def _run(self, root, *argv):
        args = cli.build_parser().parse_args(["tags", *argv])
        out = io.StringIO()
        with mock.patch.object(pc, "get_repo_root", return_value=root), contextlib.redirect_stdout(out):
            self.assertEqual(args.func(args), 0)
        return out.getvalue()

    def test_lists_each_tag_once_sorted(self):
        with tempfile.TemporaryDirectory() as root:
            os.makedirs(os.path.join(root, "how-to"))
            for name, tags in (("a", ["nas", "bake"]), ("b", ["bake"])):
                pc.write_entry(os.path.join(root, "how-to", name + ".md"),
                               {"id": name, "title": name, "type": "how-to", "tags": tags}, "text\n")
            self.assertEqual(json.loads(self._run(root, "--json")), ["bake", "nas"])
            self.assertEqual(self._run(root), "bake\nnas\n")

    def test_empty_repo_is_an_empty_list(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertEqual(json.loads(self._run(root, "--json")), [])


if __name__ == "__main__":
    unittest.main()
