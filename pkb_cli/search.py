"""Querying the index: FTS5 keyword matching (with a plain-terms fallback), semantic ranking, and their fusion. Shared by kb search and kb web."""
import os
import re
import sqlite3

from . import index_fts
from . import pkb_common as pc
from . import semantic

_FTS_OPERATORS = {"AND", "OR", "NOT", "NEAR"}


def _fts_autoprefix(query):
    """Append FTS5 prefix syntax (*) to bare word tokens, so `kb search dar`
    matches "Darren" the way a user typing a partial word expects. Leaves
    quoted phrases, boolean operators, column filters (title:...), and
    tokens that already use FTS5 syntax (*, parens, ^) untouched."""
    tokens = re.findall(r'"[^"]*"|\S+', query)
    out = []
    for tok in tokens:
        if tok.startswith('"') or tok.upper() in _FTS_OPERATORS or any(c in tok for c in '*():^'):
            out.append(tok)
        else:
            out.append(tok + "*")
    return " ".join(out)


def _fts_literal(query):
    """Fallback for a query FTS5 rejected (unbalanced quote, stray `-`, ...): treat each
    run of word characters as a plain prefix term, ignoring all FTS5 syntax."""
    words = re.findall(r"\w+", query)
    return " ".join(f'"{w}"*' for w in words)


_TITLE_LINE_RE = re.compile(r"^#{1,6}\s+\S.*(?:\n+|$)")
_SEARCH_OPERATORS = {"and", "or", "not", "near"}


def make_excerpt(body, query, width=140):
    """One plain-text line of `body` for a search result, starting a little
    before the first word of `query` found in it (or at the top, when the match
    was in the title or came from semantic ranking)."""
    text = _TITLE_LINE_RE.sub("", (body or "").lstrip("\n"), count=1)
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


def note_bodies(root, ids):
    """{id: body} from the index, for previews of search results."""
    if not ids:
        return {}
    conn = sqlite3.connect(os.path.join(root, ".pkb", "fts.db"))
    try:
        placeholders = ",".join("?" for _ in ids)
        return dict(conn.execute(f"SELECT id, body FROM fts WHERE id IN ({placeholders})", ids).fetchall())
    finally:
        conn.close()


def recent_entries(root, limit=20):
    """The core notes last changed, newest first, as (id, title, type, path, updated) rows --
    or None if there's no index."""
    if not os.path.exists(os.path.join(root, ".pkb", "fts.db")):
        return None
    conn = index_fts.get_db(root)
    try:
        placeholders = ",".join("?" for _ in pc.CORE_TYPES)
        return conn.execute(
            f"SELECT id, title, type, path, updated FROM files WHERE type IN ({placeholders}) "
            "ORDER BY updated DESC, id DESC LIMIT ?", (*pc.CORE_TYPES, limit)).fetchall()
    finally:
        conn.close()


