"""Background jobs timestamp their own launchd logs and keep them under the size cap."""
import io
import os
import tempfile
import unittest
from unittest import mock

from pkb_cli import servicelog


class ServiceLogTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = os.path.join(tmp.name, "kb-sync.log")
        patcher = mock.patch.object(servicelog, "LOG_DIR", tmp.name)
        patcher.start()
        self.addCleanup(patcher.stop)
        self.stream = open(self.path, "a", encoding="utf-8")
        self.addCleanup(self.stream.close)

    def read(self, path):
        with open(path, encoding="utf-8") as f:
            return f.read()

    def test_each_line_starts_with_the_time_once(self):
        log = servicelog._wrap(self.stream, ["kb-sync.log"])
        log.write("one ")
        log.write("two\nthree\n")
        log.flush()
        lines = self.read(self.path).splitlines()
        self.assertRegex(lines[0], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d[+-]\d\d:\d\d one two$")
        self.assertRegex(lines[1], r"^\d{4}-\S+ three$")

    def test_a_full_log_keeps_one_bounded_old_copy(self):
        self.stream.write("x" * 500 + "end\n")
        self.stream.flush()
        with mock.patch.object(servicelog, "MAX_BYTES", 100):
            log = servicelog._wrap(self.stream, ["kb-sync.log"])
            log.write("new\n")
            log.flush()
        old = self.read(self.path + ".1")
        self.assertEqual((len(old), old.endswith("end\n")), (100, True))
        self.assertTrue(self.read(self.path).endswith(" new\n"))
        self.assertNotIn("x", self.read(self.path))

    def test_other_streams_are_left_alone(self):
        other = io.StringIO()
        self.assertIs(servicelog._wrap(other, ["kb-sync.log"]), other)
        self.assertIs(servicelog._wrap(self.stream, ["kb-web.log"]), self.stream)


if __name__ == "__main__":
    unittest.main()
