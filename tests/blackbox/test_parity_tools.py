"""Scenarios for the commands that call other tools: bd, git remotes, sops and the reminders."""
import os

from .fake_bd import BD
from .scenario import Scenario, WebScenario


class WithoutTheToolsScenario(Scenario):
    def test_every_command_that_needs_a_tool_the_machine_lacks(self):
        for args in (("todo",), ("todo", "--json"), ("todo", "--all"), ("todo", "-a", "Buy milk"), ("todo", "-a"),
                     ("todo", "snooze", "kb-1", "1h"), ("todo", "unsnooze", "kb-1"), ("todo", "due", "kb-1", "none"),
                     ("todo", "bogus"), ("bd", "list"), ("bd",), ("bd", "--help"), ("push",), ("secrets",),
                     ("remind",), ("remind", "list"), ("remind", "check"), ("remind", "bogus"), ("remind", "push"), ("remind", "push", "status"), ("remind", "push", "devices"),
                     ("remind", "push", "sync"), ("remind", "push", "off"), ("remind", "push", "setup"),
                     ("remind", "push", "setup", "not a url"), ("remind", "push", "deploy"), ("remind", "push", "bogus"),
                     ("sync", "github"), ("sync", "gitlab"), ("sync", "beads"), ("sync", "memos"), ("sync", "bogus"),
                     ("sync",), ("report",), ("report", "--json")):
            self.step(*args)
        self.tree()
        self.check("without-tools")


class PushScenario(Scenario):
    def test_pushing_the_data_repo(self):
        self.step("push")
        self.step("new", "how-to", "First", "--body", "text")
        self.step("push")
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--bare", "--quiet", remote, cwd=self.tmp)
        self.git("remote", "add", "origin", remote)
        self.step("push")
        branch = self.git("rev-parse", "--abbrev-ref", "HEAD").strip()
        self.git("push", "--quiet", "-u", "origin", branch)
        self.step("push")
        self.step("new", "how-to", "Second", "--body", "text")
        self.step("push")
        self.step("push")
        # the remote moves on, so the next push is behind it
        other = os.path.join(self.tmp, "other")
        self.git("clone", "--quiet", remote, other, cwd=self.tmp)
        self.put("note.txt", "x", root=other)
        self.git("add", "-A", cwd=other)
        self.git("commit", "--quiet", "-m", "other", cwd=other)
        self.git("push", "--quiet", cwd=other)
        self.step("new", "how-to", "Third", "--body", "text")
        self.step("push")
        self.git("remote", "set-url", "origin", os.path.join(self.tmp, "gone.git"))
        self.step("push")
        self.step("push", "extra")
        self.check("push")


class SecretsAndRemindersScenario(Scenario):
    def test_secrets_and_the_reminder_commands(self):
        self.fake("bd", BD)
        self.fake("sops", "print('{}')")
        for args in (("todo", "-a", "Pay rent", "--due", "2099-01-01"), ("todo", "-a", "Low", "-p", "9"),
                     ("todo", "-a", "Typed", "-t", "bogus"), ("todo", "-a", "Mix", "-l", "a,b", "-d", "long text", "--json"),
                     ("todo", "-a"), ("todo", "--json"), ("todo", "--plain"), ("todo", "--all", "--json"),
                     ("todo", "due", "kb-1", "2098-01-01"), ("todo", "due", "kb-1", "none"), ("todo", "due", "kb-1", "gibberish"),
                     ("todo", "due", "kb-1"), ("todo", "snooze", "kb-1"), ("todo", "snooze", "kb-1", "gibberish"),
                     ("todo", "snooze", "kb-9", "1h"), ("todo", "unsnooze", "kb-9"), ("todo", "unsnooze"),
                     ("remind",), ("remind", "list"), ("remind", "check"),
                     ("remind", "install", "--interval-minutes", "x"), ("remind", "check", "--repeat-hours", "x"),
                     ("remind", "push", "setup", "https://example.invalid/w"), ("remind", "push", "status"),
                     ("remind", "push", "off"), ("remind", "push", "status"), ("remind", "push", "init", "out"),
                     ("remind", "push", "init", "out"), ("secrets",), ("secrets", "extra")):
            self.step(*args)
        self.tree(skip=(".git", ".pkb", "out"))
        self.check("secrets-reminders")


