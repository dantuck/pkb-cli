"""Timestamps and a size cap for the log files launchd gives kb's background jobs.

launchd only appends what a job prints, so the job does this itself. It is on only when stdout or
stderr *is* one of those files, so plists installed by an older kb need no change. systemd jobs log
to the journal, which does both already.
"""
import os
import sys
from datetime import datetime

LOG_DIR = os.path.join("~", "Library", "Logs")
MAX_BYTES = 1024 * 1024


class _Stamped:
    def __init__(self, stream, path):
        self._stream, self._path, self._line_start = stream, path, True

    def __getattr__(self, name):
        return getattr(self._stream, name)

    def write(self, text):
        if not text:
            return 0
        stamp = datetime.now().astimezone().isoformat(timespec="seconds") + " "
        out = []
        for part in text.splitlines(keepends=True):
            out.append(stamp + part if self._line_start else part)
            self._line_start = part.endswith("\n")
        self._rotate()
        self._stream.write("".join(out))
        return len(text)

    def writelines(self, lines):
        for line in lines:
            self.write(line)

    def _rotate(self):
        """Keep the end of a full log in <log>.1 and start it again, in place: launchd holds the file."""
        try:
            fd = self._stream.fileno()
            size = os.fstat(fd).st_size
            if size < MAX_BYTES:
                return
            with open(self._path, "rb") as f:
                f.seek(size - MAX_BYTES)
                tail = f.read()
            with open(self._path + ".1", "wb") as f:
                f.write(tail)
            os.ftruncate(fd, 0)
            os.lseek(fd, 0, os.SEEK_SET)
        except (OSError, ValueError):
            pass  # a log that cannot be rotated must not stop the job


def _wrap(stream, names):
    try:
        info = os.fstat(stream.fileno())
    except (AttributeError, OSError, ValueError):
        return stream
    for name in names:
        path = os.path.join(os.path.expanduser(LOG_DIR), name)
        try:
            if os.path.samestat(info, os.stat(path)):
                return _Stamped(stream, path)
        except OSError:
            continue
    return stream


def attach(log_names):
    """Wrap sys.stdout/sys.stderr if they are the log files of `log_names` (e.g. "kb-sync")."""
    sys.stdout = _wrap(sys.stdout, [f"{n}.log" for n in log_names])
    sys.stderr = _wrap(sys.stderr, [f"{n}.err.log" for n in log_names])
