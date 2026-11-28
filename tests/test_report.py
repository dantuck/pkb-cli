"""Tests for pkb_cli/report.py -- how `kb setup`/`kb doctor` print findings: styled on a
terminal, plain elsewhere, optional extras apart from problems."""
import contextlib
import io
import os
import unittest
from unittest import mock

from pkb_cli import health, kb_web, report


class Terminal(io.StringIO):
    encoding = "utf-8"

    def isatty(self):
        return True


def render(ok, todo, out, env=None):
    with mock.patch.dict(os.environ, {"TERM": "xterm", **(env or {})}), contextlib.redirect_stdout(out):
        if env is None:
            os.environ.pop("NO_COLOR", None)
        report.print_report("kb doctor", ok, todo)
    return out.getvalue()


PROBLEM = report.Note("no search index", fix="kb index --full")
EXTRA = report.Note("reminders off", fix="kb remind install", optional=True)


class ReportTest(unittest.TestCase):
    def test_note_is_still_the_one_line_message(self):
        self.assertEqual(PROBLEM, "no search index -- run `kb index --full`")

    def test_piped_output_is_plain_with_the_fix_on_its_own_line(self):
        self.assertEqual(render(["fine"], [EXTRA, PROBLEM], io.StringIO()),
                         "kb doctor\n\n"
                         "  [ok]   fine\n"
                         "  [todo] no search index\n"
                         "           kb index --full\n"
                         "\nOptional\n"
                         "  [opt]  reminders off\n"
                         "           kb remind install\n"
                         "\n1 item needs attention.\n")

    def test_terminal_output_has_symbols_and_color(self):
        out = render(["fine"], [PROBLEM], Terminal())
        self.assertIn("\033[32m✓\033[0m fine", out)
        self.assertIn("\033[36mkb index --full\033[0m", out)

    def test_no_color_keeps_the_symbols(self):
        out = render(["fine"], [], Terminal(), env={"NO_COLOR": "1"})
        self.assertIn("  ✓ fine", out)
        self.assertNotIn("\033", out)

    def test_a_terminal_that_cannot_encode_the_symbols_gets_plain_markers(self):
        terminal = Terminal()
        terminal.encoding = "ascii"
        self.assertIn("[ok]", render(["fine"], [], terminal))

    def test_continuation_lines_are_indented(self):
        self.assertIn("  [todo] first\n         second\n", render([], ["first\nsecond"], io.StringIO()))

    def test_optional_extras_alone_are_all_clear(self):
        self.assertIn("All clear.", render([], [EXTRA], io.StringIO()))

    def test_nothing_to_list_is_just_the_title_and_all_clear(self):
        self.assertEqual(render([], [], io.StringIO()), "kb doctor\n\nAll clear.\n")

    def test_project_findings_put_their_command_apart(self):
        duplicate = report.Note("duplicate id", fix="kb spec renumber <slug>", text="duplicate id; run it")
        for finding, summary, fix, text in (
                ({"issue": "no AGENTS.md", "fix": "kb agents init"}, "no AGENTS.md", "kb agents init",
                 "no AGENTS.md (fix: kb agents init)"),
                ({"issue": "broken link: x", "path": "docs/a.md"}, "docs/a.md: broken link: x", None,
                 "docs/a.md: broken link: x"),
                ({"issue": duplicate, "path": "docs/b.md"}, "docs/b.md: duplicate id",
                 "kb spec renumber <slug>", "docs/b.md: duplicate id; run it")):
            note = report.from_finding(finding)
            self.assertEqual((note.summary, note.fix, note), (summary, fix, text))

    def test_doctor_exits_nonzero_only_for_problems(self):
        for todo, expected in (([EXTRA], 0), ([EXTRA, PROBLEM], 1)):
            with mock.patch.object(health, "doctor_checks", return_value=([], todo)), \
                    mock.patch.object(health.projdocs, "doctor_lines", return_value=([], [])), \
                    contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(health.cmd_doctor(None), expected)

    def test_kb_web_captures_plain_text_even_from_a_terminal(self):
        with mock.patch("sys.stdout", Terminal()):
            _, output = kb_web._capture_stdout(report.print_report, "kb doctor", ["fine"], [])
        self.assertIn("[ok]   fine", output)
        self.assertNotIn("\033", output)


if __name__ == "__main__":
    unittest.main()
