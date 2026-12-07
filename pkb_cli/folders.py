"""`kb folders`: documentation folders elsewhere on this machine, read in place.

Folders are listed in kb's machine-local config, so their paths never reach a data repo. Nothing is
copied into one or written to it, and pages are plain markdown (no kb frontmatter). A folder's pages
are the markdown under its `docs/` directory, or under the folder itself when it has none. Search
reads the files each time into a throwaway FTS5 table, so there is no index to go stale.

Functions return plain dicts and never print or exit; `cmd_folders` renders them.
"""
import argparse
import os
import re
import shutil
import sqlite3
import subprocess
import sys

from . import pkb_common as pc
from . import project
from . import search as kbsearch

CONFIG_KEY = "folders"
IGNORED_KEY = "folders_ignored"
MAX_PAGES = 3000  # per folder: stops a home directory being read page by page
MAX_PAGE_BYTES = 2 * 1024 * 1024
SCAN_DEPTH = 4
SKIP_DIRS = {"node_modules", "vendor", "target", "dist", "build", "__pycache__", "venv"}
SKIP_PAGES = {"_sidebar.md", "_navbar.md", "_coverpage.md"}  # a docs site's menus, not pages
MEDIA_EXTENSIONS = (".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".avif", ".mp4", ".webm", ".mov")
# folder names (lower case) that mark a Diataxis quadrant
AREA_TYPES = {
    "tutorial": "tutorial", "tutorials": "tutorial",
    "how-to": "how-to", "how-tos": "how-to", "howto": "how-to", "howtos": "how-to", "how-to-guides": "how-to",
    "reference": "reference", "references": "reference",
    "explanation": "explanation", "explanations": "explanation",
}
_GENERIC_NAMES = {"www", "docs", "doc", "app", "site", "web", "src"}
# Editors that open their own window, so the web server (which has no terminal) can start them.
_WINDOW_EDITORS = {"code", "code-insiders", "codium", "cursor", "windsurf", "zed", "subl", "mate",
                   "bbedit", "gedit", "kate", "idea"}
_HEADING_RE = re.compile(r"^#\s+(.+?)\s*#*\s*$")


# --------------------------------------------------------------------------- the folder list

def list_folders():
    """[{name, path}] as saved, skipping anything malformed.

    The functions below that change the list read it and save it under pc.kb_config_lock()."""
    saved = pc.load_kb_config().get(CONFIG_KEY)
    return [{"name": f["name"], "path": f["path"]} for f in saved or []
            if isinstance(f, dict) and isinstance(f.get("name"), str) and isinstance(f.get("path"), str)]


def get_folder(name):
    return next((f for f in list_folders() if f["name"] == name), None)


def list_ignored():
    """Directories `scan` leaves out, along with everything under them."""
    return [p for p in pc.load_kb_config().get(IGNORED_KEY) or [] if isinstance(p, str)]


def _save(folders=None, ignored=None):
    cfg = pc.load_kb_config()
    if folders is not None:
        cfg[CONFIG_KEY] = sorted(folders, key=lambda f: f["name"])
    if ignored is not None:
        cfg[IGNORED_KEY] = sorted(ignored)
    pc.save_kb_config(cfg)


def default_name(path):
    """A short name for a folder: its own, or its parent's when its own says little ("www", "docs")."""
    parts = [p for p in os.path.normpath(path).split(os.sep) if p]
    name = parts[-1] if parts else "folder"
    if name.lower() in _GENERIC_NAMES and len(parts) > 1:
        name = parts[-2]
    name = re.sub(r"^www\.(?=.+\.)", "", name.lower())
    return re.sub(r"[^a-z0-9._-]+", "-", name).strip("-.") or "folder"


def add_folder(path, name=None):
    path = os.path.realpath(os.path.expanduser(path))
    if not os.path.isdir(path):
        return {"error": f"not a directory: {path}"}
    home = os.path.realpath(os.path.expanduser("~"))
    if path == home or home.startswith(path.rstrip(os.sep) + os.sep):
        return {"error": f"{path} is too broad: add a project or notes folder inside it"}
    name = name if name is not None else default_name(path)
    folder = {"name": name, "path": path}
    with pc.kb_config_lock():
        folders = list_folders()
        for f in folders:
            if f["path"] == path:
                return {"error": f"already added as '{f['name']}'"}
        if not re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9._-]*", name):
            return {"error": f"'{name}' is not a usable name: use letters, digits, '.', '_' or '-'"}
        if any(f["name"] == name for f in folders):
            return {"error": f"a folder named '{name}' already exists: pick another with --name", "name_taken": name}
        # adding a folder by hand overrides having ignored it
        _save(folders + [folder], [p for p in list_ignored() if p != path])
    # counted after the lock is let go: a big folder takes a while to walk
    return {**folder, "pages": len(_page_files(folder))}


