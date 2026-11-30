"""kb web -- local-only web UI server. Stdlib only (no Flask/etc.), matching the
rest of this tool's offline/portable philosophy. Runs in the foreground for as
long as the browser tab needs it -- same one-shot-per-invocation spirit as every
other kb command, just longer-lived. Binds 127.0.0.1 only; never listens on a
network-reachable interface.
"""
import http.server
import io
import json
import mimetypes
import os
import re
import sqlite3
import stat
import sys
import threading
import time
import types
import urllib.request
import webbrowser
from datetime import datetime
from urllib.parse import parse_qs, unquote, urlsplit

from . import __version__
from . import admin
from . import folders
from . import health
from . import index_fts
from . import inbox
from . import journal
from . import notifier
from . import onboarding
from . import pkb_common as pc
from . import pkb_entries
from . import reminders
from . import search
from . import service
from . import sources
from . import todos
from . import updater

WEB_DIR = os.path.join(os.path.dirname(os.path.abspath(__file__)), "templates", "web")

# Top-level dirs kb web is willing to serve raw files from at a root-relative
# path (e.g. /sources/memos/assets/<id>/photo.jpg, written by sync_memos.py's
# attachment sync) -- reuses pkb_common's own list of content dirs rather than
# a separate one, so this can never drift from what the rest of kb considers
# repo content. Deliberately not WEB_DIR (the app's own JS/CSS) and never
# ".pkb" (config, cursors, the FTS index, decrypted-in-memory secrets).
_CONTENT_DIR_PREFIXES = tuple(f"/{d}/" for d in pc.CONTENT_DIRS)

# Hoisted so a video's many small range requests during seeking don't each
# recompile the pattern.
_RANGE_RE = re.compile(r"bytes=(\d*)-(\d*)")
_RANGE_COPY_BLOCK_SIZE = 64 * 1024

# [(method, compiled_path_regex, handler), ...]; handler(h, root, *path_params)
# writes its own response via h.send_json(...). Routes are added with @route as
# the API surface grows.
ROUTES = []


def route(method, path):
    """Register a handler for `method` + `path`. Segments wrapped in {name} are
    captured and passed to the handler as positional args in order, e.g.
    '/api/inbox/{item_id}/promote' -> handler(h, root, item_id)."""
    pattern = re.compile("^" + re.sub(r"{\w+}", r"([^/]+)", path) + "$")
    def deco(fn):
        ROUTES.append((method, pattern, fn))
        return fn
    return deco


_SNIPPET_TITLE_RE = re.compile(r"^#{1,6}\s+\S.*(?:\n+|$)")


def _make_snippet(body, limit=600):
    """Markdown preview of an entry's body for feed/search cards -- like
    usememo's timeline, most notes are short enough to show almost in full,
    rendered with real formatting (lists, bold, code) rather than flattened
    to a plain-text teaser. Only strips the redundant leading '# Title' line
    (the card already shows the title) and truncates on a line/word boundary;
    the client renders whatever markdown survives via the same renderer used
    for the full entry, clamped visually with a fade if it overflows."""
    text = _SNIPPET_TITLE_RE.sub("", (body or "").lstrip("\n"), count=1).lstrip("\n")
    if len(text) <= limit:
        return text.rstrip()
    cut = text[:limit]
    cut = cut.rsplit("\n", 1)[0] if "\n" in cut else cut.rsplit(" ", 1)[0]
    return cut.rstrip() + "…"


_SEARCH_OPERATORS = {"and", "or", "not", "near"}


def _make_excerpt(body, query, width=140):
    """One plain-text line of `body` for a search result, starting a little
    before the first word of `query` found in it (or at the top, when the match
    was in the title or came from semantic ranking)."""
    text = _SNIPPET_TITLE_RE.sub("", (body or "").lstrip("\n"), count=1)
    text = re.sub(r"!?\[([^\]]*)\]\([^)]*\)", r"\1", text)  # links and images -> their text
    text = re.sub(r"(?m)^\s*(?:#{1,6}|>|[-*]|\d+\.)\s+(?:\[[ xX]\]\s+)?", "", text)  # line markers
    text = re.sub(r"(?m)^\s*(?:```.*|[|:\s-]*-{3,}[|:\s-]*)$", "", text)  # fences, table rules
    text = " ".join(re.sub(r"[`|]|\*\*", " ", text).split())
    lowered = text.lower()
    hits = [lowered.find(term) for term in re.findall(r"\w+", query.lower()) if term not in _SEARCH_OPERATORS]
    at = min((h for h in hits if h >= 0), default=0)
    start = text.rfind(" ", 0, max(0, at - 40)) + 1 if at > 40 else 0
    cut = text[start:start + width]
    if start + width < len(text) and " " in cut:
        cut = cut.rsplit(" ", 1)[0] + "…"
    return ("…" if start else "") + cut


class _StdoutRouter:
    """sys.stdout stand-in that sends each thread's prints to that thread's own
    capture buffer, and everything else to the real stream. contextlib's
    redirect_stdout swaps the one process-global sys.stdout, so on this
    threading server two requests capturing at once would steal each other's
    output. Installed only while at least one capture is running."""

    def __init__(self):
        self._lock = threading.Lock()
        self._depth = 0
        self._real = None
        self._local = threading.local()

    def write(self, text):
        buf = getattr(self._local, "buf", None)
        return (self._real if buf is None else buf).write(text)

    def isatty(self):
        # captured output goes to the browser: no color codes, even with kb web in a terminal
        return getattr(self._local, "buf", None) is None and self._real.isatty()

    def __getattr__(self, name):  # flush, encoding, ... -> the real stream
        return getattr(self._real, name)

    def capture(self, fn, *a, **kw):
        buf = io.StringIO()
        with self._lock:
            if self._depth == 0:
                self._real = sys.stdout
                sys.stdout = self
            self._depth += 1
        self._local.buf = buf
        try:
            rc = fn(*a, **kw)
        finally:
            self._local.buf = None
            with self._lock:
                self._depth -= 1
                if self._depth == 0:
                    sys.stdout = self._real
        return rc, buf.getvalue().strip()


