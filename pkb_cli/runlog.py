"""What the background jobs did lately: one JSON file per job under .pkb/health/ (kept out of git).

Error messages are redacted before they are written, so nothing that reads a record sees secrets.
Recording never raises: it must not turn a job that worked into one that failed.
"""
import json
import os
import re
import tempfile
from datetime import datetime, timedelta

KEEP = timedelta(days=7)
_MAX_ERRORS, _MAX_LENGTH = 5, 300

_REDACTIONS = (
    (re.compile(r"(\b[a-z][a-z0-9+.-]*://)[^/\s'\"]*@", re.I), r"\1"),          # user:password@
    (re.compile(r"(\b[a-z][a-z0-9+.-]*://[^\s?#'\"<>]*)[?#][^\s'\"<>]*", re.I), r"\1"),  # query, fragment
    (re.compile(r"\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]+", re.I), r"\1 [redacted]"),
    (re.compile(r"\b([\w-]*(?:token|secret|password|api_?key)[\w-]*\s*[=:]\s*)[^\s,;]+", re.I), r"\1[redacted]"),
    (re.compile(r"\b(?:gh[pousr]_|github_pat_|glpat-|eyJ)[A-Za-z0-9._-]{8,}"), "[redacted]"),
)


def redact(text):
    for pattern, replacement in _REDACTIONS:
        text = pattern.sub(replacement, text)
    return text


def error_lines(output):
    """The messages worth keeping from a failed run's output."""
    lines = [line.strip() for line in output.splitlines() if line.strip()]
    found = [line[len("error:"):].strip() for line in lines if line.startswith("error:")]
    # a crash has no "error:" line; the end of its traceback says what happened
    return found or lines[-1:]


def path_for(root, job):
    return os.path.join(root, ".pkb", "health", f"{job}.json")


def load(root, job):
    """{"runs": [{"time", "ok", "errors"}], "last_success": time or None}, empty if unreadable."""
    try:
        with open(path_for(root, job), encoding="utf-8") as f:
            data = json.load(f)
        if isinstance(data, dict) and isinstance(data.get("runs"), list):
            return data
    except (OSError, ValueError):
        pass
    return {"runs": [], "last_success": None}


def _recent(run, since):
    try:
        return datetime.fromisoformat(run["time"]) >= since
    except (KeyError, TypeError, ValueError):
        return False


def recent(runs, now):
    """The runs still inside the week that is kept."""
    return [r for r in runs if _recent(r, now - KEEP)]


def jobs(root):
    """Names of the jobs that have a record."""
    try:
        names = os.listdir(os.path.dirname(path_for(root, "x")))
    except OSError:
        return []
    return sorted(n[:-len(".json")] for n in names if n.endswith(".json"))


def forget(root, job):
    """Drop a job that is no longer in use, so its old failures do not linger."""
    try:
        os.remove(path_for(root, job))
    except OSError:
        pass


def record(root, job, ok, errors=()):
    try:
        now = datetime.now().astimezone()
        stamp = now.isoformat(timespec="seconds")
        data = load(root, job)
        run = {"time": stamp, "ok": bool(ok),
               "errors": [redact(e)[:_MAX_LENGTH] for e in list(errors)[:_MAX_ERRORS]]}
        data["runs"] = recent(data["runs"], now) + [run]
        if ok:
            data["last_success"] = stamp
        path = path_for(root, job)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=os.path.dirname(path), suffix=".tmp")
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(data, f)
        os.replace(tmp, path)
    except OSError:
        pass