class DoctorScenario(Scenario):
    def test_the_states_a_data_repo_and_its_tools_can_be_in(self):
        self.entry("how-to/a.md", "2026-01-01-0001")
        self.step("doctor")
        self.step("index")
        self.step("doctor")
        self.step("setup")
        self.step("doctor")
        self.step("doctor", "--json")
        hook = os.path.join(self.root, ".git", "hooks", "pre-commit")
        with open(hook, encoding="utf-8") as f:
            real = f.read()
        self.put(".git/hooks/pre-commit", "#!/bin/sh\necho mine\n")
        self.step("doctor")
        self.put(".git/hooks/pre-commit", '#!/bin/sh\n# pkb-managed-hook -- x\nexec "/no/such/python" -m x\n')
        self.step("doctor")
        self.put(".git/hooks/pre-commit", '#!/bin/sh\n# pkb-managed-hook -- x\nexec "/bin/sh" -m x\n')
        self.step("doctor")
        self.put(".git/hooks/pre-commit", real)
        self.step("doctor")
        self.put(".pkb/fts.db", "not a database")
        self.step("doctor")
        os.remove(os.path.join(self.root, ".pkb", "fts.db"))
        self.step("doctor")
        self.fake("bd", BD)
        self.step("doctor")
        os.makedirs(os.path.join(self.root, ".beads"))
        self.step("doctor")
        self.put(".git/info/exclude", ".beads/\n")
        self.step("doctor")
        self.put(".pkb/config.yml", "secrets: sops\n")
        self.fake("sops", "print('{}')")
        self.step("doctor")
        self.put(".pkb/secrets.enc.env", "x")
        self.step("doctor")
        self.fake("gh", "if args[:2] == ['auth', 'status']:\n    sys.exit(0)")
        self.fake("glab", "if args[:2] == ['auth', 'status']:\n    sys.exit(1)")
        self.fake("rg", "")
        self.fake("fzf", "")
        self.step("doctor")
        self.put(".pkb/cursors.json", '{"github": {"last": "garbage"}, "gitlab": null, "memos": 3}')
        self.step("doctor")
        self.put(".pkb/cursors.json", "[1]")
        self.step("doctor")
        self.step("doctor", "--json")
        self.tree()
        self.check("doctor-states")

    def test_a_data_repo_that_is_not_a_git_repo(self):
        import shutil
        shutil.rmtree(os.path.join(self.root, ".git"))
        self.entry("how-to/a.md", "2026-01-01-0001")
        for args in (("doctor",), ("setup",), ("doctor",), ("new", "how-to", "X", "--body", "t"), ("push",), ("index",), ("status",)):
            self.step(*args)
        self.tree()
        self.check("doctor-no-git")


FAILING = """
mode = os.environ.get("FAKE_MODE", "ok")
if mode == "fail":
    sys.stderr.write("it broke: no network\\n")
    sys.exit(1)
elif mode == "junk":
    print("this is not json")
elif mode == "empty":
    print("[]")
elif mode == "object":
    print(json.dumps({"beads": [{"id": "b-1", "title": "A bead", "status": "open", "updated_at": "2026-01-02T00:00:00Z"}]}))
else:
    print(json.dumps([{"id": 7, "number": 7, "iid": 7, "title": "An issue", "state": "open", "body": "text",
                       "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z",
                       "html_url": "https://example.invalid/7", "web_url": "https://example.invalid/7",
                       "labels": [], "user": {"login": "me"}, "author": {"username": "me"}}]))
"""


