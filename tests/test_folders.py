"""`kb folders`: reading and searching markdown in directories outside the data repo."""
import json
import os
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest import mock

from pkb_cli import folders
from pkb_cli import pkb_common as pc
from pkb_cli import remind_push

REPO = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


class FoldersTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = os.path.realpath(tmp.name)
        self.project = os.path.join(self.tmp, "code", "widget")
        env = mock.patch.dict(os.environ, {"KB_CONFIG_DIR": os.path.join(self.tmp, "cfg"), "EDITOR": ""})
        env.start()
        self.addCleanup(env.stop)
        docs = os.path.join(self.project, "docs")
        write(os.path.join(docs, "README.md"), "# Widget docs\n")
        write(os.path.join(docs, "how-to", "deploy.md"), "```\n# not this\n```\n# Deploy `widget`\n\nShip the zebra.\n")
        write(os.path.join(docs, "how-to-guides", "rollback.md"), "no heading, zebra\n")
        write(os.path.join(docs, "plans", "later.md"), "# Later\n")
        write(os.path.join(docs, "_sidebar.md"), "- menu zebra\n")
        write(os.path.join(docs, ".private", "key.md"), "# zebra secret\n")
        write(os.path.join(docs, "node_modules", "dep.md"), "# zebra dependency\n")
        write(os.path.join(docs, "img", "shot.png"), "png")
        write(os.path.join(self.project, "README.md"), "# Widget\n")
        write(os.path.join(self.tmp, "outside.md"), "# zebra outside\n")
        os.symlink(os.path.join(self.tmp, "outside.md"), os.path.join(docs, "how-to", "escape.md"))

    def add(self):
        self.assertNotIn("error", folders.add_folder(self.project))

    def test_add_list_remove(self):
        self.assertEqual(folders.add_folder(self.project), {"name": "widget", "path": self.project, "pages": 4})
        self.assertIn("already added", folders.add_folder(self.project)["error"])
        other = os.path.join(self.tmp, "other")
        os.makedirs(other)
        self.assertIn("already exists", folders.add_folder(other, "widget")["error"])
        self.assertIn("usable name", folders.add_folder(other, "a:b")["error"])
        self.assertEqual(folders.remove_folder("widget"), {"removed": "widget"})
        self.assertIn("error", folders.remove_folder("widget"))
        self.assertTrue(os.path.exists(os.path.join(self.project, "docs", "README.md")))

    def test_refuses_the_home_directory_and_anything_above_it(self):
        with mock.patch.dict(os.environ, {"HOME": os.path.join(self.tmp, "code")}):
            for path in (os.path.join(self.tmp, "code"), self.tmp, "/"):
                self.assertIn("too broad", folders.add_folder(path)["error"], path)

    def test_default_names_skip_generic_directory_names(self):
        self.assertEqual(folders.default_name("/x/example.com/www"), "example.com")
        self.assertEqual(folders.default_name("/x/example.com/www.example.com"), "example.com")
        self.assertEqual(folders.default_name("/x/My Notes"), "my-notes")

    def test_pages_have_types_and_titles_and_skip_what_is_not_documentation(self):
        self.add()
        pages = {p["path"]: p for p in folders.folder_pages("widget")["pages"]}
        self.assertEqual(sorted(pages), ["README.md", "how-to-guides/rollback.md", "how-to/deploy.md", "plans/later.md"])
        self.assertEqual((pages["how-to/deploy.md"]["title"], pages["how-to/deploy.md"]["type"]),
                         ("Deploy widget", "how-to"))
        self.assertEqual((pages["how-to-guides/rollback.md"]["title"], pages["how-to-guides/rollback.md"]["type"]),
                         ("rollback", "how-to"))
        self.assertIsNone(pages["plans/later.md"]["type"])

    def test_a_folder_without_docs_is_read_from_its_top(self):
        notes = os.path.join(self.tmp, "notes")
        write(os.path.join(notes, "idea.md"), "# Idea\n")
        folders.add_folder(notes)
        self.assertEqual([p["id"] for p in folders.folder_pages("notes")["pages"]], ["notes:idea"])

    def test_get_page_stays_inside_the_folder(self):
        self.add()
        self.assertEqual(folders.get_page("widget", "how-to/deploy")["title"], "Deploy widget")
        # the project's own README, linked to from its docs, is fine
        self.assertEqual(folders.get_page("widget", "../README.md")["title"], "Widget")
        for rel in ("../../../outside.md", "how-to/escape.md", ".private/key.md", "node_modules/dep.md",
                    os.path.join(self.tmp, "outside.md"), "img/shot.png", "how-to/a\0b", ""):
            self.assertIn("error", folders.get_page("widget", rel), repr(rel))
        self.assertIn("error", folders.get_page("nope", "README.md"))

    def test_media_path_serves_only_images_and_video_inside_the_folder(self):
        self.add()
        self.assertTrue(folders.media_path("widget", "img/shot.png").endswith("shot.png"))
        self.assertIsNone(folders.media_path("widget", "README.md"))
        self.assertIsNone(folders.media_path("widget", "../../../outside.png"))

    def test_search(self):
        self.add()
        found = [p["id"] for p in folders.search("zebr")]
        self.assertEqual(sorted(found), ["widget:how-to-guides/rollback", "widget:how-to/deploy"])
        self.assertEqual([p["id"] for p in folders.search("deploy zebra")], ["widget:how-to/deploy"])
        self.assertEqual(folders.search("zebra", entry_type="reference"), [])
        self.assertEqual(folders.search("zebra", project_name="nope"), [])
        self.assertEqual(folders.search('"'), [])

    def test_scan_finds_projects_with_docs(self):
        os.makedirs(os.path.join(self.tmp, "code", "empty", "docs"))
        found = folders.scan(os.path.join(self.tmp, "code"))["found"]
        self.assertEqual([(f["name"], f["pages"], f["added"]) for f in found], [("widget", 4, False)])
        self.add()
        self.assertTrue(folders.scan(os.path.join(self.tmp, "code"))["found"][0]["added"])

    def test_ignored_folders_stay_out_of_scans_until_added_or_unignored(self):
        code = os.path.join(self.tmp, "code")
        self.add()
        self.assertEqual(folders.ignore_folder("widget"), {"ignored": self.project, "removed": "widget"})
        self.assertEqual(folders.list_folders(), [])
        scanned = folders.scan(code)
        self.assertEqual((scanned["found"], scanned["ignored"]), ([], [self.project]))
        self.assertEqual(folders.unignore_folder(self.project), {"unignored": self.project})
        self.assertIn("not ignored", folders.unignore_folder(self.project)["error"])
        self.assertEqual(len(folders.scan(code)["found"]), 1)
        # a parent covers everything under it, and adding by hand overrides an ignore
        self.assertEqual(folders.ignore_folder(code), {"ignored": code, "removed": None})
        self.assertEqual(folders.scan(code)["found"], [])
        folders.ignore_folder(self.project)
        self.add()
        self.assertEqual(folders.list_ignored(), [code])
        self.assertIn("error", folders.ignore_folder("nope"))

    def test_scan_add_marks_only_what_it_just_added_as_new(self):
        code = os.path.join(self.tmp, "code")
        write(os.path.join(code, "gadget", "docs", "a.md"), "# A\n")
        self.add()
        lines = self.kb("folders", "scan", code, "--add").stdout.splitlines()
        self.assertEqual([line.split()[:2] for line in lines], [["new", "gadget"], ["added", "widget"]])
        again = json.loads(self.kb("folders", "scan", code, "--add", "--json").stdout)
        self.assertEqual([f["new"] for f in again["found"]], [False, False])
        self.assertIn("removed 'gadget'", self.kb("folders", "ignore", "gadget").stdout)
        self.assertIn("gadget", self.kb("folders", "ignore").stdout)
        self.assertIn("skipped 1 ignored", self.kb("folders", "scan", code, "--add").stdout)
        self.assertEqual(self.kb("folders", "unignore", os.path.join(code, "gadget")).returncode, 0)
        self.assertEqual(self.kb("folders", "ignore", "nope").returncode, 1)

    def test_opener_uses_only_editors_that_open_a_window(self):
        with mock.patch.object(folders.sys, "platform", "darwin"), \
                mock.patch.object(folders.shutil, "which", lambda name: f"/bin/{name}"):
            with mock.patch.dict(os.environ, {"EDITOR": "/tmp/elsewhere/code --wait --extra"}):
                self.assertEqual(folders.opener_argv("/p.md"), ["/bin/code", "/p.md"])
            for editor in ("vim", "sh -c boom", ""):
                with mock.patch.dict(os.environ, {"EDITOR": editor}):
                    self.assertEqual(folders.opener_argv("/p.md"), ["open", "-t", "/p.md"], editor)

    def test_every_preference_writer_waits_for_the_config_lock(self):
        other = os.path.join(self.tmp, "other")
        os.makedirs(other)
        writers = {
            "add": lambda: folders.add_folder(self.project),
            "remove": lambda: folders.remove_folder("widget"),
            "ignore": lambda: folders.ignore_folder(other),
            "unignore": lambda: folders.unignore_folder(other),
            "editor": lambda: pc.set_editor("vim"),
            "decline push": remind_push.decline_offer,
            "save push": lambda: remind_push.save_config("https://x.test", "t"),
            "disable push": remind_push.disable,
        }
        for label, change in writers.items():
            with self.subTest(label):
                thread = threading.Thread(target=change, daemon=True)
                with pc.kb_config_lock():
                    thread.start()
                    thread.join(0.1)
                    self.assertTrue(thread.is_alive())
                thread.join(5)
                self.assertFalse(thread.is_alive())

    def kb(self, *args):
        env = {**os.environ, "PYTHONPATH": REPO}
        return subprocess.run([sys.executable, "-m", "pkb_cli", *args], cwd=self.tmp, env=env,
                              capture_output=True, text=True)

    def test_command_line(self):
        self.assertEqual(self.kb("folders", "add", self.project).returncode, 0)
        self.assertIn("widget", self.kb("folders", "list").stdout)
        found = json.loads(self.kb("search", "deploy", "--project", "widget", "--json").stdout)
        self.assertEqual([(r["id"], r["project"], r["type"]) for r in found],
                         [("widget:how-to/deploy", "widget", "how-to")])
        self.assertIn("Ship the zebra.", self.kb("show", "widget:how-to/deploy").stdout)
        self.assertEqual(json.loads(self.kb("show", "widget:README", "--json").stdout)["title"], "Widget docs")
        self.assertEqual(self.kb("show", "widget:nope").returncode, 1)
        listed = json.loads(self.kb("folders", "pages", "--json", "--", "widget").stdout)
        self.assertEqual([p["id"] for p in listed["pages"]][:2], ["widget:README", "widget:how-to/deploy"])
        self.assertIn("Deploy widget", self.kb("folders", "pages", "widget").stdout)
        self.assertEqual(self.kb("folders", "pages", "nope").returncode, 1)
        self.assertEqual(self.kb("search", "x", "--project", "nope").returncode, 1)
        self.assertEqual(self.kb("search", "x", "--project", "widget", "--tag", "t").returncode, 1)


if __name__ == "__main__":
    unittest.main()