_STDOUT = _StdoutRouter()


def _capture_stdout(fn, *a, **kw):
    """Run `fn`, capturing whatever it prints instead of letting it hit kb
    web's own stdout. Several kb internals (inbox promote/redirect/discard)
    only communicate their result via a print() -- this lets the web layer
    reuse them as-is instead of duplicating their logic just to get a
    structured return value."""
    return _STDOUT.capture(fn, *a, **kw)


@route("GET", "/api/health")
def api_health(h, root):
    h.send_json({"ok": True, "root": root})


@route("POST", "/api/capture")
def api_capture(h, root):
    """Quick-capture: append `text` to today's journal entry -- the same thing
    `kb journal -m TEXT` does on the command line, reused via journal_append()."""
    payload = h.read_json()
    text = (payload.get("text") or "").strip()
    if not text:
        h.send_json({"error": "empty"}, status=400)
        return
    result = journal.journal_append(root, datetime.now().date(), text)
    if result is None:
        h.send_json({"error": "empty"}, status=400)
        return
    h.send_json(result, status=201)


@route("GET", "/api/search")
def api_search(h, root):
    """Relevance-ranked search, reusing cli.py's search_entries() -- the same
    query `kb search --json` runs. ?q= is required; ?type=, ?tag=, ?all=1 and
    ?project= mirror the CLI's --type/--tag/--all/--project flags."""
    query = (h.query.get("q", [""])[0] or "").strip()
    if not query:
        h.send_json({"error": "missing ?q="}, status=400)
        return

    entry_type = h.query.get("type", [None])[0]
    tag = h.query.get("tag", [None])[0]
    include_all = h.query.get("all", ["0"])[0] in ("1", "true")
    only = h.query.get("project", [None])[0]
    pages = []
    if not tag:
        pages = [
            {"id": p["id"], "title": p["title"], "type": p["type"] or "doc", "path": p["path"],
             "project": p["project"], "excerpt": _make_excerpt(p["body"], query)}
            for p in folders.search(query, only, entry_type)
        ]
    if only:
        h.send_json({"items": pages})
        return

    try:
        rows = search.search_entries(root, query, entry_type=entry_type, tag=tag,
                                     include_all=include_all)
    except index_fts.IndexCorrupt as e:
        h.send_json({"error": str(e)}, status=503)
        return
    except sqlite3.OperationalError as e:
        h.send_json({"error": str(e)}, status=400)
        return
    if rows is None and not pages:
        h.send_json({"error": "no search index found -- run `kb index` first"}, status=503)
        return
    rows = rows or []

    # search_entries() already ranked+joined everything it needs from fts, but
    # its row shape is shared with the CLI's plain-text output -- fetching
    # bodies here instead of widening that shared query keeps this snippet
    # concern purely a kb web thing.
    db_path = os.path.join(root, ".pkb", "fts.db")
    ids = [r[0] for r in rows]
    bodies = {}
    if ids:
        conn = sqlite3.connect(db_path)
        placeholders = ",".join("?" for _ in ids)
        bodies = dict(conn.execute(
            f"SELECT id, body FROM fts WHERE id IN ({placeholders})", ids
        ).fetchall())
        conn.close()

    notes = [
        {"id": r[0], "title": r[1], "type": r[2], "path": r[3],
         "snippet": _make_snippet(bodies.get(r[0])), "excerpt": _make_excerpt(bodies.get(r[0]), query)}
        for r in rows
    ]
    h.send_json({"items": folders.interleave(notes, pages)})


# ---------- added folders (kb folders): documentation read in place ----------
# Changing the list goes through the same functions as `kb folders`; nothing in a folder is written.

def _folder_reply(h, result, error_status=404):
    h.send_json(result, status=error_status if "error" in result else 200)


def _folder_path(h, key, payload):
    """The directory named by `key` in the request body, with ~ expanded, or None after replying 400.
    A relative path would mean wherever the server happens to be running, so it is refused."""
    value = payload.get(key)
    path = os.path.expanduser(value.strip()) if isinstance(value, str) else ""
    if os.path.isabs(path):
        return path
    h.send_json({"error": "give a full path, or one starting with ~/"}, status=400)
    return None


def _folder_change_by_path(h, fn):
    path = _folder_path(h, "path", h.read_json() or {})
    if path is not None:
        _folder_reply(h, fn(path), error_status=400)


def _query_path(h):
    return h.query.get("path", [""])[0]


@route("GET", "/api/folders")
def api_folders(h, root):
    _folder_reply(h, {"items": folders.folder_summaries(), "ignored": folders.list_ignored()})


@route("POST", "/api/folders")
def api_folder_add(h, root):
    """`kb folders add`."""
    payload = h.read_json() or {}
    path = _folder_path(h, "path", payload)
    if path is None:
        return
    name = payload.get("name")
    name = name.strip() if isinstance(name, str) else ""
    _folder_reply(h, folders.add_folder(path, name or None), error_status=400)


@route("POST", "/api/folders/scan")
def api_folder_scan(h, root):
    """`kb folders scan`: lists only. A POST so that other sites can't have this machine searched."""
    directory = _folder_path(h, "directory", h.read_json() or {})
    if directory is None:
        return
    _folder_reply(h, folders.scan(directory), error_status=400)


@route("POST", "/api/folders/ignore")
def api_folder_ignore(h, root):
    _folder_change_by_path(h, folders.ignore_folder)


@route("POST", "/api/folders/unignore")
def api_folder_unignore(h, root):
    _folder_change_by_path(h, folders.unignore_folder)