def remove_folder(name):
    with pc.kb_config_lock():
        folders = list_folders()
        kept = [f for f in folders if f["name"] != name]
        if len(kept) == len(folders):
            return {"error": f"no folder named '{name}'"}
        _save(kept)
    return {"removed": name}


def ignore_folder(target):
    """Keep `target` (an added folder's name, or a directory) out of scans. An added folder is taken
    off the list too."""
    with pc.kb_config_lock():
        folders = list_folders()
        named = next((f for f in folders if f["name"] == target), None)
        path = named["path"] if named else os.path.realpath(os.path.expanduser(target))
        if named is None and not os.path.isdir(path):
            return {"error": f"no added folder or directory '{target}'"}
        removed = next((f["name"] for f in folders if f["path"] == path), None)
        _save([f for f in folders if f["path"] != path], set(list_ignored()) | {path})
    return {"ignored": path, "removed": removed}


def unignore_folder(path):
    path = os.path.realpath(os.path.expanduser(path))
    with pc.kb_config_lock():
        ignored = list_ignored()
        if path not in ignored:
            return {"error": f"not ignored: {path}"}
        _save(ignored=[p for p in ignored if p != path])
    return {"unignored": path}


def folder_summaries():
    return [{**f, "pages": len(_page_files(f)), "missing": not os.path.isdir(f["path"])} for f in list_folders()]


def scan(directory, depth=SCAN_DEPTH):
    """Projects under `directory` (itself included) that have markdown in a docs/ folder, each with
    the Diataxis quadrants its docs/ has pages in."""
    base = os.path.realpath(os.path.expanduser(directory))
    if not os.path.isdir(base):
        return {"error": f"not a directory: {base}"}
    registered = {f["path"]: f["name"] for f in list_folders()}
    ignored = set(list_ignored())
    found, skipped = [], []
    for dirpath, dirs, _ in os.walk(base):
        if dirpath in ignored:
            skipped.append(dirpath)
            dirs[:] = []
            continue
        level = 0 if dirpath == base else os.path.relpath(dirpath, base).count(os.sep) + 1
        if "docs" in dirs:
            docs = os.path.join(dirpath, "docs")
            pages = _markdown_under(docs, dirpath)
            if pages:
                found.append({"name": registered.get(dirpath) or default_name(dirpath), "path": dirpath,
                              "pages": len(pages), "types": _quadrants(docs, pages),
                              "added": dirpath in registered})
                dirs[:] = []  # a project's own subfolders belong to it
                continue
        dirs[:] = sorted(d for d in dirs if not _skipped(d)) if level < depth else []
    return {"directory": base, "found": found, "ignored": skipped}


# --------------------------------------------------------------------------- pages

def _area_type(rel):
    """The Diataxis type a "/"-separated path under a docs root falls into by its first part, or None."""
    return AREA_TYPES.get(rel.split("/")[0].lower())


def _quadrants(root, paths):
    """The Diataxis types, in their usual order, that the pages under `root` fall into."""
    # every path starts with `root`; a page directly in it ("x.md") matches no area name
    found = {_area_type(path[len(root) + 1:].replace(os.sep, "/")) for path in paths}
    return [t for t in pc.CORE_TYPES if t in found]