class SyncErrorsScenario(Scenario):
    def test_what_the_sources_say_when_their_tools_fail(self):
        self.entry("how-to/a.md", "2026-01-01-0001")
        for tool in ("gh", "glab", "bd"):
            self.fake(tool, FAILING)
        self.env.update(PKB_GITHUB_REPO="me/app", PKB_GITLAB_PROJECT="me/app", PKB_BEADS_DIR=self.root)
        for source in ("github", "gitlab", "beads"):
            for mode in ("fail", "junk", "empty", "ok", "object", "ok") if source == "beads" else ("fail", "junk", "empty", "ok"):
                self.note(f"{source} {mode}")
                self.step("sync", source, env={"FAKE_MODE": mode})
        self.step("sync", "all", env={"FAKE_MODE": "fail"})
        self.step("sync", "all", env={"FAKE_MODE": "ok"})
        self.step("doctor", env={"FAKE_MODE": "fail"})
        self.step("report")
        self.tree(skip=(".git",))
        self.check("sync-errors")

    def test_memos_that_cannot_be_reached(self):
        self.entry("how-to/a.md", "2026-01-01-0001")
        for url in ("http://127.0.0.1:9", "not a url", "gopher://127.0.0.1:9", "http://127.0.0.1:9/"):
            self.note(url)
            self.step("sync", "memos", env={"PKB_MEMOS_URL": url, "PKB_MEMOS_TOKEN": "t"})
        self.step("sync", "memos", env={"PKB_MEMOS_URL": "http://127.0.0.1:9"})
        self.step("sync", "memos")
        self.step("sync", "all", env={"PKB_MEMOS_URL": "http://127.0.0.1:9", "PKB_MEMOS_TOKEN": "t"})
        self.tree(skip=(".git",))
        self.check("sync-memos-errors")


