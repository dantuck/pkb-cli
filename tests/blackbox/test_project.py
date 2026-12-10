"""spec, adr, docs, agents, project, folders -- the commands that work on a project directory."""
import os
import unittest

from .harness import KbTestCase


class ProjectTest(KbTestCase):
    def run_in(self, *args):
        return self.ok(*args, cwd=self.project)

    def test_spec_lifecycle(self):
        spec = self.json("spec", "new", "Add login", "--problem", "no way in", cwd=self.project)
        self.assertEqual((spec["id"], spec["status"]), ("0001", "draft"))
        text = self.read(spec["path"], root=self.project)
        self.assertIn("no way in", text)
        refused = self.kb("spec", "status", "0001", "approved", cwd=self.project)
        self.assertNotEqual(refused.returncode, 0, "an unfinished spec must not be approvable")
        self.run_in("spec", "status", "0001", "approved", "--force")
        listed = self.json("spec", "list", cwd=self.project)
        self.assertEqual([(s["id"], s["status"]) for s in listed], [("0001", "approved")])
        with open(os.path.join(self.project, spec["path"]), "a", encoding="utf-8") as f:
            f.write("\n## Tasks\n\n- [ ] first thing\n")
        self.assertIn("Add login", self.run_in("spec", "resume"))

    def test_adr_new_and_list(self):
        adr = self.json("adr", "new", "Use a vault", cwd=self.project)
        self.assertEqual((adr["id"], adr["status"]), ("0001", "proposed"))
        self.assertTrue(adr["path"].startswith("docs/decisions/0001-"))
        self.assertIn("Use a vault", self.run_in("adr", "list"))

    def test_docs_new_search_and_check(self):
        self.run_in("docs", "new", "how-to", "Rotate keys")
        self.assertTrue(os.path.exists(os.path.join(self.project, "docs", "how-to", "rotate-keys.md")))
        self.assertIn("rotate-keys.md", self.run_in("docs", "search", "rotate"))
        self.assertIn("rotate-keys.md", self.run_in("docs", "check"))  # not linked from any index

    def test_project_init_and_status(self):
        self.run_in("project", "init")
        for d in ("tutorials", "how-to", "reference", "explanation"):
            self.assertTrue(os.path.isdir(os.path.join(self.project, "docs", d)), d)
        self.run_in("project", "status")

    def test_agents_init_creates_both_files(self):
        self.run_in("agents", "init")
        self.assertIn("kb spec resume", self.read("AGENTS.md", root=self.project))
        self.assertIn("@AGENTS.md", self.read("CLAUDE.md", root=self.project))

    def test_folders_add_list_search_and_remove(self):
        self.run_in("docs", "new", "how-to", "Deploy it")
        self.ok("folders", "add", self.project)
        self.assertIn("my-app", self.ok("folders", "list", "--json"))
        self.assertIn("deploy-it", self.ok("folders", "pages", "my-app", "--json"))
        self.assertIn("Deploy it", self.ok("show", "my-app:how-to/deploy-it"))
        self.ok("folders", "rm", "my-app")
        self.assertNotIn("my-app", self.ok("folders", "list", "--json"))


if __name__ == "__main__":
    unittest.main()
