"""Shared helpers for pkb scripts: frontmatter parsing, id generation, config/cursor IO.

No third-party dependencies (no pyyaml) so the toolchain stays fully offline/portable
with only the stdlib.
"""
import contextlib
import copy
import fcntl
import functools
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
from datetime import datetime, timedelta, timezone

CORE_TYPES = ("tutorial", "how-to", "reference", "explanation")
EXTENSION_TYPES = ("journal", "inbox", "source")
ALL_TYPES = CORE_TYPES + EXTENSION_TYPES


def _discover_source_names():
    """Sync source names derived from sync_<name>.py scripts alongside this file,
    plus "manual" for hand-written entries. Keeps frontmatter's `source` field
    validation (VALID_SOURCES) automatically in sync with whatever sync scripts
    actually exist -- adding a new sync_<name>.py registers its source name here
    too, no separate list to edit or forget."""
    script_dir = os.path.dirname(os.path.abspath(__file__))
    names = [
        fname[len("sync_"):-len(".py")]
        for fname in sorted(os.listdir(script_dir))
        if fname.startswith("sync_") and fname.endswith(".py")
    ]
    return ("manual", *names)


VALID_SOURCES = _discover_source_names()

ID_RE = re.compile(r"^\d{4}-\d{2}-\d{2}-\d{4}(-\d+)?$")

TYPE_DIR = {
    "tutorial": "tutorials",
    "how-to": "how-to",
    "reference": "reference",
    "explanation": "explanation",
    "journal": "journal",
    "inbox": "inbox",
    "source": "sources",
}

CONTENT_DIRS = ["tutorials", "how-to", "reference", "explanation", "journal", "inbox", "sources"]


def find_repo_root(start=None):
    """Resolve the pkb data repo root for `start` (default cwd).

    The central kb lives at ~/.pkb itself -- content dirs are *inside* it
    (~/.pkb/tutorials), not siblings of it. A repo you're actually standing inside
    (a directory with its own .pkb/ subdir, sibling-style, e.g. a scratch/work repo
    elsewhere) always wins; the central kb is only a fallback for when you're not
    inside one, so kb works from anywhere without cd'ing into a specific repo first.
    """
    path = os.path.abspath(start or os.getcwd())
    home = os.path.expanduser("~")
    central = os.path.join(home, ".pkb")

    if path == central or path.startswith(central + os.sep):
        return central

    while True:
        # `home` itself is excluded here: it always "contains" .pkb/ (the central
        # kb), but that's not a sibling-style repo rooted at home -- it's handled
        # by the central-kb fallback below instead.
        if path != home and os.path.isdir(os.path.join(path, ".pkb")):
            return path
        parent = os.path.dirname(path)
        if parent == path:
            break
        path = parent

    if os.path.isdir(central):
        return central

    raise SystemExit("error: not inside a pkb repo (no .pkb/ directory found), "
                      "and no central kb at ~/.pkb")


REPO_ROOT = None  # populated lazily via get_repo_root()


def get_repo_root():
    global REPO_ROOT
    if REPO_ROOT is None:
        REPO_ROOT = find_repo_root()
    return REPO_ROOT


# ---------------------------------------------------------------------------
# Frontmatter: minimal YAML subset (scalars, null, flow lists, quoted strings)
# ---------------------------------------------------------------------------

FRONTMATTER_FIELDS = [
    "id", "created", "updated", "type", "extension", "source", "source_id",
    "tags", "links", "title",
]


def _parse_scalar(raw):
    raw = raw.strip()
    if raw == "" or raw == "null" or raw == "~":
        return None
    if raw.startswith('"') and raw.endswith('"') and len(raw) >= 2:
        try:
            return json.loads(raw)  # what _quoted() writes
        except ValueError:  # hand-written, with a backslash that isn't an escape
            return raw[1:-1].replace('\\"', '"')
    if raw.startswith("'") and raw.endswith("'") and len(raw) >= 2:
        return raw[1:-1].replace("''", "'")
    return raw


def _parse_flow_list(raw):
    raw = raw.strip()
    if not (raw.startswith("[") and raw.endswith("]")):
        return None
    inner = raw[1:-1].strip()
    if inner == "":
        return []
    items = []
    for part in inner.split(","):
        items.append(_parse_scalar(part))
    return items