def _skipped(name):
    return name.startswith(".") or name in SKIP_DIRS


def docs_root(folder):
    """Where a folder's pages live: its docs/ when that holds markdown, else the folder itself."""
    nested = os.path.join(folder["path"], "docs")
    return nested if _markdown_under(nested, folder["path"], limit=1) else folder["path"]


def _inside(path, base):
    real, base = os.path.realpath(path), os.path.realpath(base)
    return real == base or real.startswith(base.rstrip(os.sep) + os.sep)


def _markdown_under(top, boundary, limit=MAX_PAGES):
    """Markdown files below `top`; symlinks leading outside `boundary` are left out."""
    found = []
    # the walk doesn't follow linked directories, so under a `top` that is itself inside, only a
    # linked file needs resolving (resolving every file is a large part of a search)
    top_inside = _inside(top, boundary)
    for dirpath, dirs, names in os.walk(top):
        dirs[:] = sorted(d for d in dirs if not _skipped(d))
        for name in sorted(names):
            path = os.path.join(dirpath, name)
            if name.lower().endswith(".md") and not name.startswith(".") and name.lower() not in SKIP_PAGES \
                    and os.path.isfile(path) \
                    and ((top_inside and not os.path.islink(path)) or _inside(path, boundary)):
                found.append(path)
                if len(found) >= limit:
                    return found
    return found


def _page_files(folder):
    return _markdown_under(docs_root(folder), folder["path"])


def _read(path):
    try:
        if os.path.getsize(path) > MAX_PAGE_BYTES:
            return None
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return None


def _title(body, path):
    fenced = False
    for line in body.split("\n"):
        if line.lstrip().startswith("```"):
            fenced = not fenced
        elif not fenced:
            match = _HEADING_RE.match(line)
            if match:
                return re.sub(r"[`*]|\[([^\]]*)\]\([^)]*\)", lambda m: m.group(1) or "", match.group(1))
    return os.path.splitext(os.path.basename(path))[0]


def _page(folder, root, path, body):
    rel = os.path.relpath(path, root).replace(os.sep, "/")
    area = rel.rsplit("/", 1)[0] if "/" in rel else ""
    return {"id": f"{folder['name']}:{rel[:-3]}", "project": folder["name"], "path": rel, "area": area,
            "type": _area_type(area), "title": _title(body, path), "file": path}


def _read_pages(folder):
    """(page, body) for every readable page in a folder."""
    root = docs_root(folder)
    for path in _markdown_under(root, folder["path"]):
        body = _read(path)
        if body is not None:
            yield _page(folder, root, path, body), body


def folder_pages(name):
    """{name, path, pages: [...]} for one folder's tree view."""
    folder = get_folder(name)
    if folder is None:
        return {"error": f"no folder named '{name}'"}
    return {**folder, "pages": [page for page, _body in _read_pages(folder)]}


def _resolve(folder, root, rel, extensions):
    """The absolute path of `rel` (relative to the docs `root`) if it is a readable file of one of
    `extensions` inside the folder and outside any hidden or skipped directory, else None."""
    if not rel or "\0" in rel or os.path.isabs(rel):
        return None
    path = os.path.normpath(os.path.join(root, rel))
    if not path.lower().endswith(extensions) or not os.path.isfile(path):
        return None
    for candidate, base in ((path, folder["path"]), (os.path.realpath(path), os.path.realpath(folder["path"]))):
        inner = os.path.relpath(candidate, base).split(os.sep)
        if inner[0] == os.pardir or any(_skipped(part) for part in inner):
            return None
    return path


def get_page(name, rel):
    """One page with its body. `rel` is relative to the docs root; ".md" may be left off."""
    folder = get_folder(name)
    if folder is None:
        return {"error": f"no folder named '{name}'"}
    rel = rel if rel.lower().endswith(".md") else rel + ".md"
    root = docs_root(folder)
    path = _resolve(folder, root, rel, (".md",))
    body = _read(path) if path else None
    if body is None:
        return {"error": f"no page '{rel}' in '{name}'"}
    return {**_page(folder, root, path, body), "body": body}


