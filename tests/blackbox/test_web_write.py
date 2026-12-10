"""What `kb web` changes when the page asks."""
import http.client
import json
import os
import time
import unittest

from .fake_bd import BD as ISSUES
from .test_web_read import WebCase

BD = """
if args[2:4] == ['dep', 'add'] or args[2:4] == ['dep', 'remove'] or args[2:3] == ['delete'] \\
        or args[2:3] == ['reopen'] or args[2:3] == ['show'] or args[2:3] == ['comment']:
    print('did ' + ' '.join(args[2:]))
    sys.exit()
""" + ISSUES


class ChangeCase(WebCase):
    def send(self, method, path, body=None, status=200):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        self.addCleanup(conn.close)
        conn.request(method, path, body=None if body is None else json.dumps(body))
        res = conn.getresponse()
        got = res.read()
        self.assertEqual(res.status, status, f"{method} {path}: {got}")
        return json.loads(got)

    def commits(self):
        return self.git("log", "--format=%s").splitlines()


class EntriesTest(ChangeCase):
    def setUp(self):
        super().setUp()
        self.entry("how-to/a.md", "2026-01-01-0001", "Rotate keys", tags="ops", body="old")
        self.git("add", "-A")
        self.git("commit", "--quiet", "-m", "start")
        self.serve()

    def test_capture(self):
        done = self.send("POST", "/api/capture", {"text": "  remember this \n"}, 201)
        self.assertRegex(done["path"], r"^journal/\d{4}/\d\d/\d{4}-\d\d-\d\d\.md$")
        self.assertIn(f"- {done['time']}  remember this\n", self.read(done["path"]))
        self.assertTrue(self.commits()[0].startswith("journal: "))
        for body in ({"text": "   "}, {}, None):
            self.assertEqual(self.send("POST", "/api/capture", body, 400), {"error": "empty"})

    def test_create(self):
        made = self.send("POST", "/api/entries", {"type": "reference", "title": " Ports, all of them ",
                                                  "tags": ["net", " net ", "a, b", ""],
                                                  "links": ["2026-01-01-0001"], "body": "\n80\n"}, 201)
        self.assertEqual(made["path"], f"reference/{made['id']}-ports-all-of-them.md")
        shown = self.get(f"/api/entries/{made['id']}")
        self.assertEqual((shown["frontmatter"]["tags"], shown["frontmatter"]["links"], shown["body"].strip()),
                         (["net", "a", "b"], ["2026-01-01-0001"], "# Ports, all of them\n\n80"))
        self.assertEqual(self.commits()[0], "new reference: Ports, all of them")
        for body, error in (({"type": "how-to"}, "title is required"),
                            ({"type": "note", "title": "x"},
                             "type must be one of ['tutorial', 'how-to', 'reference', 'explanation']"),
                            ({"type": "how-to", "title": "x", "links": ["no", "pe"]},
                             "unknown link target id(s), not found in this repo: no, pe")):
            self.assertEqual(self.send("POST", "/api/entries", body, 400), {"error": error})

    def test_tags_links_and_content(self):
        path = "/api/entries/2026-01-01-0001"
        self.assertEqual(self.send("PATCH", path + "/tags", {"add": ["keys", "ops"], "rm": ["ops"]}),
                         {"tags": ["keys"]})
        self.assertEqual(self.commits()[0], "tags: 2026-01-01-0001")
        self.assertEqual(self.send("PATCH", path + "/links", {"add": ["2026-01-01-0001"]}),
                         {"links": ["2026-01-01-0001"]})
        self.assertEqual(self.send("PATCH", path + "/links", {"add": ["nope"]}, 400),
                         {"error": "unknown id(s), not found in this repo: nope"})
        self.assertEqual(self.send("PATCH", path, {"title": "Turn keys", "body": "new text\n"}),
                         {"title": "Turn keys", "body": "new text\n"})
        self.assertEqual((self.get(path)["frontmatter"]["title"], self.get(path)["path"]),
                         ("Turn keys", "how-to/a.md"))
        before = len(self.commits())
        self.assertEqual(self.send("PATCH", path, {})["title"], "Turn keys")
        self.assertEqual(len(self.commits()), before)
        for route in ("", "/tags", "/links"):
            self.assertEqual(self.send("PATCH", "/api/entries/nope" + route, {}, 404),
                             {"error": "no entry with id 'nope'"})

    def test_a_synced_mirror_is_not_changed(self):
        mirror = self.entry("sources/memos/7.md", "2026-01-01-0004", "Memo", type="source", source="memos",
                            body="[Memo](https://m.example/7)")
        os.chmod(mirror, 0o444)
        refused = {"error": "read-only: synced from Memo (https://m.example/7) -- edit it there instead",
                   "readonly": True, "source_label": "Memo", "source_url": "https://m.example/7"}
        for route, body in (("", {"title": "x"}), ("/tags", {"add": ["x"]}), ("/links", {"add": ["x"]})):
            self.assertEqual(self.send("PATCH", "/api/entries/2026-01-01-0004" + route, body, 409), refused)