@route("DELETE", "/api/folders/{name}")
def api_folder_remove(h, root, name):
    """`kb folders rm`: takes a folder off the list; its files are untouched."""
    _folder_reply(h, folders.remove_folder(unquote(name)), error_status=400)


@route("GET", "/api/folders/{name}")
def api_folder(h, root, name):
    result = folders.folder_pages(unquote(name))
    for page in result.get("pages", []):
        del page["file"]
    _folder_reply(h, result)


@route("GET", "/api/folders/{name}/page")
def api_folder_page(h, root, name):
    _folder_reply(h, folders.get_page(unquote(name), _query_path(h)))


@route("GET", "/api/folders/{name}/file")
def api_folder_file(h, root, name):
    """An image or video a page refers to, from inside its folder."""
    path = folders.media_path(unquote(name), _query_path(h))
    if path is None:
        h.send_json({"error": "not found"}, status=404)
        return
    base = folders.get_folder(unquote(name))["path"]
    # an SVG opened by itself could run script as this page: sandbox whatever is served
    h._serve_file("/" + os.path.relpath(path, base), base, {
        "Content-Security-Policy": "sandbox; default-src 'none'; style-src 'unsafe-inline'",
        "X-Content-Type-Options": "nosniff",
    })


@route("POST", "/api/folders/{name}/open")
def api_folder_open(h, root, name):
    """Open a page's file on this machine, in a windowed editor or the system's default."""
    path = (h.read_json() or {}).get("path") or ""
    _folder_reply(h, folders.open_page(unquote(name), path))


@route("GET", "/api/feed")
def api_feed(h, root):
    """Reverse-chronological feed over everything in the index (journal entries
    and core content alike), the same `files` table `kb search` reads from,
    except beads-sourced items -- TODO-tracking noise that already has a home
    via `kb todo`/`bd`, so it's excluded unconditionally rather than left to
    ?type=/?tag= filtering. Cursor-paginated on `created` (?before=<ISO
    created>), optionally filtered by ?tag= and/or ?type= -- the latter is how
    the feed's type chips browse the repo without needing a search term."""
    db_path = os.path.join(root, ".pkb", "fts.db")
    if not os.path.exists(db_path):
        h.send_json({"error": "no search index found -- run `kb index` first"}, status=503)
        return

    limit = min(int(h.query.get("limit", ["20"])[0]), 100)
    before = h.query.get("before", [None])[0]
    tag = h.query.get("tag", [None])[0]
    entry_type = h.query.get("type", [None])[0]

    where, params = [], []
    # beads-sourced items are TODO-tracking noise, not stream-worthy content --
    # they already have a home via `kb todo`/`bd` (see sync_beads.py's inbox_all
    # default for the same reasoning applied to inbox stubs).
    where.append("IFNULL(f.source, '') != 'beads'")
    if before:
        where.append("f.created < ?")
        params.append(before)
    if tag:
        where.append("(' ' || f.tags || ' ') LIKE ?")
        params.append(f"% {tag} %")
    if entry_type:
        where.append("f.type = ?")
        params.append(entry_type)
    clause = f"WHERE {' AND '.join(where)}" if where else ""

    conn = sqlite3.connect(db_path)
    rows = conn.execute(
        f"""SELECT f.id, f.title, f.type, f.path, f.created, f.updated, f.tags, fts.body
            FROM files f JOIN fts ON fts.id = f.id
            {clause} ORDER BY f.created DESC LIMIT ?""",
        params + [limit],
    ).fetchall()
    conn.close()

    items = [
        {
            "id": r[0], "title": r[1], "type": r[2], "path": r[3],
            "created": r[4], "updated": r[5],
            "tags": [t for t in (r[6] or "").split(" ") if t],
            "snippet": _make_snippet(r[7]),
        }
        for r in rows
    ]
    next_cursor = items[-1]["created"] if len(items) == limit else None
    h.send_json({"items": items, "next": next_cursor})


@route("GET", "/api/tags")
def api_tags(h, root):
    """Every tag used anywhere in the repo, for the tag editor's autocomplete
    -- reuses the same listing `kb tag add` offers through fzf."""
    h.send_json({"tags": pkb_entries._all_tags(root)})


@route("GET", "/api/entries")
def api_entries_list(h, root):
    """Every entry's id/title/type, for the link editor's autocomplete -- reuses
    the same listing `kb link add`'s fzf picker is built from. ?exclude=<id>
    drops one id (the entry being edited, so it can't link to itself)."""
    exclude = h.query.get("exclude", [None])[0]
    entries = pkb_entries._iter_all_entries(root)
    h.send_json({"items": [
        {"id": e["id"], "title": e["title"], "type": e["type"]}
        for e in entries if e["id"] != exclude
    ]})


@route("POST", "/api/entries")
def api_entry_create(h, root):
    """Create a new core-content entry directly -- the web equivalent of
    `kb new <type> "<title>"`, without the capture-then-promote-from-inbox
    detour. Reuses entry_new(), same as cmd_new does on the CLI side."""
    payload = h.read_json()
    title = (payload.get("title") or "").strip()
    if not title:
        h.send_json({"error": "title is required"}, status=400)
        return
    result = pkb_entries.entry_new(root, payload.get("type"), title,
                           tags=payload.get("tags"), links=payload.get("links"),
                           body=payload.get("body"))
    if "error" in result:
        h.send_json(result, status=400)
        return
    h.send_json({"id": result["id"], "path": os.path.relpath(result["path"], root)}, status=201)


