"""validate and show, from hand-written entries (no other kb command needed to set them up)."""
import os
import unittest

from .harness import KbTestCase

FIELDS = {"id": "2026-01-02-0900", "created": '"2026-01-02T09:00:00+00:00"',
          "updated": '"2026-01-02T09:00:00+00:00"', "type": "how-to", "extension": "null", "source": "manual",
          "source_id": "null", "tags": "[ops, vault]", "links": "[]", "title": '"Rotate \\"the\\" keys: café"'}


class FixtureTestCase(KbTestCase):
    def write(self, path, drop=(), body="\n# Rotate\n\nsteps\n", newline="\n", **overrides):
        fields = {k: v for k, v in {**FIELDS, **overrides}.items() if k not in drop}
        text = "---\n" + "".join(f"{k}: {v}\n" for k, v in fields.items()) + "---\n" + body
        full = os.path.join(self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8", newline=newline) as f:
            f.write(text)
        return text


class ShowTest(FixtureTestCase):
    def test_json_has_the_frontmatter_in_file_order_and_the_body(self):
        self.write("how-to/a.md")
        shown = self.json("show", "2026-01-02-0900")
        self.assertEqual((shown["id"], shown["path"]), ("2026-01-02-0900", "how-to/a.md"))
        self.assertEqual(list(shown["frontmatter"]), list(FIELDS))
        self.assertEqual(shown["frontmatter"]["title"], 'Rotate "the" keys: café')
        self.assertEqual(shown["frontmatter"]["tags"], ["ops", "vault"])
        self.assertEqual(shown["frontmatter"]["links"], [])
        self.assertIsNone(shown["frontmatter"]["extension"])
        self.assertEqual(shown["body"], "\n# Rotate\n\nsteps\n")

    def test_plain_output_is_the_file(self):
        text = self.write("how-to/a.md")
        self.assertEqual(self.ok("show", "2026-01-02-0900"), text)

    def test_windows_line_endings_read_as_unix_ones(self):
        self.write("how-to/a.md", newline="\r\n")
        self.assertEqual(self.json("show", "2026-01-02-0900")["body"], "\n# Rotate\n\nsteps\n")

    def test_missing_entry(self):
        result = self.kb("show", "1999-01-01-0000", "--json")
        self.assertEqual((result.returncode, result.stdout, result.stderr),
                         (1, "", "error: no entry with id '1999-01-01-0000'\n"))

    def test_the_repo_is_found_from_a_folder_inside_it_or_at_home(self):
        self.write("how-to/a.md")
        self.ok("show", "2026-01-02-0900", cwd=os.path.join(self.root, "how-to"))
        outside = self.kb("show", "2026-01-02-0900", cwd=self.project)
        self.assertEqual(outside.returncode, 1)
        self.assertIn("not inside a pkb repo", outside.stderr)
        os.makedirs(os.path.join(self.home, ".pkb"))
        os.rename(self.root + "/how-to", self.home + "/.pkb/how-to")
        self.ok("show", "2026-01-02-0900", cwd=self.project)


class ValidateTest(FixtureTestCase):
    def errors(self):
        result = self.kb("validate")
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        head, _, rest = result.stdout.partition("\n\n")
        lines = [line.strip() for line in rest.splitlines()]
        self.assertEqual(head, f"validate: {len(lines)} error(s) found")
        return sorted(lines)  # files are visited in no promised order

    def test_good_entries(self):
        self.write("how-to/a.md")
        self.write("inbox/b.md", id="2026-01-02-0900-1", type="inbox", extension="inbox",
                   links="[2026-01-02-0900]")
        self.assertEqual(self.ok("validate"), "validate: OK — all frontmatter valid\n")

    def test_missing_fields(self):
        self.write("how-to/a.md", drop=("tags", "source_id"))
        self.assertEqual(self.errors(), sorted([
            "how-to/a.md: missing required field 'tags'",
            "how-to/a.md: missing required field 'source_id' (use null for manual entries)"]))

    def test_type_extension_directory_source_and_id(self):
        self.write("how-to/a.md", type="nonsense")
        self.write("how-to/b.md", id="2026-01-02-0901", extension="inbox")
        self.write("how-to/c.md", id="2026-01-02-0902", type="inbox", extension="null")
        self.write("how-to/d.md", id="oops", source="elsewhere")
        # only the binary has the `note` type
        note = ", 'note'" if os.environ.get("KB_BIN") else ""
        types = f"('tutorial', 'how-to', 'reference', 'explanation', 'journal', 'inbox', 'source'{note})"
        sources = "('manual', 'beads', 'github', 'gitlab', 'memos')"
        self.assertEqual(self.errors(), sorted([
            f"how-to/a.md: invalid type 'nonsense', must be one of {types}",
            "how-to/b.md: type 'how-to' is core Diataxis content, extension must be null, got 'inbox'",
            "how-to/c.md: type 'inbox' requires extension == 'inbox', got 'None'",
            "how-to/c.md: type 'inbox' must live under 'inbox/', found in 'how-to/'",
            f"how-to/d.md: invalid source 'elsewhere', must be one of {sources}",
            "how-to/d.md: id 'oops' does not match pattern YYYY-MM-DD-HHMM[-n]"]))

    def test_duplicate_ids_and_broken_links(self):
        self.write("how-to/a.md", links="[1999-01-01-0000]")
        self.write("reference/b.md", type="reference")
        broken, duplicate = sorted(self.errors(), key=lambda line: "duplicate" in line)
        self.assertEqual(broken, "how-to/a.md: broken link: '1999-01-01-0000' does not resolve to any entry id")
        files = ("how-to/a.md", "reference/b.md")
        self.assertIn(duplicate, [f"{one}: duplicate id '2026-01-02-0900' (also used by {other})"
                                  for one, other in (files, files[::-1])])

    def test_malformed_frontmatter(self):
        for name, text, why in (("a", "no frontmatter\n", "missing frontmatter delimiter"),
                                ("b", "---\nid: x\n", "unterminated frontmatter block")):
            path = os.path.join(self.root, "how-to", name + ".md")
            with open(path, "w", encoding="utf-8") as f:
                f.write(text)
        self.assertEqual(self.errors(), sorted(["how-to/a.md: malformed frontmatter: missing frontmatter delimiter",
                                         "how-to/b.md: malformed frontmatter: unterminated frontmatter block"]))


if __name__ == "__main__":
    unittest.main()