class InboxTest(ChangeCase):
    def setUp(self):
        super().setUp()
        for n, name in ((1, "Keep"), (2, "Note"), (3, "Junk")):
            self.entry(f"inbox/{name.lower()}.md", f"2026-01-01-000{n}", name, type="inbox")
        self.serve()

    def test_promote_redirect_and_discard(self):
        self.assertEqual(self.send("POST", "/api/inbox/2026-01-01-0001/promote", {"type": "how-to"}),
                         {"message": "promoted -> how-to/2026-01-01-0001-keep.md"})
        self.assertEqual(self.send("POST", "/api/inbox/2026-01-01-0002/redirect"),
                         {"message": "redirected -> journal/2026/01/2026-01-01.md"})
        self.assertEqual(self.send("DELETE", "/api/inbox/2026-01-01-0003"), {"message": "discarded junk.md"})
        self.assertEqual(self.get("/api/inbox"), {"items": []})
        self.assertIn("## Note\n\nbody\n", self.read("journal/2026/01/2026-01-01.md"))
        for method, route, body in (("POST", "/x/promote", {"type": "how-to"}), ("POST", "/x/redirect", None),
                                    ("DELETE", "/x", None)):
            self.assertEqual(self.send(method, "/api/inbox" + route, body, 404),
                             {"error": "no inbox item with id 'x'"})
        self.assertEqual(self.send("POST", "/api/inbox/x/promote", {"type": "journal"}, 400),
                         {"error": "type must be one of ['tutorial', 'how-to', 'reference', 'explanation']"})