@route("GET", "/api/entries/{entry_id}")
def api_entry_show(h, root, entry_id):
    found = pkb_entries._find_entry(root, entry_id)
    if found is None:
        h.send_json({"error": f"no entry with id '{entry_id}'"}, status=404)
        return
    path, fm, body = found
    # Lets the UI grey out editing and point at the upstream source before the
    # user ever tries a PATCH (which would 409 anyway -- see api_error_status).
    readonly = pkb_entries._readonly_source_info(path, body)
    readonly_info = {"label": readonly[0], "url": readonly[1]} if readonly else None
    h.send_json({"id": entry_id, "path": os.path.relpath(path, root), "frontmatter": fm, "body": body,
                 "readonly": readonly_info})


@route("GET", "/api/entries/{entry_id}/links")
def api_entry_links(h, root, entry_id):
    rc, message = _capture_stdout(pkb_entries.show_links, root, entry_id, json_out=True)
    if rc != 0:
        h.send_json({"error": f"no entry with id '{entry_id}'"}, status=404)
        return
    h.send_json(json.loads(message))


# A mutator's error result is always a dict with an "error" key -- checking
# for that key (rather than "is this a dict") also works for entry_update_content,
# whose *success* result is a dict too ({"title", "body"}, no "error" key).
def _mutation_error(result):
    return isinstance(result, dict) and "error" in result


# 409 (not 400): a readonly rejection isn't a bad request -- the request was
# well-formed, the entry just refuses that kind of write, same reasoning as
# an HTTP conflict on a locked resource. Any other dict error (e.g. unknown
# link target id) is a genuine 400.
def _mutation_error_status(result):
    return 409 if result.get("readonly") else 400


@route("PATCH", "/api/entries/{entry_id}/tags")
def api_entry_tags_patch(h, root, entry_id):
    payload = h.read_json()
    result = pkb_entries.entry_set_tags(root, entry_id, add=payload.get("add"), rm=payload.get("rm"))
    if result is None:
        h.send_json({"error": f"no entry with id '{entry_id}'"}, status=404)
        return
    if _mutation_error(result):
        h.send_json(result, status=_mutation_error_status(result))
        return
    h.send_json({"tags": result})


@route("PATCH", "/api/entries/{entry_id}/links")
def api_entry_links_patch(h, root, entry_id):
    payload = h.read_json()
    result = pkb_entries.entry_set_links(root, entry_id, add=payload.get("add"), rm=payload.get("rm"))
    if result is None:
        h.send_json({"error": f"no entry with id '{entry_id}'"}, status=404)
        return
    if _mutation_error(result):
        h.send_json(result, status=_mutation_error_status(result))
        return
    h.send_json({"links": result})


@route("PATCH", "/api/entries/{entry_id}")
def api_entry_content_patch(h, root, entry_id):
    payload = h.read_json()
    result = pkb_entries.entry_update_content(root, entry_id, title=payload.get("title"), body=payload.get("body"))
    if result is None:
        h.send_json({"error": f"no entry with id '{entry_id}'"}, status=404)
        return
    if _mutation_error(result):
        h.send_json(result, status=_mutation_error_status(result))
        return
    h.send_json(result)


@route("GET", "/api/inbox")
def api_inbox_list(h, root):
    h.send_json({"items": pkb_entries.inbox_list(root)})


@route("POST", "/api/inbox/{item_id}/promote")
def api_inbox_promote(h, root, item_id):
    target_type = (h.read_json() or {}).get("type")
    if target_type not in pc.CORE_TYPES:
        h.send_json({"error": f"type must be one of {list(pc.CORE_TYPES)}"}, status=400)
        return
    found = inbox.find(os.path.join(root, "inbox"), item_id)
    if found is None:
        h.send_json({"error": f"no inbox item with id '{item_id}'"}, status=404)
        return
    path, fm, body = found
    _, message = _capture_stdout(inbox.promote, root, path, fm, body, target_type)
    h.send_json({"message": message})


@route("POST", "/api/inbox/{item_id}/redirect")
def api_inbox_redirect(h, root, item_id):
    found = inbox.find(os.path.join(root, "inbox"), item_id)
    if found is None:
        h.send_json({"error": f"no inbox item with id '{item_id}'"}, status=404)
        return
    path, fm, body = found
    _, message = _capture_stdout(inbox.redirect, root, path, fm, body)
    h.send_json({"message": message})


@route("DELETE", "/api/inbox/{item_id}")
def api_inbox_discard(h, root, item_id):
    found = inbox.find(os.path.join(root, "inbox"), item_id)
    if found is None:
        h.send_json({"error": f"no inbox item with id '{item_id}'"}, status=404)
        return
    path, _fm, _body = found
    _, message = _capture_stdout(inbox.discard, root, path)
    h.send_json({"message": message})


@route("GET", "/api/todo")
def api_todo_list(h, root):
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    include_all = h.query.get("all", ["0"])[0] in ("1", "true")
    try:
        issues = todos.bd_list(root, include_all=include_all)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"items": issues})


@route("POST", "/api/todo")
def api_todo_create(h, root):
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    payload = h.read_json()
    title = (payload.get("title") or "").strip()
    if not title:
        h.send_json({"error": "missing title"}, status=400)
        return
    try:
        message = todos.bd_create(
            root, title, description=payload.get("description"),
            priority=str(payload.get("priority", "2")),
            issue_type=payload.get("type", "task"), labels=payload.get("labels"),
            due=(payload.get("due") or "").strip() or None,
        )
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message}, status=201)


@route("PATCH", "/api/todo/{issue_id}")
def api_todo_update(h, root, issue_id):
    """Edit priority/type/description/assignee/due date, or add/remove one label, on
    an existing todo -- the fields bd_create sets at creation time but
    bd_action's show/close/comment/reopen never touch. due="" clears the due date."""
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    payload = h.read_json() or {}
    priority = payload.get("priority")
    issue_type = payload.get("type")
    description = payload.get("description")
    assignee = payload.get("assignee")
    add_label = payload.get("add_label")
    remove_label = payload.get("remove_label")
    due = payload.get("due")
    if not any([priority is not None, issue_type is not None, description is not None,
                assignee is not None, add_label, remove_label, due is not None]):
        h.send_json({"error": "nothing to update"}, status=400)
        return
    try:
        message = todos.bd_update(root, issue_id, priority=priority, issue_type=issue_type,
                                description=description, assignee=assignee,
                                add_label=add_label, remove_label=remove_label, due=due)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message})


