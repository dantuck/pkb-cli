import unittest

from pkb_cli import pkb_common as pc


def title_after(text):
    return pc.parse_frontmatter(f"---\ntitle: {text}\n---\n")[0]["title"]


class QuotedValueTest(unittest.TestCase):
    def test_a_title_survives_being_written_and_read_repeatedly(self):
        for title in ("Café ☕ 😀", "a \\ b", 'say "hi": now', "tab\there", "C:\\new"):
            current = title
            for _ in range(3):
                block = pc.dump_frontmatter({"title": current, "tags": [], "links": []})
                current = pc.parse_frontmatter(block)[0]["title"]
            self.assertEqual(current, title)

    def test_accented_characters_are_written_as_they_are(self):
        self.assertIn('title: "Café ☕"', pc.dump_frontmatter({"title": "Café ☕"}))

    def test_titles_stored_with_escapes_by_older_versions_are_read_properly(self):
        self.assertEqual(title_after('"Caf\\u00e9 \\ud83d\\ude00"'), "Café 😀")

    def test_hand_written_text_that_is_not_a_valid_escape_is_left_alone(self):
        self.assertEqual(title_after('"C:\\path \\"x\\""'), 'C:\\path "x"')
        self.assertEqual(title_after("'it''s \\u00e9'"), "it's \\u00e9")


if __name__ == "__main__":
    unittest.main()