class TodoTest(ChangeCase):
    def setUp(self):
        super().setUp()
        self.serve()

    def bd_calls(self):
        return [c[2:] for c in self.calls("bd")]

    def test_needs_bd(self):
        for method, route in (("POST", ""), ("PATCH", "/kb-1"), ("DELETE", "/kb-1"), ("POST", "/kb-1/deps"),
                              ("DELETE", "/kb-1/deps/kb-2"), ("POST", "/kb-1/close")):
            self.assertEqual(self.send(method, "/api/todo" + route, {}, 503), {"error": "bd CLI not found"})

    def test_create_update_and_delete(self):
        self.fake("bd", BD)
        made = self.send("POST", "/api/todo", {"title": " fix it ", "priority": 1, "labels": "a,b",
                                               "due": "2030-01-02", "description": "d"}, 201)
        self.assertEqual(made, {"message": "Created kb-1"})
        create = self.bd_calls()[-1]
        self.assertEqual(create[:9], ["create", "--title", "fix it", "--type", "task", "--priority", "1",
                                      "--description", "d"])
        self.assertEqual(create[9:12], ["--labels", "a,b", "--due"])
        self.assertEqual(create[12], "2030-01-02")
        self.assertEqual(self.send("POST", "/api/todo", {}, 400), {"error": "missing title"})
        self.assertEqual(self.send("PATCH", "/api/todo/kb-1", {"priority": 0, "assignee": "", "add_label": "x",
                                                               "remove_label": "y", "type": "bug", "due": ""}),
                         {"message": "ok kb-1"})
        self.assertEqual(self.bd_calls()[-1], ["update", "kb-1", "--priority", "0", "--type", "bug", "--assignee", "",
                                               "--add-label", "x", "--remove-label", "y", "--due", ""])
        self.assertEqual(self.send("PATCH", "/api/todo/kb-1", {"add_label": ""}, 400), {"error": "nothing to update"})
        self.assertEqual(self.send("PATCH", "/api/todo/kb-9", {"priority": 1}, 502), {"error": "no such issue"})
        self.assertEqual(self.send("DELETE", "/api/todo/kb-1", {"confirm": "kb-2"}, 400),
                         {"error": "confirmation required"})
        self.assertEqual(self.send("DELETE", "/api/todo/kb-1", {"confirm": "kb-1"}),
                         {"message": "did delete kb-1 --force"})

    def test_dependencies_and_actions(self):
        self.fake("bd", BD)
        self.send("POST", "/api/todo", {"title": "t"}, 201)
        self.assertEqual(self.send("POST", "/api/todo/kb-1/deps", {"target_id": " kb-2 ", "direction": "blocked_by"},
                                   201), {"message": "did dep add kb-1 kb-2"})
        self.assertEqual(self.send("DELETE", "/api/todo/kb-1/deps/kb-2?direction=blocks"),
                         {"message": "did dep remove kb-2 kb-1"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/deps", {"target_id": "kb-2"}, 400),
                         {"error": "need target_id and direction ('blocked_by' or 'blocks')"})
        self.assertEqual(self.send("DELETE", "/api/todo/kb-1/deps/kb-2", None, 400),
                         {"error": "need ?direction=blocked_by or ?direction=blocks"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/comment", {"text": " hi "}),
                         {"message": "did comment kb-1 hi"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/comment", {}, 400), {"error": "missing text"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/snooze", {}, 400), {"error": "missing until"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/snooze", {"until": "1d"}), {"message": "ok kb-1"})
        self.assertEqual([c[0] for c in self.bd_calls()[-2:]], ["defer", "update"])
        self.assertEqual(self.send("POST", "/api/todo/kb-1/unsnooze"), {"message": "ok kb-1"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/close"), {"message": "ok kb-1"})
        self.assertEqual(self.send("POST", "/api/todo/kb-1/explode", {}, 404), {"error": "unknown action 'explode'"})


class FolderAndPushTest(ChangeCase):
    def test_add_scan_ignore_and_remove(self):
        self.write("docs/how-to/run.md", "# Run\n", root=self.project)
        self.serve()
        scanned = self.send("POST", "/api/folders/scan", {"directory": self.tmp})
        self.assertEqual(scanned, {"directory": self.tmp, "ignored": [], "found": [
            {"name": "my-app", "path": self.project, "pages": 1, "types": ["how-to"], "added": False}]})
        self.assertEqual(self.send("POST", "/api/folders", {"path": f" {self.project} ", "name": " app "}),
                         {"name": "app", "path": self.project, "pages": 1})
        self.assertEqual(self.send("POST", "/api/folders", {"path": self.project}, 400),
                         {"error": "already added as 'app'"})
        other = os.path.join(self.tmp, "app")
        os.makedirs(other)
        taken = self.send("POST", "/api/folders", {"path": other, "name": "app"}, 400)
        self.assertEqual(taken["name_taken"], "app")
        self.assertEqual(self.send("DELETE", "/api/folders/app"), {"removed": "app"})
        self.assertEqual(self.send("DELETE", "/api/folders/app", status=400), {"error": "no folder named 'app'"})
        self.assertEqual(self.send("POST", "/api/folders/ignore", {"path": self.project}),
                         {"ignored": self.project, "removed": None})
        self.assertEqual(self.send("POST", "/api/folders/unignore", {"path": self.project}),
                         {"unignored": self.project})
        self.assertEqual(self.send("POST", "/api/folders/unignore", {"path": self.project}, 400),
                         {"error": f"not ignored: {self.project}"})
        for route, key in (("", "path"), ("/scan", "directory"), ("/ignore", "path"), ("/unignore", "path")):
            self.assertEqual(self.send("POST", "/api/folders" + route, {key: "relative"}, 400),
                             {"error": "give a full path, or one starting with ~/"})

    def test_open_a_page(self):
        page = self.write("docs/run.md", "# Run\n", root=self.project)
        self.ok("folders", "add", self.project)
        self.env["EDITOR"] = ""
        opener = "open" if os.uname().sysname == "Darwin" else "xdg-open"
        self.serve()
        self.assertEqual(self.send("POST", "/api/folders/my-app/open", {"path": "run"}),
                         {"opened": page, "with": opener})
        for _ in range(100):
            if self.calls(opener):
                break
            time.sleep(0.05)
        self.assertEqual(self.calls(opener)[0][-1], page)
        self.assertEqual(self.send("POST", "/api/folders/my-app/open", {"path": "no"}, 404),
                         {"error": "no page 'no.md' in 'my-app'"})

    def test_push(self):
        self.serve()
        self.assertEqual(self.send("POST", "/api/push"),
                         {"ok": False, "message": "no upstream configured -- `git push -u <remote> <branch>` "
                                                  "once to set one"})
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--quiet", "--bare", remote)
        self.git("commit", "--quiet", "--allow-empty", "-m", "one")
        self.git("remote", "add", "origin", remote)
        branch = self.git("branch", "--show-current").strip()
        self.git("push", "--quiet", "-u", "origin", branch)
        self.assertEqual(self.send("POST", "/api/push"), {"ok": True, "message": f"origin/{branch}"})

    def test_unknown_routes(self):
        self.serve()
        self.assertEqual(self.send("POST", "/api/nothing", {}, 404), {"error": "no route for POST /api/nothing"})


if __name__ == "__main__":
    unittest.main()