@route("DELETE", "/api/todo/{issue_id}")
def api_todo_delete(h, root, issue_id):
    """Permanently delete a todo. Requires the caller to echo the issue id back
    as `confirm` -- deletion is irreversible, so a stray DELETE (a typo'd
    script, a forgotten confirm dialog) can't take it out by accident."""
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    payload = h.read_json() or {}
    if payload.get("confirm") != issue_id:
        h.send_json({"error": "confirmation required"}, status=400)
        return
    try:
        message = todos.bd_delete(root, issue_id)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message})


@route("GET", "/api/todo/{issue_id}/deps")
def api_todo_deps(h, root, issue_id):
    """Both directions at once: what this issue is blocked by (down) and what
    it blocks (up) -- the modal wants both whenever it opens, not one at a time."""
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    try:
        blocked_by = todos.bd_deps(root, issue_id, direction="down")
        blocks = todos.bd_deps(root, issue_id, direction="up")
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"blocked_by": blocked_by, "blocks": blocks})


@route("POST", "/api/todo/{issue_id}/deps")
def api_todo_deps_add(h, root, issue_id):
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    payload = h.read_json() or {}
    target_id = (payload.get("target_id") or "").strip()
    direction = payload.get("direction")
    if not target_id or direction not in ("blocked_by", "blocks"):
        h.send_json({"error": "need target_id and direction ('blocked_by' or 'blocks')"}, status=400)
        return
    from_id, to_id = (issue_id, target_id) if direction == "blocked_by" else (target_id, issue_id)
    try:
        message = todos.bd_dep_add(root, from_id, to_id)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message}, status=201)


@route("DELETE", "/api/todo/{issue_id}/deps/{target_id}")
def api_todo_deps_remove(h, root, issue_id, target_id):
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    direction = h.query.get("direction", [""])[0]
    if direction not in ("blocked_by", "blocks"):
        h.send_json({"error": "need ?direction=blocked_by or ?direction=blocks"}, status=400)
        return
    from_id, to_id = (issue_id, target_id) if direction == "blocked_by" else (target_id, issue_id)
    try:
        message = todos.bd_dep_remove(root, from_id, to_id)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message})


@route("POST", "/api/todo/{issue_id}/{action}")
def api_todo_action(h, root, issue_id, action):
    if action not in ("show", "close", "comment", "reopen", "snooze", "unsnooze"):
        h.send_json({"error": f"unknown action '{action}'"}, status=404)
        return
    if not todos.bd_available():
        h.send_json({"error": "bd CLI not found"}, status=503)
        return
    if action in ("snooze", "unsnooze"):
        until = ((h.read_json() or {}).get("until") or "").strip() if action == "snooze" else None
        if action == "snooze" and not until:
            h.send_json({"error": "missing until"}, status=400)
            return
        try:
            message = todos.bd_snooze(root, issue_id, until) if action == "snooze" else todos.bd_unsnooze(root, issue_id)
        except RuntimeError as e:
            h.send_json({"error": str(e)}, status=502)
            return
        h.send_json({"message": message})
        return
    comment_text = None
    if action == "comment":
        comment_text = (h.read_json() or {}).get("text", "").strip()
        if not comment_text:
            h.send_json({"error": "missing text"}, status=400)
            return
    try:
        message = todos.bd_action(root, action, issue_id, comment_text=comment_text)
    except RuntimeError as e:
        h.send_json({"error": str(e)}, status=502)
        return
    h.send_json({"message": message})


# ---------- admin ----------
# Everything here calls straight through to the same cmd_* functions the CLI
# uses, via a throwaway argparse.Namespace stand-in -- not custom subprocess
# plumbing -- so kb web can never drift from what `kb index`/`kb validate`/
# `kb sync`/`kb doctor`/`kb update`/`kb setup`/... actually do. Those commands
# shell out to sibling scripts, but capture+print their output (rather than
# inheriting stdio) specifically so _capture_stdout can grab it here and return
# it in the JSON response -- otherwise it would only ever reach the terminal kb
# web happens to be running in, which, launched from a launchd plist, has no
# terminal anyone can see.
#
# Admin tasks are heavy and touch shared state (the index, git, brew, the installed
# kb), so only one runs at a time; a second request gets a 409 instead of racing it.

_ADMIN_LOCK = threading.Lock()


def _admin_task(h, fn, *args, extra=None):
    """Run `fn(*args)` under the admin lock with its stdout captured, and send
    {ok, output, **extra}. `fn` returns a returncode, or (returncode, info) --
    `extra` may then be a callable taking `info` and returning more fields. SystemExit (e.g. pc.get_repo_root() finding no data
    repo) is reported as an error instead of silently killing the handler thread."""
    if not _ADMIN_LOCK.acquire(blocking=False):
        h.send_json({"ok": False, "error": "another admin task is still running"}, status=409)
        return None
    status, rc = 200, None
    try:
        try:
            result, output = _capture_stdout(fn, *args)
        except SystemExit as e:
            status = 500
            payload = {"ok": False, "error": str(e.code) if isinstance(e.code, str) else "command exited"}
        else:
            rc, info = result if isinstance(result, tuple) else (result, None)
            payload = {"ok": rc in (0, None), "output": output}
            payload.update(extra(info) if callable(extra) else (extra or {}))
    finally:
        # released before the response goes out: a client that sees the response (or polls `busy`)
        # and immediately starts another task must not be told the last one is still running
        _ADMIN_LOCK.release()
    h.send_json(payload, status=status)
    return rc