def parse_frontmatter(text):
    """Return (frontmatter_dict, body_text). Raises ValueError if malformed."""
    if not text.startswith("---"):
        raise ValueError("missing frontmatter delimiter")
    lines = text.split("\n")
    if lines[0].strip() != "---":
        raise ValueError("missing frontmatter delimiter")
    end = None
    for i in range(1, len(lines)):
        if lines[i].strip() == "---":
            end = i
            break
    if end is None:
        raise ValueError("unterminated frontmatter block")
    fm_lines = lines[1:end]
    body = "\n".join(lines[end + 1:])
    data = {}
    for raw_line in fm_lines:
        if not raw_line.strip() or raw_line.strip().startswith("#"):
            continue
        if ":" not in raw_line:
            continue
        key, _, value = raw_line.partition(":")
        key = key.strip()
        value = value.strip()
        lst = _parse_flow_list(value)
        if lst is not None:
            data[key] = lst
        else:
            data[key] = _parse_scalar(value)
    return data, body


def _quoted(text):
    return json.dumps(text, ensure_ascii=False)


def _dump_scalar(value):
    if value is None:
        return "null"
    s = str(value)
    if s == "" or any(c in s for c in ':#[]{}') or s != s.strip():
        return _quoted(s)
    return s


def dump_frontmatter(data, fields=None):
    """Frontmatter block for `data`; `fields` (default: the personal-repo schema) picks the keys
    and their order, so other markdown stores (project specs) can reuse the same serializer."""
    lines = ["---"]
    for key in fields or FRONTMATTER_FIELDS:
        value = data.get(key)
        if key in ("tags", "links") or isinstance(value, list):
            items = value or []
            lines.append(f"{key}: [{', '.join(str(i) for i in items)}]")
        elif key == "title":
            lines.append(f"title: {_quoted(value or '')}")
        else:
            lines.append(f"{key}: {_dump_scalar(value)}")
    lines.append("---")
    return "\n".join(lines) + "\n"


def has_tag(tags, tag):
    """Whether the index's space-separated `tags` include `tag` as a whole tag, ignoring case."""
    return f" {tag.casefold()} " in f" {(tags or '').casefold()} "


def slugify(title):
    slug = "".join(c if c.isalnum() else "-" for c in title.lower()).strip("-")
    slug = "-".join(filter(None, slug.split("-")))[:60] or "untitled"
    return slug


def read_entry(path):
    with open(path, "r", encoding="utf-8") as f:
        text = f.read()
    fm, body = parse_frontmatter(text)
    return fm, body


