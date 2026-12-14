"""Scenarios for the commands that call other tools: bd, git remotes, sops and the reminders."""
import os

from .fake_bd import BD
from .scenario import Scenario


class WithoutTheToolsScenario(Scenario):
    def test_every_command_that_needs_a_tool_the_machine_lacks(self):
        for args in (("todo",), ("todo", "--json"), ("todo", "--all"), ("todo", "-a", "Buy milk"), ("todo", "-a"),
                     ("todo", "snooze", "kb-1", "1h"), ("todo", "unsnooze", "kb-1"), ("todo", "due", "kb-1", "none"),
                     ("todo", "bogus"), ("bd", "list"), ("bd",), ("bd", "--help"), ("push",), ("secrets",),
                     ("remind",), ("remind", "list"), ("remind", "check"), ("remind", "test"), ("remind", "status"),
                     ("remind", "bogus"), ("remind", "push"), ("remind", "push", "status"), ("remind", "push", "devices"),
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
                     ("remind",), ("remind", "list"), ("remind", "check"), ("remind", "status"), ("remind", "test"),
                     ("remind", "install", "--interval-minutes", "0"), ("remind", "install", "--interval-minutes", "x"),
                     ("remind", "check", "--repeat-hours", "x"), ("remind", "uninstall"), ("remind", "status"),
                     ("remind", "push", "setup", "https://example.invalid/w"), ("remind", "push", "status"),
                     ("remind", "push", "off"), ("remind", "push", "status"), ("remind", "push", "init", "out"),
                     ("remind", "push", "init", "out"), ("secrets",), ("secrets", "extra")):
            self.step(*args)
        self.tree(skip=(".git", ".pkb", "out"))
        self.check("secrets-reminders")
