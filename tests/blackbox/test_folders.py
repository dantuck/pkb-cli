"""folders: documentation elsewhere on the machine, listed, searched and shown in place."""
import json
import os
import unittest

from .harness import KbTestCase


class FolderCase(KbTestCase):
    def setUp(self):
        super().setUp()
        self.site = os.path.join(self.tmp, "code", "My Site")
        self.page("docs/how-to/deploy.md", "# Deploy `it` [now](x)\n\nzephyr ships\n")
        self.page("docs/reference/ports.md", "```\n# not a title\n```\nzephyr port 4173\n")
        self.page("docs/_sidebar.md", "zephyr menu\n")
        self.page("docs/.hidden/secret.md", "zephyr secret\n")
        self.page("README.md", "zephyr readme, outside docs/\n")

    def page(self, rel, text, base=None):
        path = os.path.join(base or self.site, rel)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(text)
        return path

    def config(self):
        with open(os.path.join(self.home, ".config", "kb", "config.json"), encoding="utf-8") as f:
            return json.load(f)


class ListTest(FolderCase):
    def test_add_list_pages_rm(self):
        self.assertEqual(self.ok("folders", "list"), "no folders added -- try `kb folders scan <dir>`\n")
        self.assertEqual(self.json("folders", "add", self.site), {"name": "my-site", "path": self.site, "pages": 2})
        self.assertEqual(self.config(), {"folders": [{"name": "my-site", "path": self.site}], "folders_ignored": []})
        self.assertEqual(self.ok("folders", "list"), f"{'my-site':<20} {2:>4} pages  {self.site}\n")
        self.assertEqual(self.json("folders", "list"),
                         [{"name": "my-site", "path": self.site, "pages": 2, "missing": False}])
        listed = self.json("folders", "pages", "my-site")
        self.assertEqual(listed["pages"][0], {
            "id": "my-site:how-to/deploy", "project": "my-site", "path": "how-to/deploy.md", "area": "how-to",
            "type": "how-to", "title": "Deploy it now", "file": os.path.join(self.site, "docs/how-to/deploy.md")})
        self.assertEqual(self.ok("folders", "pages", "my-site"),
                         f"{'my-site:how-to/deploy':<44} Deploy it now\n{'my-site:reference/ports':<44} ports\n")
        self.assertEqual(self.ok("folders", "rm", "my-site"), "removed 'my-site' (its files are untouched)\n")
        self.assertEqual(self.config()["folders"], [])

    def test_refusals(self):
        self.ok("folders", "add", self.site, "--name", "site")
        self.assertEqual(self.fails("folders", "add", self.site), "already added as 'site'")
        self.assertIn("a folder named 'site' already exists", self.fails("folders", "add", self.project,
                                                                        "--name", "site"))
        self.assertIn("not a usable name", self.fails("folders", "add", self.project, "--name", "a b"))
        self.assertIn("is too broad", self.fails("folders", "add", self.home))
        self.assertTrue(self.fails("folders", "add", "/nope/nothing").startswith("not a directory: "))
        self.assertEqual(self.fails("folders", "rm", "nope"), "no folder named 'nope'")
        self.assertEqual(self.fails("folders", "pages", "nope"), "no folder named 'nope'")

    def test_scan_ignore_unignore(self):
        code = os.path.join(self.tmp, "code")
        found = self.json("folders", "scan", code)
        self.assertEqual(found, {"directory": code, "ignored": [], "found": [
            {"name": "my-site", "path": self.site, "pages": 2, "types": ["how-to", "reference"], "added": False}]})
        self.assertEqual(self.ok("folders", "scan", code),
                         f"{'':<5}  {'my-site':<20} {2:>4} pages  {self.site}\n"
                         "\nadd one with `kb folders add <path> [--name NAME]`, or all with `--add`;"
                         "\nleave one out of future scans with `kb folders ignore <path>`\n")
        self.assertTrue(self.json("folders", "scan", code, "--add")["found"][0]["new"])
        self.assertEqual(self.json("folders", "ignore", "my-site"), {"ignored": self.site, "removed": "my-site"})
        self.assertEqual(self.ok("folders", "ignore"), self.site + "\n")
        self.assertEqual(self.json("folders", "scan", code)["ignored"], [self.site])
        self.assertEqual(self.json("folders", "unignore", self.site), {"unignored": self.site})
        self.assertEqual(self.fails("folders", "unignore", self.site), f"not ignored: {self.site}")


class ReadTest(FolderCase):
    def setUp(self):
        super().setUp()
        self.ok("folders", "add", self.site, "--name", "site")

    def test_show(self):
        self.assertEqual(self.ok("show", "site:how-to/deploy"), "# Deploy `it` [now](x)\n\nzephyr ships\n")
        self.assertEqual(self.json("show", "site:how-to/deploy.md"), {
            "id": "site:how-to/deploy", "project": "site", "path": os.path.join(self.site, "docs/how-to/deploy.md"),
            "title": "Deploy it now", "type": "how-to", "body": "# Deploy `it` [now](x)\n\nzephyr ships\n"})
        self.page("outside.md", "no", base=os.path.dirname(self.site))
        for rel in ("../../outside", ".hidden/secret", "nope"):
            self.assertIn("no page", self.fails("show", f"site:{rel}"))

    def test_search_one_project(self):
        rows = self.json("search", "zeph", "--project", "site")
        self.assertEqual(sorted(r["id"] for r in rows), ["site:how-to/deploy", "site:reference/ports"])
        row = next(r for r in rows if r["id"] == "site:how-to/deploy")
        self.assertEqual(row, {"id": "site:how-to/deploy", "title": "Deploy it now", "type": "how-to",
                               "path": os.path.join(self.site, "docs/how-to/deploy.md"),
                               "excerpt": "zephyr ships", "project": "site"})
        self.assertEqual([r["id"] for r in self.json("search", "zeph", "--project", "site", "--type", "reference")],
                         ["site:reference/ports"])
        self.assertIn("no folder named 'x'", self.fails("search", "zeph", "--project", "x"))
        self.assertIn("no tags", self.fails("search", "zeph", "--project", "site", "--tag", "a"))

    def test_notes_and_pages_take_turns(self):
        note = self.new("how-to", "Note", "--body", "zephyr in a note")
        os.remove(os.path.join(self.root, ".pkb", "fts.db"))
        result = self.kb("search", "zephyr", "--json")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("showing added folders' pages only", result.stderr)
        self.ok("index")
        ids = [r["id"] for r in self.json("search", "zephyr")]
        self.assertEqual((ids[0], len(ids)), (note["id"], 3))
        self.assertTrue(all(i.startswith("site:") for i in ids[1:]))
        # pages have no tags
        self.assertEqual(self.json("search", "zephyr", "--tag", "nope"), [])


if __name__ == "__main__":
    unittest.main()