def write_entry(path, fm, body, fields=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(dump_frontmatter(fm, fields))
        f.write("\n")
        f.write(body.lstrip("\n"))


def write_entry_readonly(path, fm, body):
    """write_entry, but the file is left chmod 0o444 (owner read-only) after
    writing -- for mirrors of an external source (e.g. sources/memos/*.md)
    where a local edit would silently be clobbered by the next sync pass
    (see write_memo in sync_memos.py). Re-chmods writable first if the file
    already exists read-only from a prior sync, so an update pass can still
    overwrite it; other code (os.remove, an rm on triage/promote) is
    unaffected -- deleting a file only needs write permission on its
    containing directory, not on the file itself."""
    if os.path.exists(path):
        os.chmod(path, 0o644)
    write_entry(path, fm, body)
    os.chmod(path, 0o444)


# Files auto-commit must never stage: the FTS index is a derived cache that
# gets rewritten (mostly-binary diff) on every single mutation, and entry
# locks are 0-byte flock targets that entry_lock() creates but never removes.
# Both would turn every commit into noise if left to `git add -A` -- same
# reasoning as .beads/ being kept out of git (see bd_store_status in kb).
AUTOCOMMIT_EXCLUDES = (".pkb/fts.db", "*.md.lock", ".pkb/entry-new.lock", ".pkb/health/")


def _ensure_git_excludes(root):
    exclude_path = os.path.join(root, ".git", "info", "exclude")
    if not os.path.isdir(os.path.dirname(exclude_path)):
        return
    existing = ""
    if os.path.exists(exclude_path):
        with open(exclude_path, "r", encoding="utf-8") as f:
            existing = f.read()
    missing = [p for p in AUTOCOMMIT_EXCLUDES if p not in existing]
    if not missing:
        return
    with open(exclude_path, "a", encoding="utf-8") as f:
        if existing and not existing.endswith("\n"):
            f.write("\n")
        f.write("\n".join(missing) + "\n")


def git_push(root):
    """Push root's current branch to its configured upstream. Returns
    (ok, message) -- never raises. Fails (ok=False) with an explanatory
    message rather than guessing when root isn't a git repo, git isn't
    installed, or no upstream is configured (there's no safe default remote
    to invent); `kb push` and auto-push both go through this one path so
    they can never disagree about what counts as success."""
    if not shutil.which("git") or not os.path.isdir(os.path.join(root, ".git")):
        return False, "not a git repo"
    upstream = subprocess.run(
        ["git", "-C", root, "rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        capture_output=True, text=True,
    )
    if upstream.returncode != 0:
        return False, "no upstream configured -- `git push -u <remote> <branch>` once to set one"
    result = subprocess.run(["git", "-C", root, "push"], capture_output=True, text=True)
    if result.returncode != 0:
        return False, result.stderr.strip() or "git push failed"
    return True, upstream.stdout.strip()


def git_autocommit(root, message):
    """Stage and commit whatever changed under root's git repo, right after a
    mutation succeeds -- so .pkb content is never more than one action away
    from being safely in history, instead of relying on someone remembering
    to `git commit` by hand. A no-op (never raises) if root isn't a git repo,
    git isn't installed, or there's nothing to commit -- auto-commit must
    never turn a successful write into a failed command.

    If this data repo's config.yml sets auto_push: true, also pushes -- best
    effort, silently, since a failed push (offline, no upstream, rejected)
    must never block the write that triggered it; `kb doctor`/`kb push`
    surface anything left unpushed instead.

    Serialized on a repo-level lock: kb web's server handles requests on
    separate threads, so two mutations (to two different entries, each
    already under its own entry_lock) can otherwise call this concurrently
    and race on git's own index/HEAD -- one `git commit` failing with a
    swallowed error, silently leaving that write uncommitted."""
    if not shutil.which("git") or not os.path.isdir(os.path.join(root, ".git")):
        return
    with entry_lock(os.path.join(root, ".git", "kb-autocommit")):
        _ensure_git_excludes(root)
        status = subprocess.run(["git", "-C", root, "status", "--porcelain"],
                                 capture_output=True, text=True)
        if status.returncode != 0 or not status.stdout.strip():
            return
        subprocess.run(["git", "-C", root, "add", "-A"], capture_output=True, text=True)
        commit = subprocess.run(["git", "-C", root, "commit", "--quiet", "-m", message],
                                 capture_output=True, text=True)
        if commit.returncode == 0 and load_config(root).get("auto_push"):
            git_push(root)


@contextlib.contextmanager
def entry_lock(path, lock_dir=None):
    """Advisory per-file lock so concurrent read-modify-write updates to the
    same entry's frontmatter (tags/links/content) serialize instead of
    racing and silently dropping one writer's change. The lock file sits next
    to `path`, or in `lock_dir` (named by a hash of the path) when the caller
    does not want stray `.lock` files beside the content."""
    if lock_dir:
        lock_path = os.path.join(lock_dir, hashlib.sha1(os.path.abspath(path).encode()).hexdigest() + ".lock")
    else:
        lock_path = path + ".lock"
    fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o644)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX)
        yield
    finally:
        fcntl.flock(fd, fcntl.LOCK_UN)
        os.close(fd)


def emit_result(json_out, payload, text):
    """Print `payload` as one JSON line under --json, else the human `text`."""
    print(json.dumps(payload) if json_out else text)


def report_error(message, json_out=False, code=1):
    """Report an error on stderr -- as {"error": ...} JSON under --json, so a caller
    parsing the output gets one shape on both success and failure -- and return `code`."""
    print(json.dumps({"error": message}) if json_out else f"error: {message}", file=sys.stderr)
    return code


def iter_markdown_files(root):
    # walks only start inside named content dirs (never ".pkb" itself, which isn't
    # in CONTENT_DIRS), so no exclusion check is needed here -- one used to exist
    # for a "skip nested .pkb" case that couldn't actually happen, and it broke
    # once `root` itself started being named ".pkb" (a substring match on the
    # walked path wrongly matched everything).
    for content_dir in CONTENT_DIRS:
        base = os.path.join(root, content_dir)
        if not os.path.isdir(base):
            continue
        for dirpath, dirs, filenames in os.walk(base):
            dirs.sort()  # the same order on every filesystem
            for name in sorted(filenames):
                if name.endswith(".md"):
                    yield os.path.join(dirpath, name)


def now_iso():
    # microsecond precision, not just seconds: index_fts's incremental reindex
    # treats an entry as unchanged when its `updated` string is byte-identical
    # to what's already indexed, so two writes to the same entry within the
    # same second used to look like one no-op write and silently kept the
    # index stale after the second one.
    return datetime.now().astimezone().isoformat(timespec="microseconds")