class WebScenarioTest(WebScenario):
    def test_every_route_with_good_and_bad_requests(self):
        self.fake("bd", BD)
        for n, (id, type) in enumerate((("2026-01-01-0001", "how-to"), ("2026-01-01-0002", "reference"))):
            self.entry(f"{type}/e{n}.md", id, title=f"Entry {n}", extra="")
        self.put("inbox/2026-01-01-0003-a-thought.md",
                 '---\nid: 2026-01-01-0003\ncreated: "2026-01-01T00:00:00+00:00"\nupdated: "2026-01-01T00:00:00+00:00"\n'
                 'type: inbox\nextension: null\nsource: manual\nsource_id: null\ntags: []\nlinks: []\ntitle: "a thought"\n---\ntext\n')
        self.put(".pkb/config.yml", "semantic:\n  enabled: false\n")
        self.step("index")
        self.serve()
        calls = (
            ("GET", "/api/health"), ("GET", "/api/tags"), ("GET", "/api/feed"), ("GET", "/api/feed?limit=1"),
            ("GET", "/api/feed?limit=x"), ("GET", "/api/entries"), ("GET", "/api/entries?type=how-to"),
            ("GET", "/api/entries?type=bogus"), ("GET", "/api/entries?tag=nope"), ("GET", "/api/entries/2026-01-01-0001"),
            ("GET", "/api/entries/missing"), ("GET", "/api/entries/2026-01-01-0001/links"), ("GET", "/api/entries/missing/links"),
            ("GET", "/api/search"), ("GET", "/api/search?q="), ("GET", "/api/search?q=entry"), ("GET", "/api/search?q=entry&type=how-to"),
            ("GET", "/api/search?q=entry&mode=keyword"), ("GET", "/api/search?q=%22unterminated"), ("GET", "/api/search?q=entry&limit=x"),
            ("POST", "/api/capture", {}), ("POST", "/api/capture", {"text": ""}), ("POST", "/api/capture", {"text": "  "}),
            ("POST", "/api/capture", {"text": "a captured thought"}), ("POST", "/api/capture", None, "{not json"),
            ("POST", "/api/entries", {}), ("POST", "/api/entries", {"type": "how-to"}), ("POST", "/api/entries", {"type": "bogus", "title": "x"}),
            ("POST", "/api/entries", {"type": "how-to", "title": "From the web", "body": "text", "tags": ["a", "b"]}),
            ("POST", "/api/entries", {"type": "how-to", "title": "From the web", "tags": "notalist"}),
            ("PATCH", "/api/entries/2026-01-01-0001/tags", {"add": ["x"]}), ("PATCH", "/api/entries/2026-01-01-0001/tags", {"remove": ["x"]}),
            ("PATCH", "/api/entries/2026-01-01-0001/tags", {}), ("PATCH", "/api/entries/missing/tags", {"add": ["x"]}),
            ("PATCH", "/api/entries/2026-01-01-0001/tags", {"add": "x"}),
            ("PATCH", "/api/entries/2026-01-01-0001/links", {"add": ["2026-01-01-0002"]}),
            ("PATCH", "/api/entries/2026-01-01-0001/links", {"add": ["nothing"]}), ("PATCH", "/api/entries/2026-01-01-0001/links", {"remove": ["2026-01-01-0002"]}),
            ("PATCH", "/api/entries/2026-01-01-0001", {"body": "new body"}), ("PATCH", "/api/entries/2026-01-01-0001", {"title": "New title"}),
            ("PATCH", "/api/entries/2026-01-01-0001", {}), ("PATCH", "/api/entries/missing", {"body": "x"}), ("PATCH", "/api/entries/2026-01-01-0001", None, "[1]"),
            ("GET", "/api/inbox"), ("POST", "/api/inbox/2026-01-01-0003/promote", {"type": "how-to"}), ("POST", "/api/inbox/missing/promote", {"type": "how-to"}),
            ("POST", "/api/inbox/2026-01-01-0003/promote", {}), ("POST", "/api/inbox/2026-01-01-0003/redirect", {"to": "2026-01-01-0002"}),
            ("DELETE", "/api/inbox/missing"), ("DELETE", "/api/inbox/2026-01-01-0003"), ("GET", "/api/inbox"),
            ("GET", "/api/todo"), ("GET", "/api/todo?all=1"), ("POST", "/api/todo", {}), ("POST", "/api/todo", {"title": "Do it", "due": "2099-01-01"}),
            ("PATCH", "/api/todo/kb-1", {"title": "Renamed"}),
            ("PATCH", "/api/todo/kb-9", {"title": "x"}), ("PATCH", "/api/todo/kb-1", {}),
            ("GET", "/api/todo/kb-1/deps"), ("POST", "/api/todo/kb-1/deps", {"target": "kb-2", "direction": "blocked_by"}),
            ("POST", "/api/todo/kb-1/deps", {}), ("POST", "/api/todo/kb-1/deps", {"target": "kb-2", "direction": "sideways"}),
            ("DELETE", "/api/todo/kb-1/deps/kb-2"), ("POST", "/api/todo/kb-1/snooze", {"until": "2099-01-01"}), ("POST", "/api/todo/kb-1/snooze", {}),
            ("POST", "/api/todo/kb-1/unsnooze", {}), ("POST", "/api/todo/kb-1/close", {}), ("POST", "/api/todo/kb-1/comment", {"text": "hi"}),
            ("POST", "/api/todo/kb-1/comment", {}), ("POST", "/api/todo/kb-1/bogus", {}), ("DELETE", "/api/todo/kb-9"),
            ("POST", "/api/index", {}), ("POST", "/api/validate", {}), ("GET", "/api/doctor"), ("GET", "/api/admin/triage"),
            ("GET", "/api/admin/journal-months"), ("POST", "/api/admin/rollup", {}), ("POST", "/api/admin/rollup", {"month": "2026-01"}),
            ("POST", "/api/admin/rollup", {"month": "bogus"}), ("GET", "/api/admin/config"), ("PATCH", "/api/admin/config", {"editor": "vim"}),
            ("PATCH", "/api/admin/config", {"editor": 3}), ("PATCH", "/api/admin/config", {"bogus": 1}), ("PATCH", "/api/admin/config", {}),
            ("GET", "/api/admin/config"), ("GET", "/api/admin/status"), ("GET", "/api/admin/reminders"),
            ("POST", "/api/admin/reminders/bogus", {}), ("POST", "/api/admin/reminders/install", {"interval_minutes": 0}),
            ("POST", "/api/admin/reminders/install", {"interval_minutes": "x"}), ("GET", "/api/admin/services"),
            ("POST", "/api/admin/services/bogus/install", {}), ("POST", "/api/admin/services/web/bogus", {}),
            ("POST", "/api/admin/services/sync/install", {"interval_minutes": 0}), ("POST", "/api/admin/services/sync/install", {"interval_minutes": "x"}),
            ("GET", "/api/folders"), ("POST", "/api/folders", {}), ("POST", "/api/folders", {"path": "/nonexistent"}),
            ("POST", "/api/folders/scan", {}), ("POST", "/api/folders/scan", {"path": "/nonexistent"}), ("POST", "/api/folders/ignore", {}),
            ("POST", "/api/folders/unignore", {}), ("DELETE", "/api/folders/nothing"), ("GET", "/api/folders/nothing"),
            ("GET", "/api/folders/nothing/page"), ("GET", "/api/folders/nothing/file"), ("POST", "/api/folders/nothing/open", {}),
            ("GET", "/api/nothing"), ("POST", "/api/health", {}), ("DELETE", "/api/entries/2026-01-01-0001"),
            ("GET", "/api/entries/2026-01-01-0001"), ("GET", "/api/feed"),
        )
        for method, path, *rest in calls:
            self.call(method, path, *rest)
        self.tree(skip=(".git",))
        self.step("search", "entry")
        self.check("web-routes")


