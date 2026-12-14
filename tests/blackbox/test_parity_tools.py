"""Scenarios for the commands that call other tools: bd, git remotes, sops and the reminders."""
import os

from .fake_bd import BD
from .scenario import Scenario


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