def parse_iso(ts):
    """An ISO 8601 timestamp as an aware datetime, or None. One written without a time zone (which
    `kb validate` accepts) is taken to be UTC, so that it can be compared with the others."""
    if not ts:
        return None
    try:
        parsed = datetime.fromisoformat(str(ts).replace("Z", "+00:00"))
    except ValueError:
        return None
    return parsed if parsed.tzinfo else parsed.replace(tzinfo=timezone.utc)


def cursor_lookback(ts, seconds=2):
    """Rewind an 'updated after' cursor by a small buffer before querying an API.

    Timestamp-based cursors from external APIs are often second-granularity, so two
    items updated in the same second can straddle a cursor and one gets permanently
    skipped by a strict '>' filter. Querying with a small lookback and relying on
    dedup-by-source_id (see existing_source_ids in each sync script) is the standard
    fix: it may re-fetch a couple of already-synced items, but idempotent writes make
    that a no-op, whereas the missed item without the buffer is silent data loss.
    """
    dt = parse_iso(ts)
    if dt is None:
        return ts
    shifted = dt - timedelta(seconds=seconds)
    iso = shifted.isoformat()
    if str(ts).endswith("Z") and iso.endswith("+00:00"):
        iso = iso[:-6] + "Z"
    return iso


def gen_id(existing_ids, dt=None):
    dt = dt or datetime.now()
    base = dt.strftime("%Y-%m-%d-%H%M")
    if base not in existing_ids:
        existing_ids.add(base)
        return base
    n = 1
    while f"{base}-{n}" in existing_ids:
        n += 1
    candidate = f"{base}-{n}"
    existing_ids.add(candidate)
    return candidate


def existing_source_paths(root, source):
    """Map source_id -> mirror file path for every already-synced item under
    sources/<source>/.

    Keyed on source_id, not path, so a re-fetch of a changed item updates the
    same mirror file in place instead of creating a duplicate. Walks only
    sources/<source>/ directly rather than every content dir (as
    iter_markdown_files does) -- every caller (each sync_*.py script, once
    per run) only ever wants this one source's mirrors.
    """
    paths = {}
    base = os.path.join(root, "sources", source)
    if not os.path.isdir(base):
        return paths
    for dirpath, _, filenames in os.walk(base):
        for name in filenames:
            if not name.endswith(".md"):
                continue
            path = os.path.join(dirpath, name)
            try:
                fm, _ = read_entry(path)
            except ValueError:
                continue
            if fm.get("source_id"):
                paths[str(fm["source_id"])] = path
    return paths


def collect_existing_ids(root):
    ids = set()
    for path in iter_markdown_files(root):
        try:
            fm, _ = read_entry(path)
        except ValueError:
            continue
        if fm.get("id"):
            ids.add(fm["id"])
    return ids


def stale_promoted_entries(root):
    """Core entries (tutorial/how-to/reference/explanation) that were promoted
    from a synced source (see _inbox_promote in kb -- it carries `source` and
    `source_id` over from the inbox item unchanged) whose source mirror under
    sources/<source>/ has since been updated again by a later sync pass.

    Promotion is a one-time copy: nothing re-links a promoted entry to its
    mirror afterward, so an edit made upstream (e.g. a usememos memo edited
    after its note was promoted into a how-to) never surfaces anywhere unless
    something compares the two `updated` timestamps -- which is what this does.

    Returns a list of (promoted_path, mirror_path) pairs, mirror newer than
    promoted. Mirror lookups are cached per source, and each mirror's
    frontmatter read at most once, since multiple promoted entries commonly
    share one source (and, in principle, one mirror).
    """
    stale = []
    mirrors_by_source = {}
    mirror_fm_by_path = {}
    for path in iter_markdown_files(root):
        try:
            fm, _ = read_entry(path)
        except ValueError:
            continue
        if fm.get("type") not in CORE_TYPES:
            continue
        source, source_id = fm.get("source"), fm.get("source_id")
        if not source or source == "manual" or not source_id:
            continue
        if source not in mirrors_by_source:
            mirrors_by_source[source] = existing_source_paths(root, source)
        mirror_path = mirrors_by_source[source].get(str(source_id))
        if not mirror_path or mirror_path == path:
            continue
        if mirror_path not in mirror_fm_by_path:
            try:
                mirror_fm_by_path[mirror_path], _ = read_entry(mirror_path)
            except ValueError:
                mirror_fm_by_path[mirror_path] = None
        mirror_fm = mirror_fm_by_path[mirror_path]
        if mirror_fm is None:
            continue
        promoted_updated = parse_iso(fm.get("updated"))
        mirror_updated = parse_iso(mirror_fm.get("updated"))
        if promoted_updated and mirror_updated and mirror_updated > promoted_updated:
            stale.append((path, mirror_path))
    return stale


