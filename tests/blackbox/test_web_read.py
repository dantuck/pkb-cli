"""What `kb web` serves to a browser that is only reading."""
import http.client
import json
import os
import socket
import subprocess
import time
import unittest
from urllib.parse import quote

from .harness import REPO, KbTestCase, kb_argv

WEB = os.path.join(REPO, "pkb_cli", "templates", "web")

BD = """
args = args[2:] if args[:1] == ['-C'] else args
if args[:1] == ['list']:
    issues = [{'id': 'kb-2', 'title': 'later', 'priority': 2, 'status': 'open'},
              {'id': 'kb-1', 'title': 'soon', 'priority': 2, 'status': 'open', 'due_at': '2030-01-01T00:00:00Z'}]
    if '--all' in args:
        issues.append({'id': 'kb-3', 'title': 'done', 'priority': 0, 'status': 'closed'})
    print(json.dumps(issues))
elif args[:2] == ['dep', 'list']:
    if args[2] == 'kb-9':
        sys.exit('no such issue')
    print(json.dumps([{'id': args[2] + '-' + args[args.index('--direction') + 1]}]))
"""

ENTRY = """---
id: {id}
title: {title}
type: {type}
tags: [{tags}]
created: {created}
updated: {created}
source: {source}
source_id: null
links: [{links}]
---
{body}
"""