def media_path(name, rel):
    """The file behind an image or video a page refers to, or None."""
    folder = get_folder(name)
    return _resolve(folder, docs_root(folder), rel, MEDIA_EXTENSIONS) if folder else None


# --------------------------------------------------------------------------- search

def search(query, project_name=None, entry_type=None, limit=50):
    """Keyword matches across the added folders, best first: pages as from get_page(). The query
    syntax is `kb search`'s. An unusable query simply matches nothing."""
    pages = [{**page, "body": body}
             for folder in list_folders() if not project_name or folder["name"] == project_name
             for page, body in _read_pages(folder)
             if not entry_type or page["type"] == entry_type]
    if not pages:
        return []
    conn = sqlite3.connect(":memory:")
    try:
        conn.execute("CREATE VIRTUAL TABLE pages USING fts5(title, path, body)")
        conn.executemany("INSERT INTO pages (rowid, title, path, body) VALUES (?, ?, ?, ?)",
                         [(n, p["title"], p["path"], p["body"]) for n, p in enumerate(pages)])
        sql = "SELECT rowid FROM pages WHERE pages MATCH ? ORDER BY bm25(pages, 10.0, 4.0, 1.0) LIMIT ?"
        rows = kbsearch.with_literal_fallback(query, lambda match: conn.execute(sql, (match, limit)).fetchall())
    except sqlite3.OperationalError:
        return []
    finally:
        conn.close()
    return [pages[n] for (n,) in rows]


def interleave(first, second):
    """Note and page results in turn, each keeping its own order: their ranks aren't comparable."""
    out = []
    for i in range(max(len(first), len(second))):
        out += first[i:i + 1] + second[i:i + 1]
    return out


# --------------------------------------------------------------------------- opening

def opener_argv(path):
    """How to open `path` from a process with no terminal: the configured editor if it is one that
    opens its own window (looked up by name, without its saved arguments), else the system's opener.
    None if there is neither."""
    editor, _source = pc.resolve_editor()
    parts = pc.split_editor(editor)
    if parts:
        name = os.path.basename(parts[0])
        found = shutil.which(name) if name in _WINDOW_EDITORS else None
        if found:
            return [found, path]
    if sys.platform == "darwin":
        return ["open", "-t", path]
    found = shutil.which("xdg-open")
    return [found, path] if found else None


def open_page(name, rel):
    page = get_page(name, rel)
    if "error" in page:
        return page
    argv = opener_argv(page["file"])
    if argv is None:
        return {"error": f"nothing here can open files: {page['file']}"}
    try:
        subprocess.Popen(argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         start_new_session=True)
    except OSError as e:
        return {"error": f"couldn't open {page['file']}: {e}"}
    return {"opened": page["file"], "with": os.path.basename(argv[0])}


# --------------------------------------------------------------------------- CLI

