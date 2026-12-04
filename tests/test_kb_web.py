"""End-to-end tests for kb web: starts the real server on an ephemeral
localhost port against a throwaway data repo and talks to it over HTTP."""
import http.client
import json
import os
import sys
import tempfile
import threading
import unittest
from unittest import mock


from fakes import patched_kb_web  # noqa: E402
from pkb_cli import folders  # noqa: E402
from pkb_cli import kb_web  # noqa: E402
from pkb_cli import pkb_common as pc  # noqa: E402
from pkb_cli import pkb_entries  # noqa: E402
from pkb_cli import search  # noqa: E402


class KbWebTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls._tmp = tempfile.TemporaryDirectory()
        cls.root = os.path.realpath(cls._tmp.name)
        for d in list(pc.TYPE_DIR.values()) + ["inbox", "journal", "sources/memos", ".pkb"]:
            os.makedirs(os.path.join(cls.root, d), exist_ok=True)
        # no FTS database in the throwaway repo; reindexing isn't under test here
        cls._patch = mock.patch.object(pkb_entries, "_reindex_fast", lambda root: None)
        cls._patch.start()
        with open(os.path.join(cls.root, ".pkb", "secret.txt"), "w") as f:
            f.write("nope")
        with open(os.path.join(cls.root, "sources", "memos", "clip.bin"), "wb") as f:
            f.write(bytes(range(100)))
        # folders added on this machine stay out of the tests
        cls._env = mock.patch.dict(os.environ, {"KB_CONFIG_DIR": os.path.join(cls.root, "cfg")})
        cls._env.start()
        kb_web.Handler.root = cls.root
        cls.httpd = kb_web.Server(("127.0.0.1", 0), kb_web.Handler)
        cls.port = cls.httpd.server_address[1]
        cls.thread = threading.Thread(target=cls.httpd.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.httpd.shutdown()
        cls.httpd.server_close()
        cls._patch.stop()
        cls._env.stop()
        cls._tmp.cleanup()

    def request(self, method, path, body=None, headers=None):
        conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
        data = json.dumps(body) if body is not None else None
        conn.request(method, path, body=data, headers=headers or {})
        resp = conn.getresponse()
        raw = resp.read()
        conn.close()
        return resp.status, resp.getheaders(), raw

    def json(self, method, path, body=None):
        status, _, raw = self.request(method, path, body)
        return status, json.loads(raw)

    def test_health(self):
        self.assertEqual(self.json("GET", "/api/health"), (200, {"ok": True, "root": self.root}))

    def test_entry_links_lists_forward_links_and_backlinks_with_titles(self):
        _, target = self.json("POST", "/api/entries", {"type": "how-to", "title": "Link target"})
        _, source = self.json("POST", "/api/entries", {"type": "reference", "title": "Points at it", "links": [target["id"]]})
        status, links = self.json("GET", f"/api/entries/{target['id']}/links")
        self.assertEqual(status, 200)
        self.assertEqual(links["forward"], [])
        self.assertEqual([(b["id"], b["title"]) for b in links["backlinks"]], [(source["id"], "Points at it")])
        self.assertEqual(self.json("GET", f"/api/entries/{source['id']}/links")[1]["forward"], [target["id"]])
        self.assertEqual(self.json("GET", "/api/entries/nope/links")[0], 404)

    def test_create_entry_validates_and_roundtrips(self):
        self.assertEqual(self.json("POST", "/api/entries", {"type": "how-to", "title": " "})[0], 400)
        self.assertEqual(self.json("POST", "/api/entries", {"type": "bogus", "title": "T"})[0], 400)
        status, created = self.json("POST", "/api/entries", {"type": "how-to", "title": "Web made", "tags": ["a"]})
        self.assertEqual(status, 201)
        status, shown = self.json("GET", f"/api/entries/{created['id']}")
        self.assertEqual(status, 200)
        self.assertEqual(shown["frontmatter"]["tags"], ["a"])
        self.assertIsNone(shown["readonly"])
        status, tags = self.json("PATCH", f"/api/entries/{created['id']}/tags", {"add": ["b"]})
        self.assertEqual((status, tags), (200, {"tags": ["a", "b"]}))

    def test_unknown_entry_is_404(self):
        self.assertEqual(self.json("GET", "/api/entries/nope")[0], 404)
        self.assertEqual(self.json("PATCH", "/api/entries/nope/tags", {"add": ["x"]})[0], 404)

    def test_readonly_mirror_rejects_edits_with_409(self):
        path = os.path.join(self.root, "sources", "memos", "m1.md")
        fm = {"id": "20260101-0000", "created": pc.now_iso(), "updated": pc.now_iso(), "type": "source",
              "extension": "source", "source": "memos", "source_id": "1", "tags": [], "links": [], "title": "m"}
        pc.write_entry_readonly(path, fm, "body\n\n[Memo](https://memos.example/memos/1)\n")
        status, shown = self.json("GET", "/api/entries/20260101-0000")
        self.assertEqual(shown["readonly"], {"label": "Memo", "url": "https://memos.example/memos/1"})
        status, err = self.json("PATCH", "/api/entries/20260101-0000/tags", {"add": ["x"]})
        self.assertEqual(status, 409)
        self.assertTrue(err["readonly"])

    def test_unknown_route_is_404(self):
        self.assertEqual(self.json("POST", "/api/nope", {})[0], 404)

    def test_static_serving_blocks_traversal_and_dot_pkb(self):
        self.assertEqual(self.request("GET", "/")[0], 200)
        self.assertEqual(self.request("GET", "/.pkb/secret.txt")[0], 404)
        self.assertEqual(self.request("GET", "/sources/../.pkb/secret.txt")[0], 404)
        self.assertEqual(self.request("GET", "/sources/%2e%2e/.pkb/secret.txt")[0], 404)
        self.assertEqual(self.request("GET", "/../../etc/passwd")[0], 404)

    def test_range_requests(self):
        status, headers, raw = self.request("GET", "/sources/memos/clip.bin", headers={"Range": "bytes=10-19"})
        self.assertEqual(status, 206)
        self.assertEqual(raw, bytes(range(10, 20)))
        self.assertEqual(dict(headers)["Content-Range"], "bytes 10-19/100")
        status, _, raw = self.request("GET", "/sources/memos/clip.bin", headers={"Range": "bytes=-5"})
        self.assertEqual((status, raw), (206, bytes(range(95, 100))))
        status, _, raw = self.request("GET", "/sources/memos/clip.bin")
        self.assertEqual((status, len(raw)), (200, 100))

    def test_serve_on_busy_port_opens_existing_instance(self):
        with mock.patch.object(kb_web.webbrowser, "open") as opened:
            rc = kb_web.serve(self.root, self.port, open_browser=True)
        self.assertEqual(rc, 0)
        opened.assert_called_once_with(f"http://127.0.0.1:{self.port}/")

    def test_serve_on_port_held_by_something_else_fails(self):
        import socket
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            sock.listen(1)
            with mock.patch.object(kb_web.webbrowser, "open") as opened:
                rc = kb_web.serve(self.root, sock.getsockname()[1], open_browser=True)
        self.assertEqual(rc, 1)
        opened.assert_not_called()

    # ---------- admin ----------

    def test_admin_status_reports_version_and_sources(self):
        with patched_kb_web() as kb:
            kb.health.push_status.return_value = {"is_git": False, "upstream": None, "ahead": None, "behind": None}
            kb.health.doctor_checks.return_value = (["fine"], [])
            kb.pkb_entries.inbox_list.return_value = []
            kb.todos.bd_available.return_value = False
            kb.sources.discover_sync_sources.return_value = {"memos": "sync_memos.py"}
            kb.kb_web.__version__ = "9.9.9"
            status, data = self.json("GET", "/api/admin/status")
        self.assertEqual(status, 200)
        self.assertEqual((data["version"], data["sources"], data["busy"], data["root"]),
                         ("9.9.9", ["memos"], False, self.root))

    # ---------- todo reminders ----------

    def test_todo_snooze_and_unsnooze_route_to_bd_helpers(self):
        with patched_kb_web() as kb:
            kb.todos.bd_available.return_value = True
            kb.todos.bd_snooze.return_value = "snoozed"
            kb.todos.bd_unsnooze.return_value = "woken"
            self.assertEqual(self.json("POST", "/api/todo/t-1/snooze", {"until": "1h"}), (200, {"message": "snoozed"}))
            kb.todos.bd_snooze.assert_called_once_with(self.root, "t-1", "1h")
            self.assertEqual(self.json("POST", "/api/todo/t-1/snooze", {})[0], 400)
            self.assertEqual(self.json("POST", "/api/todo/t-1/unsnooze", {}), (200, {"message": "woken"}))
            kb.todos.bd_unsnooze.assert_called_once_with(self.root, "t-1")

    def test_todo_due_flows_through_create_and_patch(self):
        with patched_kb_web() as kb:
            kb.todos.bd_available.return_value = True
            kb.todos.bd_create.return_value = "created"
            kb.todos.bd_update.return_value = "updated"
            self.assertEqual(self.json("POST", "/api/todo", {"title": "email", "due": " tomorrow "})[0], 201)
            self.assertEqual(kb.todos.bd_create.call_args.kwargs["due"], "tomorrow")
            self.assertEqual(self.json("PATCH", "/api/todo/t-1", {"due": ""})[0], 200)  # "" clears, still an update
            self.assertEqual(kb.todos.bd_update.call_args.kwargs["due"], "")

    def test_index_html_tags_balance_and_scripts_are_not_inside_a_template(self):
        """A dropped </template> swallows everything after it -- including the <script>
        tags -- so the page loads blank with no error anywhere. Catch that statically."""
        from html.parser import HTMLParser
        void = {"meta", "link", "input", "br", "img", "hr", "source", "area", "base", "col", "embed", "wbr"}

        class Check(HTMLParser):
            def __init__(self):
                super().__init__()
                self.stack, self.problems, self.script_depths = [], [], []

            def handle_starttag(self, tag, attrs):
                if tag == "script":
                    self.script_depths.append([t for t in self.stack if t == "template"])
                if tag not in void:
                    self.stack.append(tag)

            def handle_endtag(self, tag):
                if tag in void:
                    return
                if not self.stack or self.stack[-1] != tag:
                    self.problems.append(f"</{tag}> at line {self.getpos()[0]} closes <{self.stack[-1] if self.stack else None}>")
                    if tag in self.stack:
                        while self.stack.pop() != tag:
                            pass
                else:
                    self.stack.pop()

        path = os.path.join(os.path.dirname(kb_web.__file__), "templates", "web", "index.html")
        with open(path, encoding="utf-8") as f:
            check = Check()
            check.feed(f.read())
        self.assertEqual(check.problems, [])
        self.assertEqual(check.stack, [])
        self.assertTrue(check.script_depths)
        self.assertTrue(all(not inside for inside in check.script_depths))

    def _reminders(self, **over):
        info = {"supported": True, "kind": "launchd", "installed": True, "running": False, "detail": None,
                "healthy": False, "message": "m", "interval_minutes": 5,
                "notifier": {"app_built": True, "terminal_notifier": True,
                             "authorization": "denied", "allowed": False}}
        info.update(over)
        return info

    def test_reminders_state_and_action_validation(self):
        with patched_kb_web() as kb:
            kb.reminders.reminders_info.return_value = self._reminders()
            status, data = self.json("GET", "/api/admin/reminders")
            self.assertEqual((status, data["notifier"]["authorization"]), (200, "denied"))
            self.assertEqual(self.json("POST", "/api/admin/reminders/bogus", {})[0], 404)
            for bad in (0, "x", 10081):
                self.assertEqual(self.json("POST", "/api/admin/reminders/install", {"interval_minutes": bad})[0], 400, bad)
            kb.reminders.reminders_info.return_value = {"supported": False}
            self.assertEqual(self.json("POST", "/api/admin/reminders/test", {})[0], 400)

    def test_reminders_test_reports_the_notifications_outcome_and_fresh_state(self):
        with patched_kb_web() as kb:
            kb.reminders.reminders_info.return_value = self._reminders()
            kb.notifier.send_test_notification.return_value = (False, "allow it in Settings")
            status, data = self.json("POST", "/api/admin/reminders/test", {})
        self.assertEqual(status, 200)
        self.assertFalse(data["ok"])
        self.assertEqual(data["message"], "allow it in Settings")
        self.assertIn("reminders", data)

    def test_reminders_open_settings_only_on_macos_and_forces_the_open(self):
        with patched_kb_web() as kb:
            kb.reminders.reminders_info.return_value = self._reminders()
            kb.notifier.open_notification_settings.return_value = True
            self.assertEqual(self.json("POST", "/api/admin/reminders/open-settings", {}), (200, {"ok": True}))
            kb.notifier.open_notification_settings.assert_called_once_with(force=True)
            kb.notifier.open_notification_settings.return_value = False
            self.assertEqual(self.json("POST", "/api/admin/reminders/open-settings", {})[0], 502)
            kb.reminders.reminders_info.return_value = self._reminders(kind="systemd")
            self.assertEqual(self.json("POST", "/api/admin/reminders/open-settings", {})[0], 400)

    def test_reminders_install_passes_interval_and_reports_the_permission_result(self):
        with patched_kb_web() as kb:
            kb.reminders.reminders_info.return_value = self._reminders(installed=False)
            kb.reminders.reminders_install.return_value = (0, False, "macOS isn't allowing it yet")
            status, data = self.json("POST", "/api/admin/reminders/install", {"interval_minutes": 10})
        self.assertEqual(status, 200)
        kb.reminders.reminders_install.assert_called_once_with(self.root, 10)
        self.assertEqual((data["ok"], data["notifications_ok"]), (True, False))
        self.assertIn("isn't allowing", data["output"])

    def test_reminders_install_failure_is_not_ok(self):
        with patched_kb_web() as kb:
            kb.reminders.reminders_info.return_value = self._reminders(installed=False)
            kb.reminders.reminders_install.return_value = (1, False, "")
            status, data = self.json("POST", "/api/admin/reminders/install", {})
        self.assertEqual((status, data["ok"]), (200, False))

    def test_mutating_requests_refuse_cross_origin(self):
        for headers in ({"Origin": "https://evil.example"}, {"Host": "evil.example"}):
            conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
            conn.request("POST", "/api/admin/setup", body="{}", headers=headers)
            resp = conn.getresponse()
            resp.read()
            conn.close()
            self.assertEqual(resp.status, 403, headers)

    def test_requests_under_another_host_name_are_refused(self):
        # DNS rebinding: a website pointing its own name at 127.0.0.1 must not read anything
        paths = ("/", "/app.js", "/sources/x.png", "/api/health", "/api/entries", "/api/entries/x", "/api/feed",
                 "/api/search?q=x", "/api/todo", "/api/events", "/api/admin/config", "/api/folders")
        for host in ("evil.example", f"evil.example:{self.port}", "127.0.0.1.evil.example", ""):
            for path in paths:
                self.assertEqual(self.request("GET", path, headers={"Host": host})[0], 403, (host, path))
        for host in (f"127.0.0.1:{self.port}", f"localhost:{self.port}", f"[::1]:{self.port}", "localhost"):
            self.assertEqual(self.request("GET", "/api/health", headers={"Host": host})[0], 200, host)

    def test_events_send_the_data_version_on_connecting_and_when_it_changes(self):
        db = os.path.join(self.root, ".pkb", "fts.db")
        existed = os.path.exists(db)
        os.makedirs(os.path.dirname(db), exist_ok=True)
        with open(db, "ab"):
            pass
        if not existed:
            self.addCleanup(os.remove, db)

        def next_version(resp):
            for _ in range(500):
                line = resp.fp.readline()
                if line.startswith(b"data: "):
                    return line[len(b"data: "):].strip()
            self.fail("no version event")

        with mock.patch.object(kb_web.time, "sleep", lambda seconds: threading.Event().wait(0.01)):
            conn = http.client.HTTPConnection("127.0.0.1", self.port, timeout=10)
            self.addCleanup(conn.close)
            conn.request("GET", "/api/events")
            resp = conn.getresponse()
            first = next_version(resp)
            with open(db, "ab") as f:
                f.write(b"x")
            self.assertNotEqual(next_version(resp), first)
            resp.close()

    def test_same_origin_post_is_allowed(self):
        headers = {"Origin": f"http://127.0.0.1:{self.port}"}
        with patched_kb_web() as kb:
            kb.admin.cmd_validate.return_value = 0
            status, _, raw = self.request("POST", "/api/validate", {}, headers)
        self.assertEqual((status, json.loads(raw)["ok"]), (200, True))

    def test_admin_task_returns_output_and_failure(self):
        def noisy(args):
            print("checked 3 files")
            return 1
        with patched_kb_web() as kb:
            kb.admin.cmd_validate = noisy
            status, data = self.json("POST", "/api/validate", {})
        self.assertEqual((status, data), (200, {"ok": False, "output": "checked 3 files"}))

    def test_admin_task_reports_system_exit_instead_of_hanging(self):
        with patched_kb_web() as kb:
            kb.admin.cmd_validate.side_effect = SystemExit("no pkb data repo found")
            status, data = self.json("POST", "/api/validate", {})
        self.assertEqual((status, data["ok"]), (500, False))
        self.assertIn("no pkb data repo", data["error"])
        self.assertFalse(kb_web._ADMIN_LOCK.locked())

    def test_admin_lock_is_released_before_the_response_is_sent(self):
        held = []
        handler = mock.Mock()
        handler.send_json.side_effect = lambda *a, **k: held.append(kb_web._ADMIN_LOCK.locked())
        kb_web._admin_task(handler, lambda: 0)
        kb_web._admin_task(handler, mock.Mock(side_effect=SystemExit("no pkb data repo found")))
        self.assertEqual(held, [False, False])  # the success path and the SystemExit path

    def test_admin_tasks_do_not_overlap(self):
        self.assertTrue(kb_web._ADMIN_LOCK.acquire(blocking=False))
        try:
            status, data = self.json("POST", "/api/validate", {})
        finally:
            kb_web._ADMIN_LOCK.release()
        self.assertEqual(status, 409)
        self.assertIn("still running", data["error"])

    def test_journal_months_lists_only_months_with_entries_newest_first(self):
        with tempfile.TemporaryDirectory() as root:
            for rel in ("2026/07/2026-07-02.md", "2026/09/2026-09-01.md", "2025/12/2025-12-30.md", "2026/08/notes.txt"):
                path = os.path.join(root, "journal", rel)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                open(path, "w").close()
            from pkb_cli import journal
            self.assertEqual(journal.journal_months(root), ["2026-09", "2026-07", "2025-12"])
            self.assertEqual(journal.journal_months(os.path.join(root, "nowhere")), [])

    def test_journal_months_endpoint(self):
        with patched_kb_web() as kb:
            kb.journal.journal_months.return_value = ["2026-09"]
            self.assertEqual(self.json("GET", "/api/admin/journal-months"), (200, {"months": ["2026-09"]}))

    def test_rollup_rejects_bad_month(self):
        status, data = self.json("POST", "/api/admin/rollup", {"month": "July"})
        self.assertEqual(status, 400)

    def test_rollup_passes_month_through(self):
        with patched_kb_web() as kb:
            kb.journal.journal_rollup.return_value = 0
            status, data = self.json("POST", "/api/admin/rollup", {"month": "2026-07"})
        self.assertEqual((status, data["ok"]), (200, True))
        kb.journal.journal_rollup.assert_called_once_with(self.root, "2026-07")

    def test_setup_runs_non_interactively(self):
        with patched_kb_web() as kb:
            kb.onboarding.cmd_setup.return_value = 0
            status, data = self.json("POST", "/api/admin/setup", {})
        self.assertEqual((status, data["ok"]), (200, True))
        self.assertTrue(kb.onboarding.cmd_setup.call_args.args[0].yes)

    def test_update_check_returns_structured_info(self):
        info = {"mode": "release", "current": "0.2.0", "latest": "0.3.0", "update_available": True}
        with patched_kb_web() as kb:
            kb.updater.update_info.return_value = info
            status, data = self.json("GET", "/api/admin/update")
        self.assertEqual((status, data), (200, info))

    def test_update_defers_service_refresh_until_after_response(self):
        with patched_kb_web() as kb:
            kb.updater.apply_update.return_value = (0, True)
            kb.service.service_info.return_value = {
                "supported": True, "web": {"installed": True}, "sync": {"installed": False}}
            status, data = self.json("POST", "/api/admin/update", {})
        self.assertEqual((status, data["ok"], data["restart_scheduled"]), (200, True, True))
        kb.updater.apply_update.assert_called_once_with(capture=True, defer_refresh=True)
        kb.updater.schedule_kb_command.assert_called_once_with("service", "refresh")

    def test_update_schedules_nothing_without_services_or_new_code(self):
        for updated, web_installed in ((True, False), (False, True)):
            with patched_kb_web() as kb:
                kb.updater.apply_update.return_value = (0, updated)
                kb.service.service_info.return_value = {
                    "supported": True, "web": {"installed": web_installed}, "sync": {"installed": False}}
                _, data = self.json("POST", "/api/admin/update", {})
            self.assertFalse(data["restart_scheduled"], (updated, web_installed))
            kb.updater.schedule_kb_command.assert_not_called()

    def test_concurrent_captures_do_not_steal_each_other_output(self):
        barrier = threading.Barrier(2)
        results = {}

        def task(name):
            def run():
                barrier.wait()
                for _ in range(200):
                    print(name)
                return 0
            results[name] = kb_web._capture_stdout(run)[1]

        threads = [threading.Thread(target=task, args=(n,)) for n in ("a", "b")]
        real = sys.stdout
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.assertIs(sys.stdout, real)
        for name in ("a", "b"):
            self.assertEqual(set(results[name].split("\n")), {name})

    def _services(self, web_installed=True, supported=True):
        return {"supported": supported, "kind": "launchd",
                "web": {"installed": web_installed, "running": web_installed, "detail": None},
                "sync": {"installed": False, "running": False, "detail": None}}

    def test_service_action_validation(self):
        with patched_kb_web() as kb:
            kb.service.service_info.return_value = self._services()
            self.assertEqual(self.json("POST", "/api/admin/services/db/install", {})[0], 404)
            self.assertEqual(self.json("POST", "/api/admin/services/web/install", {})[0], 400)
            self.assertEqual(self.json("POST", "/api/admin/services/sync/install", {"interval_minutes": 0})[0], 400)
            self.assertEqual(self.json("POST", "/api/admin/services/sync/install", {"interval_minutes": "x"})[0], 400)
            self.assertEqual(self.json("POST", "/api/admin/services/sync/refresh", {})[0], 400)
            kb.service.service_info.return_value = self._services(web_installed=False)
            self.assertEqual(self.json("POST", "/api/admin/services/web/refresh", {})[0], 400)
            kb.service.service_info.return_value = self._services()
            kb.service.service_info.return_value = self._services(supported=False)
            self.assertEqual(self.json("POST", "/api/admin/services/sync/uninstall", {})[0], 400)

    def test_sync_service_install_runs_inline_for_this_repo(self):
        with patched_kb_web() as kb:
            kb.service.service_info.return_value = self._services()
            kb.service.cmd_sync_service.return_value = 0
            status, data = self.json("POST", "/api/admin/services/sync/install", {"interval_minutes": 15})
        self.assertEqual((status, data["ok"]), (200, True))
        args = kb.service.cmd_sync_service.call_args.args[0]
        self.assertEqual((args.action, args.interval_minutes, args.repo), ("install", 15, self.root))

    def test_web_service_restart_and_uninstall_are_detached(self):
        for action in ("refresh", "uninstall"):
            with patched_kb_web() as kb:
                kb.service.service_info.return_value = self._services()
                status, data = self.json("POST", f"/api/admin/services/web/{action}", {})
            self.assertEqual((status, data["restart_scheduled"]), (200, True), action)
            kb.updater.schedule_kb_command.assert_called_once_with("service", action)

    def test_editor_config_roundtrip(self):
        with tempfile.TemporaryDirectory() as cfg_dir, \
                mock.patch.dict(os.environ, {"KB_CONFIG_DIR": cfg_dir}):
            os.environ.pop("EDITOR", None)
            self.assertEqual(self.json("GET", "/api/admin/config")[1]["source"], None)
            status, data = self.json("PATCH", "/api/admin/config", {"editor": "code --wait"})
            self.assertEqual((status, data["saved"], data["source"]), (200, "code --wait", "saved"))
            self.assertEqual(self.json("PATCH", "/api/admin/config", {"editor": "'unterminated"})[0], 400)
            self.assertEqual(self.json("GET", "/api/admin/config")[1]["saved"], "code --wait")
            status, data = self.json("PATCH", "/api/admin/config", {"editor": ""})
            self.assertEqual((status, data["saved"], data["source"]), (200, "", None))

    def test_added_folders_are_listed_read_searched_and_opened(self):
        with tempfile.TemporaryDirectory() as tmp:
            project = os.path.join(os.path.realpath(tmp), "gadget")
            os.makedirs(os.path.join(project, "docs", "how-to"))
            with open(os.path.join(project, "docs", "how-to", "go.md"), "w") as f:
                f.write("# Go\n\nthe quokka\n")
            with open(os.path.join(project, "docs", "pic.svg"), "w") as f:
                f.write("<svg/>")
            self.assertNotIn("error", folders.add_folder(project))
            self.addCleanup(folders.remove_folder, "gadget")

            status, listed = self.json("GET", "/api/folders")
            self.assertEqual((status, [(f["name"], f["pages"]) for f in listed["items"]]), (200, [("gadget", 1)]))
            status, tree = self.json("GET", "/api/folders/gadget")
            self.assertEqual([(p["path"], p["type"]) for p in tree["pages"]], [("how-to/go.md", "how-to")])
            status, page = self.json("GET", "/api/folders/gadget/page?path=how-to%2Fgo.md")
            self.assertEqual((status, page["title"], page["body"]), (200, "Go", "# Go\n\nthe quokka\n"))
            self.assertEqual(self.json("GET", "/api/folders/gadget/page?path=..%2F..%2Fcfg.md")[0], 404)
            self.assertEqual(self.json("GET", "/api/folders/nope")[0], 404)

            status, headers, raw = self.request("GET", "/api/folders/gadget/file?path=pic.svg")
            self.assertEqual((status, raw), (200, b"<svg/>"))
            self.assertIn("sandbox", dict(headers)["Content-Security-Policy"])
            self.assertEqual(self.request("GET", "/api/folders/gadget/file?path=how-to%2Fgo.md")[0], 404)

            # found by search, with no note index in this repo
            status, found = self.json("GET", "/api/search?q=quokka")
            self.assertEqual((status, [(r["id"], r["project"], r["path"]) for r in found["items"]]),
                             (200, [("gadget:how-to/go", "gadget", "how-to/go.md")]))
            self.assertEqual(self.json("GET", "/api/search?q=quokka&project=gadget")[1], found)

            with mock.patch.object(folders.subprocess, "Popen") as popen, \
                    mock.patch.object(folders, "opener_argv", lambda path: ["opener", path]):
                status, opened = self.json("POST", "/api/folders/gadget/open", {"path": "how-to/go.md"})
                self.assertEqual((status, opened["with"]), (200, "opener"))
                self.assertEqual(self.json("POST", "/api/folders/gadget/open", {"path": "../x.md"})[0], 404)
                popen.assert_called_once()

    def test_folders_are_scanned_added_ignored_and_removed(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = os.path.realpath(tmp)
            project = os.path.join(base, "gizmo")
            for area in ("reference", "tutorials", "notes"):
                os.makedirs(os.path.join(project, "docs", area))
                with open(os.path.join(project, "docs", area, "a.md"), "w") as f:
                    f.write("# A\n")
            self.addCleanup(folders.unignore_folder, project)
            self.addCleanup(folders.remove_folder, "mine")

            status, scanned = self.json("POST", "/api/folders/scan", {"directory": base})
            self.assertEqual(status, 200)
            self.assertEqual([(f["path"], f["pages"], f["types"], f["added"]) for f in scanned["found"]],
                             [(project, 3, ["tutorial", "reference"], False)])
            self.assertEqual(self.json("GET", "/api/folders")[1]["items"], [])  # scanning adds nothing

            status, added = self.json("POST", "/api/folders", {"path": project, "name": " mine "})
            self.assertEqual((status, added["name"], added["pages"]), (200, "mine", 3))
            self.assertEqual(self.json("POST", "/api/folders", {"path": project})[0], 400)  # twice
            other = os.path.join(base, "other")
            os.makedirs(other)
            status, taken = self.json("POST", "/api/folders", {"path": other, "name": "mine"})
            self.assertEqual((status, taken["name_taken"]), (400, "mine"))

            self.assertEqual(self.json("DELETE", "/api/folders/mine"), (200, {"removed": "mine"}))
            self.assertEqual(self.json("DELETE", "/api/folders/mine")[0], 400)

            self.assertEqual(self.json("POST", "/api/folders/ignore", {"path": project})[0], 200)
            self.assertEqual(self.json("GET", "/api/folders")[1]["ignored"], [project])
            self.assertEqual(self.json("POST", "/api/folders/scan", {"directory": base})[1]["found"], [])
            self.assertEqual(self.json("POST", "/api/folders/unignore", {"path": project})[0], 200)
            self.assertEqual(self.json("GET", "/api/folders")[1]["ignored"], [])

    def test_folder_changes_need_a_full_path_and_the_same_origin(self):
        for url, key in (("/api/folders", "path"), ("/api/folders/scan", "directory"),
                         ("/api/folders/ignore", "path"), ("/api/folders/unignore", "path")):
            for value in ("", "  ", "relative/dir", None, 3):
                self.assertEqual(self.json("POST", url, {key: value})[0], 400, (url, value))
        self.assertEqual(self.json("POST", "/api/folders", {"path": "~"})[0], 400)  # too broad
        for method, url in (("POST", "/api/folders"), ("POST", "/api/folders/scan"), ("DELETE", "/api/folders/x")):
            status, _, _ = self.request(method, url, {"path": "/tmp"}, {"Origin": "https://evil.test"})
            self.assertEqual(status, 403, url)
        self.assertEqual(self.json("GET", "/api/folders")[1], {"items": [], "ignored": []})

    def test_make_excerpt_is_plain_text_around_the_match(self):
        body = "# Title\n\n" + "filler " * 30 + "\n\n- [ ] rotate the **Tailscale** key, see [docs](https://x.test)\n"
        out = search.make_excerpt(body, "tailscale")
        self.assertTrue(out.startswith("…"), out)
        self.assertIn("rotate the Tailscale key, see docs", out)
        self.assertNotIn("https://", out)

    def test_make_excerpt_without_a_match_starts_at_the_top(self):
        self.assertEqual(search.make_excerpt("# Title\n\nfirst line", "AND zzz"), "first line")
        self.assertEqual(search.make_excerpt(None, "x"), "")

    def test_make_snippet_strips_title_and_truncates(self):
        self.assertEqual(kb_web._make_snippet("# Title\n\nbody"), "body")
        out = kb_web._make_snippet("word " * 400, limit=50)
        self.assertTrue(out.endswith("…") and len(out) <= 52)


if __name__ == "__main__":
    unittest.main()
