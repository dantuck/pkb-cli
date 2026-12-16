"""The picker built into the Rust kb (spec 0004 R10), driven through a real terminal.
Python kb calls fzf instead, so these do not run against it."""
import os
import re
import struct
import subprocess
import threading
import time
import unittest

from .harness import KbTestCase, kb_argv
from .test_web_read import WebCase
from .test_web_write import BD

try:
    import fcntl
    import pty
    import termios
except ImportError:  # Windows has no pseudo-terminals to drive it with
    pty = None

ESCAPES = re.compile(r"\x1b(\[[0-9;?]*[A-Za-z]|[()][A-Z0-9]|[=>78])")
ENTER, ESC, TAB, CTRL_C = "\r", "\x1b", "\t", "\x03"


class Terminal:
    def __init__(self, test, *args):
        master, slave = pty.openpty()
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 24, 110, 0, 0))

        def own_the_terminal():
            os.setsid()
            fcntl.ioctl(0, termios.TIOCSCTTY, 0)

        self.process = subprocess.Popen([*kb_argv(), *args], cwd=test.root, env={**test.env, "TERM": "xterm"},
                                        stdin=slave, stdout=slave, stderr=slave, preexec_fn=own_the_terminal)
        os.close(slave)
        self.test, self.master, self.raw, self.seen = test, master, b"", 0
        self.reader = threading.Thread(target=self.read, daemon=True)
        self.reader.start()
        test.addCleanup(self.close)

    def read(self):
        while True:
            try:
                data = os.read(self.master, 4096)
            except OSError:
                return
            if not data:
                return
            self.raw += data

    def text(self):
        return ESCAPES.sub("", self.raw.decode("utf-8", "replace"))

    def see(self, wanted):
        """Wait for `wanted` to be printed after the last thing seen."""
        for _ in range(400):
            at = self.text().find(wanted, self.seen)
            if at >= 0:
                self.seen = at + len(wanted)
                return
            time.sleep(0.025)
        self.test.fail(f"never saw {wanted!r} after: {self.text()[self.seen:][-1500:]!r}")

    def send(self, keys):
        os.write(self.master, keys.encode())

    def finish(self):
        code = self.process.wait(timeout=20)
        self.reader.join(timeout=5)
        return code

    def close(self):
        if self.process.poll() is None:
            self.process.kill()
            self.process.wait()
        os.close(self.master)


@unittest.skipUnless(os.environ.get("KB_BIN") and pty, "the picker is the Rust kb's")
class PickerCase(KbTestCase):
    entry, write = WebCase.entry, WebCase.write

    def setUp(self):
        super().setUp()
        self.entry("how-to/keys.md", "2026-01-01-0001", "Rotate keys", tags="ops, vault", body="turn them slowly, often")
        self.entry("how-to/ports.md", "2026-01-01-0002", "Open ports", body="eighty and others")
        self.ok("index")
        self.fake("ed")
        self.env["EDITOR"] = "ed"

    def run_kb(self, *args):
        return Terminal(self, *args)

    def front(self, path):
        return self.read(path).split("---")[1]


class SearchTest(PickerCase):
    def test_filter_preview_and_view(self):
        t = self.run_kb("search", "o")
        t.see("search> ")
        t.see("2/2")
        t.see("enter: choose an action")
        t.send("rotate")
        t.see("1/2")
        t.see("turn them slowly")
        t.send(ENTER)
        t.see("Rotate keys -- choose an action")
        t.send("view" + ENTER)
        t.see("updated: ")
        self.assertEqual(t.finish(), 0)

    def test_leaving_changes_nothing(self):
        for key in (ESC, CTRL_C):
            t = self.run_kb("search", "o")
            t.see("search> ")
            t.send(key)
            self.assertEqual(t.finish(), 0)
        self.assertEqual(self.calls("ed"), [])

    def test_edit_and_links(self):
        t = self.run_kb("search", "ports")
        t.see("search> ")
        t.send(ENTER)
        t.see("choose an action")
        t.send("edit" + ENTER)
        self.assertEqual(t.finish(), 0)
        self.assertEqual(self.calls("ed"), [[os.path.join(self.root, "how-to", "ports.md")]])
        t = self.run_kb("search", "ports")
        t.see("search> ")
        t.send(ENTER)
        t.see("choose an action")
        t.send("links" + ENTER)
        t.see("forward links (0):")
        self.assertEqual(t.finish(), 0)

    def test_plain_and_json_stay_plain(self):
        for flag, text in (("--plain", "[how-to"), ("--json", '"title"')):
            t = self.run_kb("search", "ports", flag)
            t.see(text)
            self.assertEqual(t.finish(), 0)
            self.assertNotIn("search> ", t.text())
        self.assertNotIn("fzf", self.ok("search", "ports"))


class NoFzfTest(PickerCase):
    def test_setup_and_doctor_do_not_ask_for_fzf(self):
        for command in (("doctor",), ("setup", "--yes", "--no-install")):
            result = self.kb(*command)
            self.assertNotIn("fzf", result.stdout + result.stderr)


class JournalTest(PickerCase):
    def test_pick_todays_entry(self):
        self.entry("journal/2026/01/2026-01-05.md", "2026-01-05-0000", "2026-01-05", type="journal", body="old day")
        t = self.run_kb("journal")
        t.see("journal> ")
        t.see("new")
        t.send(ENTER)
        self.assertEqual(t.finish(), 0)
        [[opened]] = self.calls("ed")
        self.assertRegex(opened, r"journal/\d{4}/\d\d/\d{4}-\d\d-\d\d\.md$")
        self.assertTrue(os.path.exists(opened))