@route("POST", "/api/index")
def api_index(h, root):
    args = types.SimpleNamespace(full=bool((h.read_json() or {}).get("full")))
    _admin_task(h, admin.cmd_index, args)


@route("POST", "/api/validate")
def api_validate(h, root):
    _admin_task(h, admin.cmd_validate, types.SimpleNamespace())


@route("POST", "/api/sync")
def api_sync(h, root):
    source = (h.read_json() or {}).get("source", "all")
    # derived from discover_sync_sources() (not a hardcoded list) so a new
    # sync_<name>.py script is immediately syncable from the web UI too
    if source not in (*sources.discover_sync_sources().keys(), "all"):
        h.send_json({"error": f"unknown source '{source}'"}, status=400)
        return
    args = types.SimpleNamespace(source=None if source == "all" else source)
    _admin_task(h, admin.cmd_sync, args)


@route("GET", "/api/doctor")
def api_doctor(h, root):
    _admin_task(h, health.cmd_doctor, types.SimpleNamespace())


@route("GET", "/api/admin/triage")
def api_admin_triage(h, root):
    _admin_task(h, admin.cmd_triage, types.SimpleNamespace(json=False))


@route("GET", "/api/admin/journal-months")
def api_admin_journal_months(h, root):
    h.send_json({"months": journal.journal_months(root)})


@route("POST", "/api/admin/rollup")
def api_admin_rollup(h, root):
    """`kb journal rollup [MONTH]` -- blank/absent month means last month."""
    month = ((h.read_json() or {}).get("month") or "").strip() or None
    if month and not re.fullmatch(r"\d{4}-\d{2}", month):
        h.send_json({"error": "month must be YYYY-MM"}, status=400)
        return
    _admin_task(h, journal.journal_rollup, root, month)


@route("POST", "/api/admin/setup")
def api_admin_setup(h, root):
    """`kb setup --yes` -- idempotent, so re-running it is how the pre-commit
    hook, index, bd store and optional tools get repaired after an update."""
    _admin_task(h, onboarding.cmd_setup, types.SimpleNamespace(yes=True))


@route("GET", "/api/admin/update")
def api_admin_update_check(h, root):
    """Whether a newer kb exists -- the one admin read that touches the network
    (`kb update --check`'s structured form), so it's only called on demand."""
    h.send_json(updater.update_info())


@route("POST", "/api/admin/update")
def api_admin_update(h, root):
    """`kb update`. Reinstalling kb under a running `kb web` service means the
    service refresh would restart this very process mid-request, so it's
    deferred (apply_update only reports that new code went in) and scheduled
    after the response goes out; the client waits for the server to come back."""

    def schedule_refresh(updated):
        services = service.service_info() if updated else {"supported": False}
        scheduled = services["supported"] and (services["web"]["installed"] or services["sync"]["installed"])
        if scheduled:
            updater.schedule_kb_command("service", "refresh")
        return {"restart_scheduled": bool(scheduled)}

    _admin_task(h, lambda: updater.apply_update(capture=True, defer_refresh=True), extra=schedule_refresh)


@route("GET", "/api/admin/services")
def api_admin_services(h, root):
    h.send_json(service.service_info())


@route("POST", "/api/admin/services/{name}/{action}")
def api_admin_service_action(h, root, name, action):
    """install/uninstall/refresh the login services behind `kb service` (web) and
    `kb sync-service` (sync). Actions that would stop or restart the service kb
    web is itself running under go through schedule_kb_command; installing the web
    service is left to the CLI -- by the time this page is open it's already
    running, and a second one would just fight it for the port."""
    payload = h.read_json() or {}
    if name not in ("web", "sync") or action not in ("install", "uninstall", "refresh"):
        h.send_json({"error": f"no such service action: {name} {action}"}, status=404)
        return
    services = service.service_info()
    if not services["supported"]:
        h.send_json({"error": f"services aren't supported on {sys.platform}"}, status=400)
        return
    if name == "web" and action == "install":
        h.send_json({"error": "run `kb service install` from a terminal -- this server is already running"},
                    status=400)
        return
    if name == "web":  # refresh / uninstall of the service this server runs under
        if not services["web"]["installed"]:
            h.send_json({"error": "the web service isn't installed"}, status=400)
            return
        updater.schedule_kb_command("service", action)
        h.send_json({"ok": True, "output": "", "restart_scheduled": True})
        return
    if action == "refresh":
        h.send_json({"error": "scheduled sync has nothing to refresh -- reinstall it instead"}, status=400)
        return
    interval = None
    if action == "install":
        try:
            interval = int(payload.get("interval_minutes", 60))
        except (TypeError, ValueError):
            interval = 0
        if not 1 <= interval <= 10080:
            h.send_json({"error": "interval_minutes must be between 1 and 10080"}, status=400)
            return
    args = types.SimpleNamespace(action=action, interval_minutes=interval, repo=root)
    _admin_task(h, service.cmd_sync_service, args)


@route("GET", "/api/admin/reminders")
def api_admin_reminders(h, root):
    """State of the TODO reminder timer and, on macOS, the "kb reminders" notifier's
    notification permission. Read-only: never prompts or posts a notification."""
    h.send_json(reminders.reminders_info())