class LookBackScenario(Scenario):
    def test_journal_looks_back_from_today(self):
        for label, day in self.look_back_days():
            year, month, _ = day.split("-")
            self.put(f"journal/{year}/{month}/{day}.md", f"---\ntitle: {day}\n---\n\n- 09:00 note from {day}\n")
        self.put("journal/summaries/2026-01.md", "a summary\n")
        for args in (("journal", "--plain"), ("journal", "--plain", "--json"), ("journal", "list", "--limit", "3"), ("index",),
                     ("recent",), ("recent", "--json"), ("recent", "--limit", "2"), ("recent", "--type", "journal"),
                     ("journal", "--plain"), ("journal", "-m", "today note"), ("journal", "--plain")):
            self.step(*args)
        self.check("journal-look-back")


class OddInboxScenario(Scenario):
    def test_an_inbox_with_things_that_are_not_items(self):
        self.put("inbox/notes.txt", "not markdown\n")
        self.put("inbox/broken.md", "---\nid: [\n---\n")
        self.put("inbox/bare.md", "no frontmatter at all\n")
        self.put("inbox/no-created.md", "---\nid: 2026-01-01-0001\ntype: inbox\ntitle: No created\n---\ntext\n")
        self.put("inbox/no-id.md", "---\ncreated: 2026-01-01T00:00:00+00:00\ntype: inbox\ntitle: No id\n---\ntext\n")
        self.put("inbox/bad-date.md", "---\nid: 2026-01-01-0002\ncreated: yesterday\ntype: inbox\ntitle: Bad date\n---\ntext\n")
        self.put("inbox/nested/deep.md", "---\nid: 2026-01-01-0003\ncreated: 2025-01-01T00:00:00+00:00\ntype: inbox\ntitle: Deep\n---\ntext\n")
        for args in (("inbox",), ("inbox", "--json"), ("triage",), ("triage", "--json"), ("inbox", "2026-01-01-0001"),
                     ("inbox", "2026-01-01-0001", "bogus"), ("inbox", "2026-01-01-0002", "how-to"), ("inbox", "2026-01-01-0003", "discard"),
                     ("inbox", "nothing", "discard"), ("inbox", "2026-01-01-0001", "redirect"), ("inbox", "2026-01-01-0001", "redirect", "nothing"),
                     ("inbox",), ("triage",), ("validate",), ("index",), ("doctor",)):
            self.step(*args)
        self.tree()
        self.check("odd-inbox")