# ---------------------------------------------------------------------------
# Config / cursors
# ---------------------------------------------------------------------------

DEFAULT_CONFIG = {
    "inbox_triage_days": 14,
    "fts_default_scope": "core",
    # off by default: auto-commit is local and always safe, but pushing hits a
    # remote/network and depends on credentials being available wherever kb
    # runs -- opt in per data repo once that's set up (see `kb push`).
    "auto_push": False,
    # semantic search needs the optional `semantic` extra; without it this is inert.
    # `model` is a Hugging Face id or a local directory ($PKB_SEMANTIC_MODEL overrides it).
    "semantic": {
        "enabled": True,
        "model": "minishlab/potion-base-8M",
    },
    "sync": {
        "memos": {
            "base_url_env": "PKB_MEMOS_URL",
            "token_env": "PKB_MEMOS_TOKEN",
            "inbox_min_length": 280,
        },
        "gitlab": {
            "project_env": "PKB_GITLAB_PROJECT",
            "inbox_all_issues": True,
        },
        "github": {
            "repo_env": "PKB_GITHUB_REPO",
            "inbox_all_issues": True,
        },
        "beads": {
            "cli": "bd",
            "inbox_all": False,
        },
    },
}


def _parse_simple_config(text):
    """Very small indented key:value config parser supporting one level of nesting."""
    result = {}
    stack = [(-1, result)]
    for raw in text.split("\n"):
        if not raw.strip() or raw.strip().startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))
        key, _, value = raw.strip().partition(":")
        key = key.strip()
        value = value.strip()
        while stack and indent <= stack[-1][0]:
            stack.pop()
        parent = stack[-1][1]
        if value == "":
            new_dict = {}
            parent[key] = new_dict
            stack.append((indent, new_dict))
        else:
            lst = _parse_flow_list(value)
            if lst is not None:
                parent[key] = lst
            else:
                v = _parse_scalar(value)
                if isinstance(v, str) and v.lower() in ("true", "false"):
                    v = v.lower() == "true"
                elif isinstance(v, str) and v.isdigit():
                    v = int(v)
                parent[key] = v
    return result


# Keys where `null` is a meaningful value (not a type error): sync_memos.py
# documents `inbox_min_length: null` as "never generate an inbox stub".
NULLABLE_CONFIG_KEYS = {"sync.memos.inbox_min_length"}


def config_problems(text):
    """Human-readable problems found in a config.yml's text, [] if it looks fine.

    The parser above is deliberately lenient (it never raises), so a typo'd key,
    a line missing its colon, or a wrongly-typed value would otherwise be
    silently ignored or silently change behavior. This is what `kb doctor`
    surfaces instead. Checks: lines with no `key: value` shape, unknown keys
    (against DEFAULT_CONFIG), and values whose type differs from the default's.
    """
    problems = []
    for n, raw in enumerate(text.split("\n"), 1):
        stripped = raw.strip()
        if stripped and not stripped.startswith("#") and ":" not in stripped:
            problems.append(f"line {n}: {stripped!r} is not a `key: value` line")
    try:
        parsed = _parse_simple_config(text)
    except Exception as e:  # defensive: the parser is not expected to raise
        return problems + [f"couldn't parse: {e}"]

    def walk(found, default, path):
        for key, value in found.items():
            where = ".".join(path + [key])
            if key not in default:
                problems.append(f"unknown key `{where}` (ignored)")
                continue
            want = default[key]
            if isinstance(want, dict):
                if isinstance(value, dict):
                    walk(value, want, path + [key])
                else:
                    problems.append(f"`{where}` should be a section, got {value!r} (ignored)")
            elif value is None and where in NULLABLE_CONFIG_KEYS:
                continue
            elif isinstance(want, bool) != isinstance(value, bool) or (
                    not isinstance(want, bool) and isinstance(want, int) != isinstance(value, int)):
                problems.append(f"`{where}` should be {type(want).__name__}, got {value!r}")

    walk(parsed, DEFAULT_CONFIG, [])
    return problems