@route("POST", "/api/admin/reminders/{action}")
def api_admin_reminders_action(h, root, action):
    """install/uninstall the reminder timer, send a test notification, or open the
    System Settings pane where the person allows notifications. Each is a button
    click: nothing here runs on its own."""
    if action not in ("install", "uninstall", "test", "open-settings"):
        h.send_json({"error": f"no such reminders action: {action}"}, status=404)
        return
    info = reminders.reminders_info()
    if not info["supported"]:
        h.send_json({"error": f"reminders aren't supported on {sys.platform}"}, status=400)
        return
    if action == "test":
        ok, message = notifier.send_test_notification()
        h.send_json({"ok": ok, "message": message, "reminders": reminders.reminders_info()})
        return
    if action == "open-settings":
        if info["kind"] != "launchd":
            h.send_json({"error": "System Settings only exists on macOS"}, status=400)
            return
        if not notifier.open_notification_settings(force=True):
            h.send_json({"error": "couldn't open System Settings"}, status=502)
            return
        h.send_json({"ok": True})
        return
    if action == "uninstall":
        _admin_task(h, reminders.reminders_uninstall, info["kind"])
        return
    payload = h.read_json() or {}
    try:
        interval = int(payload.get("interval_minutes", 5))
    except (TypeError, ValueError):
        interval = 0
    if not 1 <= interval <= 10080:
        h.send_json({"error": "interval_minutes must be between 1 and 10080"}, status=400)
        return

    def install():
        rc, notifications_ok, message = reminders.reminders_install(root, interval)
        if message:
            print(message)
        return rc, notifications_ok

    _admin_task(h, install, extra=lambda notifications_ok: {"notifications_ok": bool(notifications_ok)})


def _editor_config():
    editor, source = pc.resolve_editor()
    return {"editor": editor, "saved": pc.load_kb_config().get("editor", ""), "source": source}


@route("GET", "/api/admin/config")
def api_admin_config(h, root):
    h.send_json(_editor_config())


@route("PATCH", "/api/admin/config")
def api_admin_config_set(h, root):
    """Set (or, with a blank value, clear) kb's machine-local editor preference --
    the one key `kb config` has."""
    editor = ((h.read_json() or {}).get("editor") or "").strip()
    if not pc.set_editor(editor):
        h.send_json({"error": f"'{editor}' doesn't look like a usable editor command"}, status=400)
        return
    h.send_json(_editor_config())


@route("GET", "/api/admin/status")
def api_admin_status(h, root):
    """Structured health snapshot -- the same read-only checks `kb doctor`
    reports, as data instead of printed text, plus inbox/todo counts, push
    status, version and the available sync sources. Cheap enough (a few
    file/sqlite checks, no network) that the web UI polls this on a timer to
    surface "needs attention" without anyone opening Manage and clicking Doctor
    themselves."""
    push = health.push_status(root)
    ok, todo = health.doctor_checks(root, push=push)
    inbox_count = len(pkb_entries.inbox_list(root))
    todo_open_count = None
    if todos.bd_available():
        try:
            todo_open_count = len(todos.bd_list(root))
        except RuntimeError:
            todo_open_count = None
    h.send_json({
        "ok": ok, "todo": todo,
        "inbox_count": inbox_count, "todo_open_count": todo_open_count,
        "needs_attention": bool(todo),
        "push": push,
        "version": __version__,
        "root": root,
        "sources": list(sources.discover_sync_sources().keys()),
        "busy": _ADMIN_LOCK.locked(),
    })


@route("GET", "/api/events")
def api_events(h, root):
    """Server-Sent Events stream so open tabs learn about new data (a sync
    from another process, an edit from another tab) without polling the
    content endpoints themselves. Sends a `version` event -- fts.db's
    modification time and size -- on connecting and whenever that moves. The
    client reloads its lists when the version differs from the last one it
    saw, which also covers whatever changed while it was disconnected."""
    db_path = os.path.join(root, ".pkb", "fts.db")
    if not os.path.exists(db_path):
        h.send_json({"error": "no search index found -- run `kb index` first"}, status=503)
        return

    h.send_response(200)
    h.send_header("Content-Type", "text/event-stream")
    h.send_header("Cache-Control", "no-cache")
    h.send_header("Connection", "keep-alive")
    h.end_headers()

    sent = None
    try:
        while True:
            try:
                st = os.stat(db_path)
                version = f"{st.st_mtime_ns}-{st.st_size}"
            except FileNotFoundError:
                version = sent  # being rebuilt: report it once it's back
            if version != sent:
                sent = version
                h.wfile.write(f"event: version\ndata: {version}\n\n".encode())
            else:
                h.wfile.write(b": ping\n\n")  # comment line -- also how a closed tab is noticed
            h.wfile.flush()
            time.sleep(2)
    except OSError:
        pass  # client navigated away or closed the tab (covers BrokenPipeError/ConnectionResetError, both subclasses)


@route("POST", "/api/push")
def api_push(h, root):
    """Push whatever auto-commit has accumulated to the data repo's upstream --
    the web equivalent of `kb push`. Reuses git_push() directly (not cmd_push,
    which prints to stdout) since there's no terminal to print into here."""
    ok, message = pc.git_push(root)
    h.send_json({"ok": ok, "message": message})