def search_entries(root, query, entry_type=None, tag=None, include_all=False, limit=50,
                   mode="auto", notes=None):
    """Search the index, returning (id, title, type, path, rank) rows best first --
    the core of `kb search`, factored out so both the CLI and `kb web`'s
    /api/search can call the same query. Returns None if there's no index (distinct
    from "no results", an empty list). Raises sqlite3.OperationalError on a bad FTS5
    query (e.g. unbalanced quotes) so callers can report it however fits their
    context (stderr print vs. a JSON error response).

    `mode`: "keyword" (FTS5 only), "semantic" (embeddings only; raises
    semantic.SemanticUnavailable if they can't be used), or "auto" -- keyword and
    semantic fused when the semantic index is usable, plain keyword otherwise.
    Anything worth telling the user (an index being built, a model that's
    missing) is appended to `notes` rather than printed, so --json stays clean."""
    db_path = os.path.join(root, ".pkb", "fts.db")
    if not os.path.exists(db_path):
        return None
    # Quoting was once the only way to search a hyphenated tag, and some callers still do.
    tag = tag.strip('"') if tag else None

    conn = index_fts.get_db(root)  # one connection for the whole search; applies any newer tables
    try:
        model_ref = None
        if mode != "keyword":
            notes = notes if notes is not None else []
            try:
                model_ref = _semantic_ready(root, conn, notes)
            except semantic.SemanticUnavailable as e:
                if mode == "semantic":
                    raise
                if not e.expected:
                    notes.append(f"semantic search unavailable, using keyword only: {e}")
        if model_ref is None:
            return _fts_rows(conn, query, entry_type, tag, include_all, limit)

        allow_types = {entry_type} if entry_type else None if include_all else set(pc.CORE_TYPES)
        ranked = semantic.rank(conn, model_ref, query, allow_types=allow_types, tag=tag, limit=limit)
        by_id = {}
        if mode != "semantic":
            try:
                kw_rows = _fts_rows(conn, query, entry_type, tag, include_all, limit)
            except sqlite3.OperationalError:
                if not ranked:
                    raise
                kw_rows = []  # a query that isn't valid FTS5 can still be a fine semantic one
            ranked = semantic.fuse([r[0] for r in kw_rows], [i for i, _ in ranked])[:limit]
            by_id = {r[0]: r[:4] for r in kw_rows}
        by_id.update(_file_rows(conn, [i for i, _ in ranked if i not in by_id]))
        return [(*by_id[i], score) for i, score in ranked if i in by_id]
    finally:
        conn.close()


def with_literal_fallback(query, run):
    """run(match expression) for `query`: bare words as prefixes first, and as plain terms if
    that isn't valid FTS5."""
    match = _fts_autoprefix(query)
    try:
        return run(match)
    except sqlite3.OperationalError:
        literal = _fts_literal(query)
        if not literal or literal == match:
            raise
        return run(literal)


def _fts_rows(conn, query, entry_type, tag, include_all, limit):
    return with_literal_fallback(
        query, lambda match: _fts_query(conn, match, entry_type, tag, include_all, limit))


def _fts_query(conn, match, entry_type, tag, include_all, limit):
    where = ["fts MATCH ?"]
    params = [match]
    if not include_all:
        placeholders = ",".join("?" for _ in pc.CORE_TYPES)
        where.append(f"fts.type IN ({placeholders})")
        params.extend(pc.CORE_TYPES)
    if entry_type:
        where.append("fts.type = ?")
        params.append(entry_type)
    if tag:
        # not `fts.tags MATCH`: FTS5 splits "home-lab" into words, and reads a bare hyphen as syntax
        conn.create_function("has_tag", 2, pc.has_tag)
        where.append("has_tag(f.tags, ?)")
        params.append(tag)

    sql = f"""
        SELECT f.id, f.title, f.type, f.path, bm25(fts) as rank
        FROM fts JOIN files f ON f.id = fts.id
        WHERE {' AND '.join(where)}
        ORDER BY rank LIMIT ?
    """
    return conn.execute(sql, params + [limit]).fetchall()


def _file_rows(conn, ids):
    """{id: (id, title, type, path)} for the given ids."""
    out = {}
    for i in range(0, len(ids), 500):
        chunk = ids[i:i + 500]
        sql = f"SELECT id, title, type, path FROM files WHERE id IN ({','.join('?' for _ in chunk)})"
        for row in conn.execute(sql, chunk):
            out[row[0]] = row
    return out


def _semantic_ready(root, conn, notes):
    """The model ref if embeddings can be used right now; raises SemanticUnavailable
    (with `expected` set for a plain "not set up") if not. Builds any missing vectors
    first, offline: a model not already on disk is reported, never downloaded."""
    enabled, model_ref = semantic.config(root)
    if not enabled:
        raise semantic.SemanticUnavailable("it's switched off (`semantic.enabled: false` in .pkb/config.yml)",
                                           expected=True)
    semantic.check_model(model_ref)  # fail fast and cheap: extra installed, model on disk
    embedded, total, current = semantic.index_state(conn, model_ref)
    if not current:
        notes.append(f"building the semantic index ({total} entries)...")
        index_fts.index_repo(root, quiet=True)
    return model_ref