def cmd_folders(args):
    if args.action == "add":
        r = add_folder(args.path, args.name)
        text = "" if "error" in r else f"added '{r['name']}' ({r['pages']} pages) -> {r['path']}"
    elif args.action == "rm":
        r = remove_folder(args.name)
        text = f"removed '{args.name}' (its files are untouched)"
    elif args.action == "list":
        r = folder_summaries()
        text = "\n".join(f"{f['name']:<20} {f['pages']:>4} pages  {f['path']}{'  (missing)' if f['missing'] else ''}"
                         for f in r) or "no folders added -- try `kb folders scan <dir>`"
    elif args.action == "pages":
        r = folder_pages(args.name)
        if "error" not in r:
            text = "\n".join(f"{page['id']:<44} {page['title']}" for page in r["pages"]) or "no pages"
    elif args.action == "ignore" and args.target is None:
        r = list_ignored()
        text = "\n".join(r) or "nothing ignored"
    elif args.action == "ignore":
        r = ignore_folder(args.target)
        if "error" not in r:
            text = f"ignoring {r['ignored']}"
            if r["removed"]:
                text += f" (removed '{r['removed']}'; its files are untouched)"
    elif args.action == "unignore":
        r = unignore_folder(args.path)
        text = "" if "error" in r else f"no longer ignoring {r['unignored']}"
    else:  # scan
        r = scan(args.directory, args.depth)
        if "error" not in r:
            if args.add:
                for found in r["found"]:
                    found["new"] = False
                    if not found["added"]:
                        result = add_folder(found["path"], None)
                        found["new"] = found["added"] = "error" not in result
                        if "error" in result:
                            found["error"] = result["error"]
            lines = [f"{'new' if f.get('new') else 'added' if f['added'] else '':<5}  "
                     f"{f['name']:<20} {f['pages']:>4} pages  {f['path']}"
                     + (f"\n       {f['error']}" if "error" in f else "") for f in r["found"]]
            if not lines:
                lines = [f"no docs/ folders with markdown under {r['directory']}"]
            elif any(not f["added"] for f in r["found"]):
                lines.append("\nadd one with `kb folders add <path> [--name NAME]`, or all with `--add`;"
                             "\nleave one out of future scans with `kb folders ignore <path>`")
            if r["ignored"]:
                lines.append(f"\nskipped {len(r['ignored'])} ignored -- see `kb folders ignore`")
            text = "\n".join(lines)
    if isinstance(r, dict) and "error" in r:
        return project.fail(args, r["error"])
    project.emit(args, r, text)
    return 0


def add_parser(sub):
    p = sub.add_parser("folders", help="browse and search documentation in other folders",
                       description="Add folders elsewhere on this machine so `kb search`, `kb show` and `kb web` "
                                   "can read their markdown in place. A folder's docs/ is used when it has one.",
                       epilog="  kb folders scan ~/Code\n  kb folders add ~/Code/my-app\n  kb folders ignore ~/Code/archive\n"
                              "  kb search \"deploy\" --project my-app\n  kb show my-app:how-to/deploy",
                       formatter_class=argparse.RawDescriptionHelpFormatter)
    actions = p.add_subparsers(dest="action", metavar="<action>")
    project.show_help_for(p)
    add = actions.add_parser("add", help="add a folder", description="Add a folder. Nothing in it is changed.")
    add.add_argument("path", help="project or notes directory")
    add.add_argument("--name", help="short name (default: from the directory name)")
    rm = actions.add_parser("rm", help="stop showing a folder (deletes nothing)")
    rm.add_argument("name", help="folder name, as in `kb folders list`")
    ls = actions.add_parser("list", help="added folders and their page counts")
    pages = actions.add_parser("pages", help="list one folder's pages",
                               description="List a folder's pages. Read one with `kb show <id>`.")
    pages.add_argument("name", help="folder name, as in `kb folders list`")
    sc = actions.add_parser("scan", help="find projects with a docs/ folder",
                            description="Find directories with markdown under docs/. Lists only, unless --add.")
    sc.add_argument("directory", help="where to look, e.g. ~/Code")
    sc.add_argument("--depth", type=int, default=SCAN_DEPTH, help=f"how many levels down (default {SCAN_DEPTH})")
    sc.add_argument("--add", action="store_true", help="add every project found that isn't added yet")
    ig = actions.add_parser("ignore", help="leave a folder out of scans, or list those left out",
                            description="Keep a folder, and everything under it, out of `kb folders scan`. An added "
                                        "folder is also taken off the list (nothing is deleted). With no argument, "
                                        "lists what is ignored.")
    ig.add_argument("target", nargs="?", help="an added folder's name, or a directory")
    un = actions.add_parser("unignore", help="let scans find an ignored folder again")
    un.add_argument("path", help="directory, as listed by `kb folders ignore`")
    for leaf in (add, rm, ls, pages, sc, ig, un):
        leaf.add_argument("--json", action="store_true", help="machine-readable output")
        leaf.set_defaults(func=cmd_folders)
