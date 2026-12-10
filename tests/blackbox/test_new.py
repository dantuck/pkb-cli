"""new: what lands on disk, and what is committed."""
import os
import re
import unittest

from .harness import KbTestCase


class NewTest(KbTestCase):
    def test_the_file_is_written_exactly(self):
        entry = self.json("new", "how-to", "Rotate: the keys!", "--tags", " ops, vault ,ops,", "--body",
                          "  use the vault\n\n")
        name = f"{entry['id']}-rotate-the-keys.md"
        self.assertEqual(entry, {"id": entry["id"], "path": os.path.join(self.root, "how-to", name),
                                 "type": "how-to", "title": "Rotate: the keys!"})
        stamp = r'"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{6}\+00:00"'
        self.assertRegex(self.read(entry["path"]), re.compile(
            rf'\A---\nid: {entry["id"]}\ncreated: {stamp}\nupdated: {stamp}\ntype: how-to\n'
            r'extension: null\nsource: manual\nsource_id: null\ntags: \[ops, vault\]\nlinks: \[\]\n'
            r'title: "Rotate: the keys!"\n---\n\n# Rotate: the keys!\n\nuse the vault\n\Z'))

    def test_without_a_body_or_json(self):
        path = self.ok("new", "reference", "Ports").strip()
        self.assertTrue(path.startswith(os.path.join(self.root, "reference") + os.sep), path)
        self.assertTrue(self.read(path).endswith("---\n\n# Ports\n\n"))

    def test_ids_made_in_the_same_minute_differ(self):
        ids = [self.new(title=f"n{i}")["id"] for i in range(3)]
        self.assertEqual(len(set(ids)), 3, ids)
        self.ok("validate")

    def test_links_must_exist(self):
        first = self.new(title="First")
        second = self.new("how-to", "Second", "--links", first["id"])
        self.assertIn(f"links: [{first['id']}]\n", self.read(second["path"]))
        error = self.fails("new", "how-to", "Third", "--links", "1999-01-01-0000")
        self.assertEqual(error, "unknown link target id(s), not found in this repo: 1999-01-01-0000")

    def test_it_is_committed_and_lock_files_are_not(self):
        self.new(title="Kept")
        self.assertEqual(self.git("log", "--format=%s"), "new how-to: Kept\n")
        self.assertEqual(self.git("status", "--porcelain"), "")

    def test_auto_push_sends_the_commit_upstream(self):
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--quiet", "--bare", remote)
        self.new(title="First")
        self.git("remote", "add", "origin", remote)
        self.git("push", "--quiet", "-u", "origin", "HEAD")
        with open(os.path.join(self.root, ".pkb", "config.yml"), "w", encoding="utf-8") as f:
            f.write("auto_push: true\n")
        self.new(title="Second")
        self.assertEqual(self.git("rev-parse", "HEAD"), self.git("rev-parse", "@{upstream}"))


if __name__ == "__main__":
    unittest.main()
