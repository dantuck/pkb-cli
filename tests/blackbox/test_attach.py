"""Attach files to entries (spec 0008). The Python kb has no `attach`."""
import datetime
import os
import unittest

from .harness import KbTestCase
from .test_web_read import WebCase

ONLY_THE_BINARY = unittest.skipUnless(os.environ.get("KB_BIN"), "only the binary has attach")


@ONLY_THE_BINARY
class AttachTest(KbTestCase):
    def setUp(self):
        super().setUp()
        self.without_semantic()

    def source(self, name, content="bytes", folder="downloads"):
        path = os.path.join(self.tmp, folder, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8") as f:
            f.write(content)
        return path

    def attach(self, *args):
        return self.json("attach", *args)

    def test_it_copies_links_and_commits(self):
        entry = self.new(title="Target")
        image, notes = self.source("shot.PNG"), self.source("my notes (v2).pdf")
        done = self.attach(entry["id"], image, notes)
        self.assertEqual([file["path"] for file in done["files"]],
                         [f"assets/{entry['id']}/shot.PNG", f"assets/{entry['id']}/my_notes_v2.pdf"])
        self.assertEqual([file["markdown"] for file in done["files"]],
                         [f"![shot.PNG](/assets/{entry['id']}/shot.PNG)",
                          f"[my_notes_v2.pdf](/assets/{entry['id']}/my_notes_v2.pdf)"])
        text = self.read(entry["path"])
        for file in done["files"]:
            self.assertIn(file["markdown"], text)
            self.assertEqual(self.read(file["path"]), "bytes")
        self.assertTrue(os.path.exists(image), "the source is left alone")
        self.assertEqual(self.git("status", "--porcelain"), "")
        self.assertIn(done["files"][0]["path"], self.git("ls-files"))
        self.ok("validate")

    def test_a_second_file_of_the_same_name_does_not_overwrite(self):
        entry = self.new(title="Target")
        self.attach(entry["id"], self.source("a.txt", "one", "x"))
        done = self.attach(entry["id"], self.source("a.txt", "two", "y"))
        self.assertEqual(done["files"][0]["path"], f"assets/{entry['id']}/a-1.txt")
        self.assertEqual(self.read(f"assets/{entry['id']}/a.txt"), "one")

    def test_no_append_leaves_the_entry_alone(self):
        entry = self.new(title="Target")
        before = self.read(entry["path"])
        done = self.attach(entry["id"], self.source("a.txt"), "--no-append")
        self.assertEqual(self.read(entry["path"]), before)
        self.assertEqual(self.read(done["files"][0]["path"]), "bytes")

    def test_today_and_a_date_name_a_journal_entry(self):
        self.attach("today", self.source("a.png"))
        day = datetime.datetime.now(datetime.timezone.utc).date()
        self.assertIn("![a.png](/assets/", self.read(f"journal/{day:%Y/%m}/{day}.md"))
        self.attach("2026-08-30", self.source("b.png"))
        self.assertIn("![b.png](/assets/", self.read("journal/2026/08/2026-08-30.md"))
        self.ok("validate")

    def test_nothing_changes_if_any_file_is_refused(self):
        entry = self.new(title="Target")
        before = self.read(entry["path"])
        big = self.source("big.bin", "x" * (1024 * 1024 + 1))
        with open(os.path.join(self.root, ".pkb", "config.yml"), "w", encoding="utf-8") as f:
            f.write("attach:\n  max_mb: 1\n")
        for bad in (big, os.path.join(self.tmp, "missing"), self.tmp):
            result = self.kb("attach", entry["id"], self.source("ok.txt"), bad)
            self.assertEqual(result.returncode, 1, result.stderr)
        self.assertEqual(self.read(entry["path"]), before)
        self.assertFalse(os.path.exists(os.path.join(self.root, "assets")))
        self.assertIn("1 MB", self.kb("attach", entry["id"], big).stderr)

    def test_an_unknown_entry_is_refused(self):
        self.assertEqual(self.kb("attach", "nope", self.source("a.txt")).returncode, 1)
        self.assertFalse(os.path.exists(os.path.join(self.root, "assets")))

    def test_deleting_the_entry_removes_its_files(self):
        entry = self.new(title="Target")
        self.attach(entry["id"], self.source("a.txt"))
        self.ok("rm", entry["id"])
        self.assertFalse(os.path.exists(os.path.join(self.root, "assets", entry["id"])))

    def test_deleting_keeps_files_another_entry_links_to(self):
        entry, other = self.new(title="Target"), self.new(title="Other")
        done = self.attach(entry["id"], self.source("a.txt"))
        self.ok("edit", other["id"], "--body", done["files"][0]["markdown"])
        self.ok("rm", entry["id"])
        self.assertTrue(os.path.exists(os.path.join(self.root, done["files"][0]["path"])))

    def test_discarding_an_inbox_item_removes_its_files(self):
        item = self.json("new", "inbox", "An idea")
        self.attach(item["id"], self.source("a.txt"))
        self.json("inbox", item["id"], "discard")
        self.assertFalse(os.path.exists(os.path.join(self.root, "assets", item["id"])))


@ONLY_THE_BINARY
class ServeTest(WebCase):
    def test_attachments_are_served_and_cannot_run_scripts(self):
        self.write("assets/1/page.html", "<script>alert(1)</script>")
        self.write("assets/1/shot.png", "png")
        self.write("assets/1/paper.pdf", "pdf")
        self.write("sources/memos/assets/1/drawing.svg", "<svg/>")
        self.serve()
        for path in ("/assets/1/page.html", "/assets/1/shot.png", "/sources/memos/assets/1/drawing.svg"):
            status, headers, _ = self.request(path)
            self.assertEqual(status, 200, path)
            self.assertTrue(headers["content-security-policy"].startswith("sandbox;"), path)
            self.assertEqual(headers["x-content-type-options"], "nosniff", path)
        # a browser will not show a sandboxed PDF
        status, headers, _ = self.request("/assets/1/paper.pdf")
        self.assertEqual((status, "content-security-policy" in headers), (200, False))


if __name__ == "__main__":
    unittest.main()