class WebCase(KbTestCase):
    def write(self, path, text, root=None):
        full = os.path.join(root or self.root, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, "w", encoding="utf-8") as f:
            f.write(text)
        return full

    def entry(self, path, id, title, type="how-to", tags="", created="2026-01-01T00:00:00+00:00",
              source="manual", links="", body="body"):
        return self.write(path, ENTRY.format(id=id, title=title, type=type, tags=tags, created=created,
                                             source=source, links=links, body=body))

    def serve(self, argv=None):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        server = subprocess.Popen([*(argv or kb_argv()), "web", "--port", str(self.port), "--no-open"], cwd=self.root,
                                  env=self.env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.addCleanup(server.wait, 10)
        self.addCleanup(server.terminate)
        for _ in range(100):
            try:
                self.get("/api/health")
                return
            except OSError:
                if server.poll() is not None:
                    break
                time.sleep(0.1)
        self.fail("kb web didn't start")

    def request(self, path, method="GET", headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        self.addCleanup(conn.close)
        conn.request(method, path, headers=headers or {})
        res = conn.getresponse()
        return res.status, {k.lower(): v for k, v in res.getheaders()}, res.read()

    def get(self, path, status=200):
        got, _, body = self.request(path)
        self.assertEqual(got, status, body)
        return json.loads(body)


class FilesTest(WebCase):
    def test_the_app_is_the_one_in_this_checkout(self):
        self.serve()
        types = {".html": "text/html", ".css": "text/css", ".js": "javascript"}
        names = [os.path.relpath(os.path.join(d, f), WEB) for d, _, files in os.walk(WEB) for f in files]
        self.assertGreaterEqual(len(names), 5)
        for name in names:
            status, headers, body = self.request("/" + name)
            with open(os.path.join(WEB, name), "rb") as f:
                self.assertEqual((status, body), (200, f.read()), name)
            self.assertIn(types[os.path.splitext(name)[1]], headers["content-type"])
        self.assertEqual(self.request("/")[2], self.request("/index.html")[2])

    def test_content_files_and_ranges_and_nothing_else(self):
        self.write("sources/memos/assets/1/a b.png", "0123456789")
        self.write(".pkb/config.yml", "auto_push: false\n")
        secret = self.write("secret.txt", "s", root=self.tmp)
        os.symlink(secret, os.path.join(self.root, "sources", "out.txt"))
        self.serve()
        path = "/sources/memos/assets/1/a%20b.png"
        status, headers, body = self.request(path)
        self.assertEqual((status, body, headers["content-type"], headers["accept-ranges"]),
                         (200, b"0123456789", "image/png", "bytes"))
        for asked, got, span in (("bytes=2-4", b"234", "2-4"), ("bytes=7-", b"789", "7-9"),
                                 ("bytes=-3", b"789", "7-9"), ("bytes=5-99", b"56789", "5-9")):
            status, headers, body = self.request(path, headers={"Range": asked})
            self.assertEqual((status, body, headers["content-range"]), (206, got, f"bytes {span}/10"), asked)
        for refused in ("/.pkb/config.yml", "/sources/../.pkb/config.yml", "/sources/%2e%2e/.pkb/config.yml",
                        "/sources/out.txt", "/../secret.txt", "/sources", "/api/nothing"):
            self.assertEqual(self.get(refused, 404), {"error": "not found"}, refused)

    def test_only_a_local_page_may_ask(self):
        self.serve()
        status, _, body = self.request("/api/health", headers={"Host": "evil.example"})
        self.assertEqual((status, json.loads(body)), (403, {"error": "refused: open kb web by its 127.0.0.1 address"}))
        self.assertEqual(self.request("/api/health", headers={"Host": "localhost:1"})[0], 200)
        status, _, body = self.request("/api/entries", "POST", headers={"Origin": "http://evil.example"})
        self.assertEqual((status, json.loads(body)), (403, {"error": "cross-origin request refused"}))
        self.assertEqual(self.get("/api/health"), {"ok": True, "root": self.root})

    def test_a_second_server_finds_the_first(self):
        self.serve()
        out = self.ok("web", "--port", str(self.port), "--no-open")
        self.assertEqual(out, f"kb web is already running at http://127.0.0.1:{self.port}/\n")


class BrowseTest(WebCase):
    def setUp(self):
        super().setUp()
        self.entry("how-to/a.md", "2026-01-01-0001", "Rotate keys", tags="ops, keys",
                   created="2026-01-01T00:00:00+00:00", body="# Rotate keys\n\nturn the **key** slowly")
        self.entry("reference/b.md", "2026-01-01-0002", "Ports", type="reference", tags="ops",
                   created="2026-01-02T00:00:00+00:00", links="2026-01-01-0001", body="word " * 200)
        self.entry("inbox/c.md", "2026-01-01-0003", "Idea", type="inbox", created="2026-01-03T00:00:00+00:00")
        mirror = self.entry("sources/memos/7.md", "2026-01-01-0004", "Memo", type="source", source="memos",
                            created="2026-01-04T00:00:00+00:00", body="key\n\n[Memo](https://m.example/memos/7)")
        os.chmod(mirror, 0o444)
        self.entry("sources/beads/8.md", "2026-01-01-0005", "Task", type="source", source="beads",
                   created="2026-01-05T00:00:00+00:00")

    def test_feed(self):
        self.serve()
        self.assertIn("no search index", self.get("/api/feed", 503)["error"])
        self.ok("index")
        first = self.get("/api/feed?limit=2")
        self.assertEqual([i["title"] for i in first["items"]], ["Memo", "Idea"])
        self.assertEqual(first["next"], "2026-01-03T00:00:00+00:00")
        rest = self.get("/api/feed?limit=5&before=" + quote(first["next"]))
        self.assertEqual(([i["title"] for i in rest["items"]], rest["next"]), (["Ports", "Rotate keys"], None))
        ports, keys = rest["items"]
        self.assertEqual((keys["snippet"], keys["tags"], keys["type"], keys["path"]),
                         ("turn the **key** slowly", ["ops", "keys"], "how-to", "how-to/a.md"))
        self.assertEqual((len(ports["snippet"]), ports["snippet"][-5:]), (600, "word…"))
        self.assertEqual([i["title"] for i in self.get("/api/feed?tag=keys")["items"]], ["Rotate keys"])
        self.assertEqual([i["title"] for i in self.get("/api/feed?type=reference")["items"]], ["Ports"])

    def test_search(self):
        self.serve()
        self.assertEqual(self.get("/api/search", 400), {"error": "missing ?q="})
        self.assertEqual(self.get("/api/search?q=key", 503), {"error": "no search index found -- run `kb index` first"})
        self.ok("index")
        found = self.get("/api/search?q=key")["items"]
        self.assertEqual([i["title"] for i in found], ["Rotate keys"])
        self.assertEqual(sorted(found[0]), ["excerpt", "id", "path", "snippet", "title", "type"])
        self.assertEqual(sorted(i["title"] for i in self.get("/api/search?q=key&all=1")["items"]),
                         ["Memo", "Rotate keys"])
        self.assertEqual(self.get("/api/search?q=word&type=how-to")["items"], [])
        self.assertEqual([i["title"] for i in self.get("/api/search?q=word&tag=ops")["items"]], ["Ports"])
        self.write("docs/how-to/keys.md", "# Key handling\n\nkey\n", root=self.project)
        self.ok("folders", "add", self.project)
        mixed = self.get("/api/search?q=key")["items"]
        self.assertEqual([i["title"] for i in mixed], ["Rotate keys", "Key handling"])
        page = self.get("/api/search?q=key&project=my-app")["items"]
        self.assertEqual((page[0]["id"], page[0]["path"], page[0]["type"], page[0]["project"]),
                         ("my-app:how-to/keys", "how-to/keys.md", "how-to", "my-app"))

    def test_entries_tags_links_and_inbox(self):
        self.serve()
        self.assertEqual(self.get("/api/tags"), {"tags": ["keys", "ops"]})
        listed = self.get("/api/entries?exclude=2026-01-01-0005")["items"]
        self.assertEqual([i["id"][-1] for i in listed], ["4", "3", "2", "1"])
        self.assertEqual(listed[-1], {"id": "2026-01-01-0001", "title": "Rotate keys", "type": "how-to"})
        shown = self.get("/api/entries/2026-01-01-0001")
        self.assertEqual((shown["path"], shown["readonly"], shown["frontmatter"]["tags"]),
                         ("how-to/a.md", None, ["ops", "keys"]))
        self.assertIn("turn the **key** slowly", shown["body"])
        self.assertEqual(self.get("/api/entries/2026-01-01-0004")["readonly"],
                         {"label": "Memo", "url": "https://m.example/memos/7"})
        self.assertEqual(self.get("/api/entries/nope", 404), {"error": "no entry with id 'nope'"})
        links = self.get("/api/entries/2026-01-01-0001/links")
        self.assertEqual((links["forward"], [b["id"] for b in links["backlinks"]]), ([], ["2026-01-01-0002"]))
        self.assertEqual(self.get("/api/entries/nope/links", 404), {"error": "no entry with id 'nope'"})
        (item,) = self.get("/api/inbox")["items"]
        self.assertEqual((item["name"], item["title"], item["id"]), ("c.md", "Idea", "2026-01-01-0003"))
        self.assertGreater(item["age_days"], 0)

    def test_events_report_the_index_version(self):
        self.serve()
        self.get("/api/events", 503)
        self.ok("index")
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        self.addCleanup(conn.close)
        conn.request("GET", "/api/events")
        res = conn.getresponse()
        self.assertEqual((res.status, res.getheader("content-type")), (200, "text/event-stream"))
        info = os.stat(os.path.join(self.root, ".pkb", "fts.db"))
        self.assertEqual(res.readline(), b"event: version\n")
        self.assertEqual(res.readline(), f"data: {info.st_mtime_ns}-{info.st_size}\n".encode())
        self.assertEqual((res.readline(), res.readline()), (b"\n", b": ping\n"))


class TodoAndFolderTest(WebCase):
    def test_todos(self):
        self.serve()
        self.assertEqual(self.get("/api/todo", 503), {"error": "bd CLI not found"})
        self.assertEqual(self.get("/api/todo/kb-1/deps", 503), {"error": "bd CLI not found"})
        self.fake("bd", BD)
        self.assertEqual([i["id"] for i in self.get("/api/todo")["items"]], ["kb-1", "kb-2"])
        self.assertEqual([i["id"] for i in self.get("/api/todo?all=1")["items"]], ["kb-3", "kb-1", "kb-2"])
        self.assertEqual(self.get("/api/todo/kb-1/deps"),
                         {"blocked_by": [{"id": "kb-1-down"}], "blocks": [{"id": "kb-1-up"}]})
        self.assertEqual(self.get("/api/todo/kb-9/deps", 502), {"error": "no such issue"})

    def test_folders(self):
        page = self.write("docs/how-to/run it.md", "# Run it\n\n![x](x.svg)\n", root=self.project)
        self.write("docs/how-to/x.svg", "<svg/>", root=self.project)
        self.write("docs/how-to/notes.txt", "t", root=self.project)
        self.ok("folders", "add", self.project)
        self.serve()
        self.assertEqual(self.get("/api/folders"),
                         {"items": [{"name": "my-app", "path": self.project, "pages": 1, "missing": False}],
                          "ignored": []})
        meta = {"id": "my-app:how-to/run it", "project": "my-app", "path": "how-to/run it.md", "area": "how-to",
                "type": "how-to", "title": "Run it"}
        self.assertEqual(self.get("/api/folders/my-app"), {"name": "my-app", "path": self.project, "pages": [meta]})
        self.assertEqual(self.get("/api/folders/my-app/page?path=how-to%2Frun+it"),
                         {**meta, "file": page, "body": "# Run it\n\n![x](x.svg)\n"})
        status, headers, body = self.request("/api/folders/my-app/file?path=how-to/x.svg")
        self.assertEqual((status, body, headers["content-type"]), (200, b"<svg/>", "image/svg+xml"))
        self.assertEqual(headers["content-security-policy"], "sandbox; default-src 'none'; style-src 'unsafe-inline'")
        self.assertEqual(headers["x-content-type-options"], "nosniff")
        for asked in ("how-to/notes.txt", "../../etc/passwd", "how-to/run it.md", ""):
            self.assertEqual(self.get("/api/folders/my-app/file?path=" + quote(asked), 404), {"error": "not found"})
        self.assertEqual(self.get("/api/folders/gone", 404), {"error": "no folder named 'gone'"})
        self.assertEqual(self.get("/api/folders/my-app/page?path=nope", 404), {"error": "no page 'nope.md' in 'my-app'"})


if __name__ == "__main__":
    unittest.main()
