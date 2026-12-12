"""Scenarios for the data repo core: nothing there yet, files that are not what kb expects, and config."""
import unittest

from .scenario import Scenario


class EmptyRepoTest(Scenario):
    def test_commands_on_a_repo_with_nothing_in_it(self):
        self.without_semantic()
        for args in (("search", "anything"), ("search", "anything", "--json"), ("recent",), ("recent", "--json"),
                     ("inbox",), ("inbox", "--json"), ("triage",), ("triage", "--json"), ("tags",), ("tags", "--json"),
                     ("validate",), ("index",), ("journal", "list"), ("journal", "list", "--json"),
                     ("show", "1999-01-01-0000"), ("links", "1999-01-01-0000"), ("tag", "1999-01-01-0000", "add", "x"),
                     ("link", "1999-01-01-0000", "add", "2000-01-01-0000"), ("rm", "1999-01-01-0000"),
                     ("edit", "1999-01-01-0000", "--body", "x"), ("mv", "1999-01-01-0000", "--title", "x"),
                     ("tag",), ("link",), ("show",), ("new",), ("new", "how-to"), ("new", "poem", "x"),
                     ("inbox", "1999-01-01-0000", "discard"), ("inbox", "1999-01-01-0000", "promote"),
                     ("journal", "rollup"), ("journal", "rollup", "2026-01"), ("journal", "2026-13-45")):
            self.step(*args)
        self.tree()
        self.check("empty-repo")


class BrokenFilesTest(Scenario):
    def test_files_that_are_not_entries_do_not_stop_kb(self):
        self.without_semantic()
        self.entry("how-to/good.md", "2026-01-02-0900", "A good one", extra="")
        self.put("how-to/no-delimiter.md", "just some text\nno frontmatter at all\n")
        self.put("tutorials/empty.md", "")
        self.put("reference/half.md", "---\nid: 2026-01-02-0901\ntitle: never closed\n")
        self.put("reference/backslash.md", '---\nid: 2026-01-02-0902\ntitle: "a \\q b"\ntype: reference\n---\nbody\n')
        self.put("explanation/not-a-mapping.md", "---\n- a\n- b\n---\nbody\n")
        self.put("inbox/broken.md", "---\nid: [unclosed\n---\nbody\n")
        self.put("how-to/bad-links.md", "---\nid: 2026-01-02-0903\ntitle: Links\ntype: how-to\nlinks: nope\ntags: 3\n---\nbody\n")
        for args in (("validate",), ("validate", "--json"), ("tags",), ("recent",), ("recent", "--json"),
                     ("search", "good"), ("search", "text", "--all"), ("index",), ("index", "--full"), ("search", "good"),
                     ("inbox",), ("inbox", "--json"), ("triage",), ("triage", "--json"),
                     ("show", "2026-01-02-0900"), ("links", "2026-01-02-0900"), ("tag", "2026-01-02-0900", "add", "x"),
                     ("link", "2026-01-02-0900", "add", "2026-01-02-0903"), ("rm", "2026-01-02-0903", "--force"),
                     ("mv", "2026-01-02-0900", "--type", "reference"), ("doctor",)):
            self.step(*args)
        self.tree()
        self.check("broken-files")


class ConfigTest(Scenario):
    def test_config_files_that_are_wrong(self):
        self.without_semantic()
        self.put(".pkb/config.yml", "inbox_triage_days: soon\nsemantic:\n  enabled: maybe\nunknown_key: 1\nsync:\n  - a\n")
        for args in (("doctor",), ("triage",), ("config",), ("config", "--json")):
            self.step(*args)
        self.put(".pkb/config.yml", "inbox_triage_days: 3\nsources:\n  memos:\n    url: x\n  - broken\n")
        self.step("doctor")
        self.put(".pkb/config.yml", "this is: [not valid\n  yaml: at all\n")
        self.step("doctor")
        self.put(".pkb/config.yml", "")
        for args in (("config",), ("config", "editor"), ("config", "editor", ""), ("config", "editor", "vim -f"),
                     ("config", "editor"), ("config", "nonsense", "x"), ("config", "editor", "no-such-program-here"),
                     ("config",), ("config", "--json"), ("config", "editor", "--json")):
            self.step(*args)
        self.put(".config/kb/config.json", "{not json", root=self.home)
        self.step("config")
        self.check("config")


if __name__ == "__main__":
    unittest.main()