class Handler(http.server.BaseHTTPRequestHandler):
    root = None  # set by serve() before the server starts handling requests

    def log_message(self, fmt, *args):
        pass  # kb web stays quiet on stdout; add real logging if this needs debugging later

    def send_response(self, code, message=None):
        # Tracks whether a response has already gone out on this request, so
        # _dispatch knows not to attempt a second status line if a handler
        # throws after it's started streaming (e.g. /api/events mid-stream) --
        # a plain request/response handler never gets far enough to hit this.
        self._response_started = True
        super().send_response(code, message)

    def send_json(self, payload, status=200):
        body = json.dumps(payload).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def read_json(self):
        length = int(self.headers.get("Content-Length", 0))
        if not length:
            return {}
        raw = self.rfile.read(length)
        try:
            return json.loads(raw)
        except json.JSONDecodeError:
            return {}

    def do_GET(self):
        self._dispatch("GET")

    def do_POST(self):
        self._dispatch("POST")

    def do_PATCH(self):
        self._dispatch("PATCH")

    def do_DELETE(self):
        self._dispatch("DELETE")

    def _dispatch(self, method):
        parsed = urlsplit(self.path)
        path = parsed.path
        self.query = parse_qs(parsed.query)
        self._response_started = False
        # before anything is read or served, so no route can forget it
        if not self._local_host():
            self.send_json({"error": "refused: open kb web by its 127.0.0.1 address"}, status=403)
            return
        if method != "GET" and not self._same_origin():
            self.send_json({"error": "cross-origin request refused"}, status=403)
            return
        for route_method, pattern, handler in ROUTES:
            if route_method != method:
                continue
            match = pattern.match(path)
            if match:
                try:
                    handler(self, self.root, *match.groups())
                except Exception as e:
                    if self._response_started:
                        return  # already streaming a response -- can't send a second status line
                    self.send_json({"error": str(e)}, status=500)
                return
        if method == "GET":
            self._serve_static(path)
            return
        self.send_json({"error": f"no route for {method} {path}"}, status=404)

    def _local_host(self):
        """True when the request names this server by a loopback address. A website that points its
        own name at 127.0.0.1 (DNS rebinding) is same-origin to the browser, so without this it could
        read every entry."""
        host = (self.headers.get("Host") or "").rsplit(":", 1)[0].strip("[]")
        return host in ("127.0.0.1", "localhost", "::1")

    def _same_origin(self):
        """Refuse a state-changing request that a *web page* sent: a plain form
        POST (text/plain body) skips CORS preflight, and read_json() ignores
        Content-Type, so without this any site open in the same browser could
        POST to 127.0.0.1 -- now including `kb update`/`kb setup`. Browsers
        always send Origin on cross-origin POSTs; non-browser clients (curl,
        the tests) send none and pass."""
        origin = self.headers.get("Origin")
        return origin is None or urlsplit(origin).netloc == self.headers.get("Host")

    def _serve_static(self, path):
        # Decode and normalize *before* the prefix check: otherwise
        # "/sources/../.pkb/x" passes startswith("/sources/") and then
        # _serve_file resolves it to a path outside the content dirs
        # (e.g. .pkb/, which holds config and the search index).
        path = os.path.normpath("/" + unquote(path).lstrip("/"))
        if path == "/":
            path = "/index.html"
        if path.startswith(_CONTENT_DIR_PREFIXES):
            self._serve_file(path, self.root)
            return
        self._serve_file(path, WEB_DIR)

    def _serve_file(self, path, base_dir, headers=None):
        """Serve `path` (a root-relative URL path) from under `base_dir`, refusing
        anything that normalizes outside it -- shared by the app's own static
        assets (base_dir=WEB_DIR) and repo content like synced attachment images
        and videos (base_dir=self.root, gated to known content dirs by the
        caller). Honors a single-range Range header when present -- browsers'
        <video> element uses range requests to seek and, on some engines
        (Safari in particular), to play at all, so a synced video attachment
        needs this to be watchable in place rather than only downloadable."""
        safe = os.path.normpath(path).lstrip("/")
        file_path = os.path.join(base_dir, safe)
        try:
            st = os.stat(file_path)
        except OSError:
            st = None
        if os.path.commonpath([os.path.realpath(file_path), os.path.realpath(base_dir)]) != os.path.realpath(base_dir) or not st or not stat.S_ISREG(st.st_mode):
            self.send_json({"error": "not found"}, status=404)
            return
        ctype = mimetypes.guess_type(file_path)[0] or "application/octet-stream"
        size = st.st_size
        start, end, status = 0, size - 1, 200
        match = self.headers.get("Range") and _RANGE_RE.match(self.headers["Range"])
        if match and (match.group(1) or match.group(2)):
            if match.group(1):
                start, end = int(match.group(1)), int(match.group(2)) if match.group(2) else size - 1
            else:
                start, end = max(0, size - int(match.group(2))), size - 1
            start, end = max(0, min(start, size - 1)), max(start, min(end, size - 1))
            status = 206
        length = end - start + 1
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(length))
        self.send_header("Accept-Ranges", "bytes")
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        if status == 206:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        # Streamed in blocks rather than one read()/write() of the whole
        # range -- a synced video can be large, and this is now a path video
        # playback (not just small app assets/images) routes through.
        with open(file_path, "rb") as f:
            f.seek(start)
            remaining = length
            while remaining > 0:
                chunk = f.read(min(_RANGE_COPY_BLOCK_SIZE, remaining))
                if not chunk:
                    break
                self.wfile.write(chunk)
                remaining -= len(chunk)


class Server(http.server.ThreadingHTTPServer):
    allow_reuse_address = True


def _running_root(port):
    """The data repo root of a kb web already listening on 127.0.0.1:`port`,
    or None if nothing there answers /api/health like kb web does."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/health", timeout=2) as resp:
            data = json.loads(resp.read())
        return data.get("root") if data.get("ok") else None
    except (OSError, ValueError, AttributeError):
        return None


def _open_browser(url):
    try:
        webbrowser.open(url)
    except Exception:
        pass


def serve(root, port, open_browser=True):
    Handler.root = root
    try:
        httpd = Server(("127.0.0.1", port), Handler)
    except OSError as e:
        url = f"http://127.0.0.1:{port}/"
        running_root = _running_root(port)
        if running_root is None:
            print(f"error: can't bind 127.0.0.1:{port} -- {e}", file=sys.stderr)
            return 1
        # Already running (e.g. via `kb service`): just open it.
        print(f"kb web is already running at {url}")
        if os.path.realpath(running_root) != os.path.realpath(root):
            print(f"note: it is serving {running_root}, not {root}", file=sys.stderr)
        if open_browser:
            _open_browser(url)
        return 0

    url = f"http://127.0.0.1:{port}/"
    print(f"kb web running at {url} (Ctrl-C to stop)")
    if open_browser:
        _open_browser(url)
    try:
        httpd.serve_forever()
    except KeyboardInterrupt:
        print()
    finally:
        httpd.server_close()
    return 0