class InboxTest(PickerCase):
    def setUp(self):
        super().setUp()
        self.entry("inbox/junk.md", "2026-01-01-0003", "Junk", type="inbox", body="throw me out")
        self.entry("inbox/keep.md", "2026-01-01-0004", "Keep", type="inbox", body="worth having")

    def choose(self, item, *answers):
        t = self.run_kb("inbox")
        t.see("inbox> ")
        t.send(item)
        t.see("1/2")
        t.send(ENTER)
        t.see("promote/keep/redirect/discard/cancel")
        for prompt, answer in answers:
            t.see(prompt) if prompt else None
            t.send(answer + ENTER)
        self.assertEqual(t.finish(), 0, t.text()[-600:])
        return t.text()

    def test_discard_promote_and_cancel(self):
        self.choose("junk", (None, "cancel"))
        self.assertTrue(os.path.exists(os.path.join(self.root, "inbox", "junk.md")))
        self.assertIn("discarded junk.md", self.choose("junk", (None, "discard")))
        self.assertFalse(os.path.exists(os.path.join(self.root, "inbox", "junk.md")))
        t = self.run_kb("inbox")
        t.see("inbox> ")
        t.send(ENTER)
        t.see("promote/keep/redirect/discard/cancel")
        t.send("promote" + ENTER)
        t.see("promote to which Diataxis type?")
        t.send("how-to" + ENTER)
        t.see("promoted -> how-to/2026-01-01-0004-keep.md")
        self.assertEqual(t.finish(), 0)


class TodoCase(PickerCase):
    def setUp(self):
        super().setUp()
        self.fake("bd", BD)
        self.ok("todo", "-a", "fix it")

    def act(self, action):
        t = self.run_kb("todo")
        t.see("todo> ")
        t.send(ENTER)
        t.see("fix it -- choose an action")
        t.send(action + ENTER)
        return t

    def bd(self):
        return [call[2:] for call in self.calls("bd")]

class TodoTest(TodoCase):
    def test_show_comment_and_snooze(self):
        self.assertEqual(self.act("show").finish(), 0)
        self.assertEqual(self.bd()[-1], ["show", "kb-1"])
        t = self.act("comment")
        t.see("comment on kb-1: ")
        t.send("looks fine" + ENTER)
        self.assertEqual(t.finish(), 0)
        self.assertEqual(self.bd()[-1], ["comment", "kb-1", "looks fine"])
        t = self.act("snooze")
        t.see("snooze kb-1 until (")
        t.send("1d" + ENTER)
        t.see("snoozed kb-1 until 1d")
        self.assertEqual(t.finish(), 0)


class DeleteTodoTest(TodoCase):
    def test_delete_asks_for_the_id(self):
        t = self.act("delete")
        t.see("type 'kb-1' to confirm delete: ")
        t.send("no" + ENTER)
        t.see("delete aborted")
        self.assertEqual(t.finish(), 0)
        self.assertNotIn("delete", [call[0] for call in self.bd()])
        t = self.act("delete")
        t.see("confirm delete: ")
        t.send("kb-1" + ENTER)
        self.assertEqual(t.finish(), 0)
        self.assertEqual(self.bd()[-1], ["delete", "kb-1", "--force"])


class TagAndLinkTest(PickerCase):
    KEYS, PORTS = "2026-01-01-0001", "2026-01-01-0002"

    def test_pick_an_entry_to_see_its_tags(self):
        t = self.run_kb("tag")
        t.see("select an entry to tag")
        t.send("rotate" + ENTER)
        t.see("ops, vault")
        self.assertEqual(t.finish(), 0)

    def test_add_new_tags_by_typing_them(self):
        t = self.run_kb("tag", self.PORTS, "add")
        t.see("add tag> ")
        t.send("net,web" + ENTER)
        t.see(f"tags for {self.PORTS}: net, web")
        self.assertEqual(t.finish(), 0)

    def test_remove_several_with_tab(self):
        t = self.run_kb("tag", self.KEYS, "rm")
        t.see("tab: multi-select tags to remove")
        t.send(TAB + TAB + ENTER)
        t.see(f"tags for {self.KEYS}: (none)")
        self.assertEqual(t.finish(), 0)

    def test_link_and_unlink(self):
        t = self.run_kb("link", self.PORTS, "add")
        t.see("tab: multi-select entries to link to")
        t.send("rotate" + TAB + ENTER)
        t.see(f"links for {self.PORTS}: {self.KEYS}")
        self.assertEqual(t.finish(), 0)
        t = self.run_kb("link", self.PORTS, "rm")
        t.see("tab: multi-select links to remove")
        t.send(ENTER)
        t.see(f"links for {self.PORTS}: (none)")
        self.assertEqual(t.finish(), 0)

    def test_without_a_terminal_an_id_is_asked_for(self):
        result = self.kb("tag")
        self.assertEqual(result.returncode, 1)
        self.assertIn("needs an entry id", result.stderr)
        self.assertNotIn("fzf", result.stderr)


del PickerCase, TodoCase
if __name__ == "__main__":
    unittest.main()