def _deep_merge(base, override):
    """Merge override onto a deep copy of base, recursively for nested dicts.

    Lets a data repo's config.yml override just the keys it cares about
    (e.g. only inbox_triage_days) without losing the rest of DEFAULT_CONFIG,
    such as the sync.* blocks every sync script indexes into directly.

    A deep (not shallow) copy of base is taken so the returned dict never
    shares a nested dict object with DEFAULT_CONFIG -- otherwise an untouched
    sub-dict (e.g. sync.beads, when only inbox_triage_days is overridden)
    would alias the module-level constant, and any future in-place edit of it
    would silently corrupt DEFAULT_CONFIG for the rest of the process.

    If a key that's dict-shaped in `base` (e.g. `sync`) is overridden with a
    non-dict value (e.g. `sync: null` in config.yml), the override is ignored
    for that key rather than replacing the whole structured section -- every
    caller indexes into sync.memos/gitlab/beads directly and would otherwise
    crash on a config typo that was probably meant to mean "leave it alone".
    """
    result = copy.deepcopy(base)
    for key, value in override.items():
        base_value = result.get(key)
        if isinstance(base_value, dict):
            if isinstance(value, dict):
                result[key] = _deep_merge(base_value, value)
            # else: base_value is a structured section -- ignore an
            # incompatible override instead of dropping it.
        else:
            result[key] = value
    return result


def load_config(root=None):
    root = root or get_repo_root()
    path = os.path.join(root, ".pkb", "config.yml")
    if not os.path.exists(path):
        return copy.deepcopy(DEFAULT_CONFIG)
    with open(path, "r", encoding="utf-8") as f:
        text = f.read()
    return _deep_merge(DEFAULT_CONFIG, _parse_simple_config(text))


def load_cursors(root=None):
    root = root or get_repo_root()
    path = os.path.join(root, ".pkb", "cursors.json")
    if not os.path.exists(path):
        return {}
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def save_cursors(cursors, root=None):
    root = root or get_repo_root()
    path = os.path.join(root, ".pkb", "cursors.json")
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(cursors, f, indent=2, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)


def fail(msg):
    print(f"error: {msg}", file=sys.stderr)
    sys.exit(1)


# set by `kb sync all` on each source it runs
SYNC_ALL_ENV = "PKB_SYNC_ALL"


def not_configured(msg):
    """For a sync source with none of its settings: a note under `kb sync all`, an error when
    the source was asked for by name."""
    if os.environ.get(SYNC_ALL_ENV):
        print(f"skipped, not configured: {msg}")
        return
    fail(msg)


# ---------------------------------------------------------------------------
# kb's own machine-local preferences (currently just: editor). Deliberately
# separate from a data repo's .pkb/config.yml -- that file is committed and
# shared across every machine/clone, but which editor to spawn is a per-machine
# preference that has nothing to do with any particular data repo.
# ---------------------------------------------------------------------------

def kb_config_path():
    config_dir = os.path.expanduser(os.environ.get("KB_CONFIG_DIR", "~/.config/kb"))
    return os.path.join(config_dir, "config.json")


def load_kb_config():
    path = kb_config_path()
    if not os.path.exists(path):
        return {}
    try:
        with open(path, "r", encoding="utf-8") as f:
            return json.load(f)
    except (json.JSONDecodeError, OSError):
        return {}


def save_kb_config(data):
    path = kb_config_path()
    os.makedirs(os.path.dirname(path), exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=2, sort_keys=True)
        f.write("\n")
    os.replace(tmp, path)


@contextlib.contextmanager
def kb_config_lock():
    """Hold across loading, changing and saving the preferences, so that writers (CLI commands,
    kb web's threads) take turns instead of dropping each other's changes. Not reentrant."""
    path = kb_config_path()
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with entry_lock(path):
        yield


def split_editor(editor):
    """Tokenize an editor command string into argv parts. Returns None if the
    string is empty/whitespace, or can't be tokenized at all (e.g. unbalanced
    quotes) -- callers should treat that the same as "no editor configured"
    rather than letting shlex.split's ValueError (or an IndexError from
    indexing an empty result) escape as a raw traceback."""
    if not editor or not editor.strip():
        return None
    try:
        parts = shlex.split(editor)
    except ValueError:
        return None
    return parts or None


def resolve_editor_argv(editor):
    """argv to spawn for `editor`, or None if it can't be resolved at all.

    Prefers shlex tokenization so multi-word commands work ('code -w'), but
    falls back to treating the whole string as one literal path when the
    tokenized first word isn't on PATH and the untouched string is itself a
    real path on disk -- handles an editor set to a single path that contains
    a literal space (e.g. a macOS .app bundle path), which shlex would
    otherwise (mis)split into two tokens.
    """
    parts = split_editor(editor)
    if parts is None:
        return None
    if shutil.which(parts[0]) is None and os.path.exists(editor):
        return [editor]
    return parts


