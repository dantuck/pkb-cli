"""Listing specs of every added folder, approving only what was read, and capturing an idea."""
import os
import tempfile
import unittest

from pkb_cli import specs
from pkb_cli.project import find_project_root

TASKS = "## Requirements\n\n- R1: works\n  - Accept: yes\n\n## Tasks\n\n- [ ] first\n"


class SpecsAcrossProjectsTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name

    def project(self, name):
        root = os.path.join(self.tmp, name)
        os.makedirs(root)
        return root

    def test_lists_every_folder_and_reports_what_it_cannot_read(self):
        a, b = self.project("a"), self.project("b")
        specs.doc_new(a, "spec", "One")
        specs.doc_new(b, "spec", "Two")
        with open(os.path.join(b, "docs", "specs", "0002-broken.md"), "wb") as f:
            f.write(b"\xff\xfe")
        folders = [{"name": n, "path": os.path.join(self.tmp, n)} for n in ("a", "gone", "b")]
        out = specs.spec_list_all(folders)
        self.assertEqual([(s["project"], s["title"]) for s in out["specs"]], [("a", "One"), ("b", "Two")])
        self.assertEqual([p["project"] for p in out["problems"]], ["gone", "b"])
        self.assertEqual(out["specs"][0]["root"], a)
        self.assertEqual(specs.spec_list_all(folders, status="done")["specs"], [])

    def test_a_folder_inside_a_project_lists_that_projects_specs_once(self):
        root = self.project("a")
        os.makedirs(os.path.join(root, ".git"))
        site = self.project(os.path.join("a", "site"))
        specs.doc_new(root, "spec", "One")
        folders = [{"name": "site", "path": site}, {"name": "a", "path": root}]
        out = specs.spec_list_all(folders, project_root=find_project_root)
        self.assertEqual([(s["project"], s["root"]) for s in out["specs"]], [("site", root)])

    def test_date_named_documents_are_not_specs(self):
        root = self.project("a")
        os.makedirs(os.path.join(root, "docs", "specs"))
        with open(os.path.join(root, "docs", "specs", "2026-04-30-onboarding-design.md"), "w", encoding="utf-8") as f:
            f.write("# A design\n")
        out = specs.spec_list_all([{"name": "a", "path": root}])
        self.assertEqual((out["specs"], out["problems"]), ([], []))
        self.assertEqual(specs.doc_new(root, "spec", "First")["id"], "0001")

    def test_approval_is_refused_once_the_file_has_changed(self):
        root = self.project("a")
        path = os.path.join(root, specs.doc_new(root, "spec", "One")["path"])
        with open(path, "a", encoding="utf-8") as f:
            f.write("\n" + TASKS)
        seen = specs.doc_show(root, "spec", "1")["sha256"]
        with open(path, "a", encoding="utf-8") as f:
            f.write("changed\n")
        out = specs.doc_set_status(root, "spec", "1", "approved", expect_sha256=seen)
        self.assertIn("changed since", out["error"])
        self.assertEqual(specs.doc_show(root, "spec", "1")["status"], "draft")

    def test_the_hash_that_was_read_is_accepted(self):
        root = self.project("a")
        path = os.path.join(root, specs.doc_new(root, "spec", "One", problem="Slow.")["path"])
        with open(path, encoding="utf-8") as f:
            text = f.read()
        with open(path, "w", encoding="utf-8") as f:
            f.write(text.replace("- R1:\n  - Accept:", "- R1: works\n  - Accept: yes").replace("- [ ]\n", "- [ ] first\n"))
        seen = specs.doc_show(root, "spec", "1")["sha256"]
        out = specs.doc_set_status(root, "spec", "1", "approved", expect_sha256=seen)
        self.assertEqual(out.get("status"), "approved", out)

    def test_problem_text_replaces_the_prompt_and_cannot_add_sections(self):
        root = self.project("a")
        specs.doc_new(root, "spec", "One", problem="It is slow.\n## Tasks\n- [ ] sneaky")
        content = specs.doc_show(root, "spec", "1")["content"]
        self.assertNotIn("What is wrong or missing", content)
        self.assertIn("It is slow.\n\\## Tasks", content)
        self.assertEqual(content.count("\n## Tasks\n"), 1)


if __name__ == "__main__":
    unittest.main()