def resolve_editor():
    """(editor, source): $EDITOR ("env"), else the saved preference ("saved"),
    else ("", None). Never prompts -- get_editor() builds on this."""
    env_editor = os.environ.get("EDITOR")
    if env_editor:
        return env_editor, "env"
    saved = load_kb_config().get("editor")
    return (saved, "saved") if saved else ("", None)


def set_editor(value):
    """Save `value` as the editor preference, or clear it when blank. Returns
    False (saving nothing) if it can't be parsed as a command."""
    value = (value or "").strip()
    if value and split_editor(value) is None:
        return False
    with kb_config_lock():
        cfg = load_kb_config()
        if value:
            cfg["editor"] = value
        else:
            cfg.pop("editor", None)
        save_kb_config(cfg)
    return True


CHANNELS = ("stable", "beta")


def resolve_channel():
    """(channel, source): $PKB_CLI_CHANNEL ("env"), else the saved preference ("saved"),
    else ("stable", None). Only the binary acts on it; Python kb keeps the setting so that
    one config file serves both."""
    env_channel = os.environ.get("PKB_CLI_CHANNEL")
    if env_channel in CHANNELS:
        return env_channel, "env"
    saved = load_kb_config().get("channel")
    return (saved, "saved") if saved in CHANNELS else ("stable", None)


def set_channel(value):
    """Save `value` ("stable" or "beta") as the channel. False (saving nothing) if it is neither."""
    if value not in CHANNELS:
        return False
    with kb_config_lock():
        cfg = load_kb_config()
        cfg["channel"] = value
        save_kb_config(cfg)
    return True


def get_editor(prompt_if_missing=True):
    """Resolve the editor kb should spawn: $EDITOR, then the persisted
    preference in kb_config_path(), then -- only in a real terminal -- prompt
    for one and save it so this only has to happen once. Returns None if
    nothing is configured and prompting isn't possible or is declined.
    """
    editor, _source = resolve_editor()
    if editor:
        return editor

    if not prompt_if_missing or not is_interactive():
        return None

    print("$EDITOR isn't set. Enter an editor command for kb to use (e.g. vim, nano, 'code -w'),")
    print("or leave blank to skip for now:")
    try:
        editor = input("editor> ").strip()
    except (EOFError, KeyboardInterrupt):
        print()
        return None
    if not editor:
        return None
    if not set_editor(editor):
        print(f"'{editor}' doesn't look like a valid editor command -- not saved.")
        return None

    print(f"saved to {kb_config_path()} -- change it any time with `kb config editor <cmd>`.")
    warn_if_editor_missing(editor)
    return editor


def warn_if_editor_missing(editor):
    """Best-effort PATH check for a just-saved/set editor command. Only a warning,
    never blocks saving -- the shell that later runs kb may have a different PATH
    than this one (e.g. a GUI editor wrapper only present in an interactive shell)."""
    argv = resolve_editor_argv(editor)
    if argv is None:
        return  # unparsable/empty -- cmd_config already rejects this before saving
    exe = argv[0]
    if not shutil.which(exe) and not os.path.exists(exe):
        print(f"note: '{exe}' isn't on PATH right now -- kb will fail to open it until that's fixed.")


@functools.lru_cache(maxsize=None)
def is_interactive():
    """True when there's a terminal to prompt on (stdin and stdout are both ttys)."""
    return sys.stdin.isatty() and sys.stdout.isatty()


def confirm(prompt, default, assume_yes=False):
    """Yes/no prompt. Auto-accepts `default` without asking when `assume_yes` (--yes) is
    set, or when stdin isn't a tty (e.g. a scripted install, where there's no terminal to
    read from) -- so scripted/non-interactive invocations still get a sane, fully-automated
    outcome instead of hanging on input()."""
    if assume_yes or not sys.stdin.isatty():
        return default
    suffix = "Y/n" if default else "y/N"
    try:
        resp = input(f"{prompt} [{suffix}] ").strip().lower()
    except EOFError:
        return default
    if not resp:
        return default
    return resp.startswith("y")


def bd_time(value):
    """bd's RFC 3339 timestamp (or None/'') as an aware datetime, or None. One with no zone (or only a
    date) is local time."""
    if not value:
        return None
    try:
        when = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    return when if when.tzinfo else when.astimezone()


def todo_remind_at(issue):
    """When a bd todo next comes due: its due date, pushed out to the end of a snooze
    that runs past it. None for a closed or undated todo. The one place that rule
    lives -- the desktop reminders, the due label, the phone upload and list order
    all read it, so they can't disagree."""
    if issue.get("status") == "closed":
        return None
    when = bd_time(issue.get("due_at"))
    if issue.get("status") == "deferred":
        until = bd_time(issue.get("defer_until"))
        if until is not None and (when is None or until > when):
            when = until
    return when


def ssl_context():
    """The TLS context for every HTTPS request kb makes.

    With the `system-certs` extra installed, the operating system verifies certificates
    (truststore). Otherwise: Python's default context, plus (on macOS) the certificates in the system
    keychains. TLS-inspecting proxies like Zscaler re-sign traffic with a root CA
    that IT installs in the keychain but that Python's own CA bundle (python.org /
    uv builds) doesn't know, so requests would fail CERTIFICATE_VERIFY_FAILED."""
    import ssl  # deferred: ~4ms to import, and only network commands need it
    try:
        import truststore
    except ImportError:
        pass
    else:
        return truststore.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx = ssl.create_default_context()
    if sys.platform == "darwin":
        keychains = ["/Library/Keychains/System.keychain", "/System/Library/Keychains/SystemRootCertificates.keychain"]
        login = os.path.expanduser("~/Library/Keychains/login.keychain-db")
        if os.path.exists(login):
            keychains.insert(0, login)
        try:
            pem = subprocess.run(["security", "find-certificate", "-a", "-p", *keychains],
                                 capture_output=True, text=True, timeout=10).stdout
            if pem.strip():
                ctx.load_verify_locations(cadata=pem)
        except (OSError, subprocess.SubprocessError, ssl.SSLError):
            pass  # keep the default context
    return ctx


# --- shared by the issue-style sync sources (github, gitlab, beads) ----------------------------

def write_source_mirror(root, source, source_id, title, content, created, updated,
                        existing_paths, all_ids, inbox_all, label=None):
    """Write or refresh the sources/<source>/ mirror for one synced item.

    A source_id already on disk gets its mirror updated in place (title/body/updated
    timestamp) rather than skipped outright -- otherwise an item that changes after its
    first sync (retitled, edited, closed) would leave a permanently stale mirror. The
    inbox stub is only ever created once, on first sight, so this can't reopen something
    already triaged out of inbox. Records the path in `existing_paths`. `label` is the display
    name in the inbox stub (default: `source`). Returns (path, "added" | "updated" | "unchanged")."""
    existing_path = existing_paths.get(source_id)
    if existing_path:
        fm, _ = read_entry(existing_path)
        if fm.get("updated") == updated and fm.get("title") == title:
            return existing_path, "unchanged"
        fm["updated"] = updated
        fm["title"] = title
        write_entry(existing_path, fm, content)
        return existing_path, "updated"

    entry_id = gen_id(all_ids)
    fm = {
        "id": entry_id, "created": created, "updated": updated,
        "type": "source", "extension": "source", "source": source, "source_id": source_id,
        "tags": [], "links": [], "title": title,
    }
    path = os.path.join(root, "sources", source, f"{entry_id}.md")
    write_entry(path, fm, content)
    existing_paths[source_id] = path

    if inbox_all:
        inbox_id = gen_id(all_ids)
        inbox_fm = dict(fm)
        inbox_fm.update({"id": inbox_id, "type": "inbox", "extension": "inbox", "links": [entry_id]})
        inbox_path = os.path.join(root, "inbox", f"{inbox_id}.md")
        write_entry(inbox_path, inbox_fm, f"Synced from {label or source} (see [{entry_id}]).\n\n{content}")

    return path, "added"


def mirror_items(root, source, items, write_one, cursor_key, since, noun="issue"):
    """Write every fetched item via `write_one(item, existing_paths, all_ids)` and advance the
    `cursor_key` cursor to the last item's `updated_at` -- only if all of them were written.
    Prints the one-line summary."""
    if not items:
        print(f"sync_{source}: no new/updated {noun}s")
        return
    existing_paths = existing_source_paths(root, source)
    all_ids = collect_existing_ids(root)
    counts = {"added": 0, "updated": 0, "unchanged": 0}
    last = since
    for item in items:
        try:
            _path, outcome = write_one(item, existing_paths, all_ids)
        except Exception as e:
            fail(f"failed writing {noun} {item.get('title') or '?'!r}: {e} (cursor not advanced)")
        counts[outcome] += 1
        last = item.get("updated_at") or last
    cursors = load_cursors(root)
    cursors.setdefault(source, {})[cursor_key] = last
    save_cursors(cursors, root)
    print(f"sync_{source}: {counts['added']} new, {counts['updated']} updated, cursor advanced to {last}")
