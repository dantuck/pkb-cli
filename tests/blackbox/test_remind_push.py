"""remind push against a Worker on localhost; deploy against stand-ins for node, pnpm and wrangler."""
import hashlib
import json
import os
import re
import subprocess
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from .harness import REPO, kb_argv
from .test_remind import RemindCase, ago

TOKEN = "sync-token-1234"


class Worker(BaseHTTPRequestHandler):
    """Answers from `server.answers[(method, path)]` = (status, payload); records what it is asked."""

    def handle_one(self):
        length = int(self.headers.get("content-length") or 0)
        body = json.loads(self.rfile.read(length)) if length else None
        self.server.asked.append((self.command, self.path, body))
        status, payload = self.server.answers.get((self.command, self.path), (200, {}))
        if self.headers.get("authorization") != f"Bearer {TOKEN}":
            status, payload = 401, {}
        if callable(payload):
            status, payload = payload(body)
        data = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_PUT = do_POST = do_DELETE = handle_one

    def log_message(self, *args):
        pass


class PushCase(RemindCase):
    def setUp(self):
        super().setUp()
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Worker)
        self.server.asked, self.server.answers = [], {}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        self.answer("GET", "/api/status", {"subscriptions": 1, "reminders": 3})

    def answer(self, method, path, payload, status=200):
        self.server.answers[(method, path)] = (status, payload)

    def asked(self, method=None):
        return [(m, p, b) for m, p, b in self.server.asked if method in (None, m)]

    def typed(self, text, *args):
        return subprocess.run([*kb_argv(), *args], cwd=self.root, env=self.env, input=text,
                              capture_output=True, text=True, timeout=60)

    def config(self):
        return json.loads(self.read(".config/kb/config.json", root=self.home))

    def configure(self):
        result = self.typed(f"{TOKEN}\n", "remind", "push", "setup", self.url + "/")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.server.asked.clear()
        return result


class SetupTest(PushCase):
    def test_setup_saves_a_checked_token(self):
        result = self.configure()
        self.assertEqual(result.stdout, f"saved -- `kb remind check` now mirrors due times to {self.url}/\n")
        self.assertEqual(self.config()["push"], {"url": self.url, "sync_token": TOKEN})
        path = os.path.join(self.home, ".config", "kb", "config.json")
        self.assertEqual(os.stat(path).st_mode & 0o077, 0)
        self.assertEqual(self.ok("remind", "push"),
                         "phone reminders: 1 phone(s) subscribed, 3 reminder(s) tracked\n")
        self.assertEqual(self.ok("remind", "push", "off"),
                         "phone reminders are off for kb (the Worker and your phone's subscription are untouched)\n")
        self.assertNotIn("push", self.config())
        off = self.kb("remind", "push", "status")
        self.assertEqual((off.returncode, off.stderr), (1, "phone reminders aren't set up (optional) -- "
                                                           "`kb remind push setup <worker-url>`\n"))

    def test_setup_refuses_what_will_not_work(self):
        bad = self.typed("x\n", "remind", "push", "setup", "http://example.com")
        self.assertEqual((bad.returncode, bad.stderr),
                         (1, "usage: kb remind push setup https://<your-worker>.workers.dev\n"))
        empty = self.typed("\n", "remind", "push", "setup", self.url)
        self.assertEqual(empty.stderr, "error: no sync token given\n")
        wrong = self.typed("wrong\n", "remind", "push", "setup", self.url)
        self.assertEqual((wrong.returncode, wrong.stderr),
                         (1, "error: the Worker rejected the sync token -- run `kb remind push setup` again\n"))
        self.assertFalse(os.path.exists(os.path.join(self.home, ".config", "kb", "config.json")))
        unknown = self.kb("remind", "push", "nope")
        self.assertEqual((unknown.returncode, unknown.stderr),
                         (1, "error: unknown push action 'nope' -- use init, deploy, setup, sync, status, "
                             "devices or off\n"))

    def test_no_phone_yet(self):
        self.answer("GET", "/api/status", {"subscriptions": 0})
        result = self.typed(f"{TOKEN}\n", "remind", "push", "setup", self.url)
        self.assertIn(f"next: open {self.url} on your phone and tap Enable notifications\n", result.stdout)
        status = self.kb("remind", "push", "status")
        self.assertIn("the Worker is up but no phone is subscribed", status.stderr)


class ExchangeTest(PushCase):
    def test_sync_sends_the_open_todos(self):
        self.configure()
        self.add("someday")
        self.add("soon", "--due", "2030-01-02T03:04:00+00:00")
        self.assertEqual(self.ok("remind", "push", "sync"), "synced 2 reminder(s) to your phone\n")
        (_, _, body), = self.asked("PUT")
        self.assertEqual(body["reminders"], [
            {"id": "kb-2", "title": "soon", "due_at": 1893553440, "priority": 2, "labels": []},
            {"id": "kb-1", "title": "someday", "due_at": None, "priority": 2, "labels": []},
        ])

    def test_an_old_worker_gets_only_dated_ones(self):
        self.configure()
        self.add("someday")
        self.add("soon", "--due", "2030-01-02T03:04:00+00:00")
        self.server.answers[("PUT", "/api/sync")] = (200, lambda body: (
            (400, {"error": "each reminder needs an integer due_at"})
            if any(r["due_at"] is None for r in body["reminders"]) else (200, {})))
        self.assertEqual(self.ok("remind", "push", "sync"),
                         "synced 1 dated reminder(s) to your phone -- run `kb remind push deploy` "
                         "to list undated TODOs too\n")

    def test_what_the_phone_asked_is_done_before_syncing(self):
        self.configure()
        self.add("first")
        self.add("second")
        self.answer("GET", "/api/actions", {"actions": [
            {"id": 1, "todo_id": "kb-1", "action": "close"},
            {"id": 2, "todo_id": "kb-2", "action": "snooze", "until": 4102444800},
            {"id": 3, "todo_id": "--force", "action": "close"},
            {"id": 4, "todo_id": "kb-2", "action": "delete"},
        ]})
        result = self.kb("remind", "push", "sync")
        self.assertEqual(result.stdout, "phone: close kb-1\nphone: snooze kb-2\nsynced 1 reminder(s) to your phone\n")
        self.assertEqual(result.stderr,
                         "warning: phone request for --force failed: ignored a request for an odd TODO id '--force'\n"
                         "warning: phone request for kb-2 failed: ignored an unknown request 'delete' for kb-2\n")
        self.assertEqual(self.asked("POST"), [("POST", "/api/actions/ack", {"ids": [1, 2, 3, 4]})])
        (_, _, body), = self.asked("PUT")
        self.assertEqual([(r["id"], r["due_at"]) for r in body["reminders"]], [("kb-2", 4102444800)])

    def test_check_mirrors_and_records_a_failure(self):
        self.configure()
        self.add("pay rent", "--due", ago(hours=2))
        self.answer("GET", "/api/actions", {}, status=404)
        result = self.kb("remind", "check")
        self.assertEqual((result.returncode, result.stderr), (0, ""))
        self.assertEqual([p for _, p, _ in self.asked()], ["/api/actions", "/api/sync"])
        self.assertTrue(self.health()["ok"])
        self.answer("PUT", "/api/sync", {"error": "database is full"}, status=500)
        result = self.kb("remind", "check")
        self.assertEqual((result.returncode, result.stderr), (0, "warning: database is full\n"))
        self.assertEqual((self.health()["ok"], self.health()["errors"]), (False, ["database is full"]))

    def test_devices(self):
        self.configure()
        self.assertEqual(self.ok("remind", "push", "devices"), "no phones are subscribed\n")
        self.answer("GET", "/api/devices",
                    {"devices": [{"id": 7, "label": "Pixel", "service": "fcm.example", "created_at": 1893553440}]})
        self.assertEqual(self.ok("remind", "push", "devices"),
                         f"  7  {'Pixel':<28} {'fcm.example':<26} added 2030-01-02 03:04\n"
                         "remove one with: kb remind push devices rm <id>\n")
        self.assertEqual(self.ok("remind", "push", "devices", "rm", "7"), "removed device 7\n")
        self.assertEqual(self.asked("DELETE"), [("DELETE", "/api/devices", {"id": 7})])
        bad = self.kb("remind", "push", "devices", "rm", "x")
        self.assertEqual((bad.returncode, bad.stderr), (2, "usage: kb remind push devices rm <id>\n"))

    def test_test_also_pushes_to_the_phone(self):
        self.configure()
        self.answer("POST", "/api/test", {"delivered": 2})
        self.assertIn("sent a test push to 2 phone(s)\n", self.ok("remind", "test"))
        self.answer("POST", "/api/test", {"delivered": 0, "failed": 1})
        result = self.kb("remind", "test")
        self.assertEqual(result.returncode, 1)
        self.assertIn("the push service didn't accept the test", result.stderr)

    def test_status_reports_the_worker_too(self):
        self.configure()
        result = self.kb("remind", "status")
        self.assertEqual((result.returncode, result.stdout),
                         (1, "not installed\nphone reminders: 1 phone(s) subscribed, 3 reminder(s) tracked\n"))


def worker_hash():
    """What `kb update` compares against to know whether the deployed Worker is current."""
    source = os.path.join(REPO, "pkb_cli", "templates", "worker")
    skip = {"node_modules", ".wrangler", ".dev.vars", "pnpm-lock.yaml", "worker-configuration.d.ts", "__pycache__"}
    digest = hashlib.sha256()
    for root, dirs, files in os.walk(source):
        dirs[:] = sorted(d for d in dirs if d not in skip and not d.startswith("."))
        for name in sorted(files):
            if name not in skip and not name.startswith("."):
                path = os.path.join(root, name)
                digest.update(os.path.relpath(path, source).encode())
                with open(path, "rb") as f:
                    digest.update(f.read())
    return digest.hexdigest()


class WorkerCopyTest(PushCase):
    def test_init_refreshes_a_copy_and_keeps_what_is_yours(self):
        dest = os.path.join(self.home, "my-worker")
        out = self.ok("remind", "push", "init", dest)
        self.assertTrue(out.startswith(f"copied the Worker to {dest}\n"), out)
        for kept in ("wrangler.jsonc", "src/index.ts", "public/sw.js", "migrations/0001_init.sql"):
            self.assertTrue(os.path.exists(os.path.join(dest, kept)), kept)
        for left in ("node_modules", ".wrangler", "pnpm-lock.yaml", "worker-configuration.d.ts"):
            self.assertFalse(os.path.exists(os.path.join(dest, left)), left)
        config = os.path.join(dest, "wrangler.jsonc")
        with open(config, encoding="utf-8") as f:
            text = f.read()
        database = "01234567-89ab-cdef-0123-456789abcdef"
        with open(config, "w", encoding="utf-8") as f:
            f.write(text.replace('"database_name": "kb-reminders",',
                                 f'"database_name": "kb-reminders", "database_id": "{database}",'))
        os.makedirs(os.path.join(dest, "old"))
        for name in ("mine.txt", "old/gone.js"):
            open(os.path.join(dest, name), "w").close()
        manifest = os.path.join(dest, ".kb-manifest")
        with open(manifest, encoding="utf-8") as f:
            listed = json.load(f)
        with open(manifest, "w", encoding="utf-8") as f:
            json.dump(listed + ["old/gone.js", "../outside"], f)
        open(os.path.join(self.home, "outside"), "w").close()
        self.ok("remind", "push", "init", dest)
        with open(config, encoding="utf-8") as f:
            self.assertIn(database, f.read())
        self.assertFalse(os.path.exists(os.path.join(dest, "old")))
        self.assertTrue(os.path.exists(os.path.join(dest, "mine.txt")))
        self.assertTrue(os.path.exists(os.path.join(self.home, "outside")))


class DeployTest(PushCase):
    DATABASE = "01234567-89ab-cdef-0123-456789abcdef"

    def setUp(self):
        super().setUp()
        self.fake("node", f"print('SYNC_TOKEN={TOKEN}\\nSUBSCRIBE_TOKEN=phone-token\\nVAPID_PRIVATE_KEY=k')")
        self.fake("pnpm", f"""
if args[:2] == ['exec', 'wrangler']:
    verb = args[2:]
    if verb[:2] == ['d1', 'list']:
        print('banner')
        print(json.dumps([{{'name': 'kb-reminders', 'uuid': '{self.DATABASE}'}}] if state.get('made') else []))
    elif verb[:2] == ['d1', 'create']:
        state['made'] = True
    elif verb[:1] == ['deploy'] and '--secrets-file' in verb:
        state['secrets'] = json.load(open(verb[-1]))
        state['secrets_file'] = verb[-1]
""")
        self.dest = os.path.join(self.home, ".local", "share", "pkb-cli", "worker")

    def wrangler(self):
        return [" ".join(c[2:]) for c in self.calls("pnpm") if c[:2] == ["exec", "wrangler"]]

    def pnpm_state(self):
        with open(os.path.join(self.tmp, "pnpm.state"), encoding="utf-8") as f:
            return json.load(f)

    def test_first_deploy_then_update(self):
        result = self.typed(self.url + "\n", "remind", "push", "deploy")
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn(f"Phone reminders are deployed: {self.url}\n", result.stdout)
        self.assertIn("\n\n    phone-token\n\n", result.stdout)
        self.assertEqual(self.config()["push"], {"url": self.url, "sync_token": TOKEN})
        self.assertEqual(self.calls("pnpm")[0], ["install"])
        calls = [re.sub(r" --secrets-file .*", " --secrets-file F", c) for c in self.wrangler()]
        self.assertEqual(calls, ["whoami --json", "d1 list --json", "d1 create kb-reminders", "d1 list --json",
                                 "d1 migrations apply kb-reminders --remote", "deploy --secrets-file F"])
        state = self.pnpm_state()
        self.assertEqual(state["secrets"]["SUBSCRIBE_TOKEN"], "phone-token")
        self.assertFalse(os.path.exists(state["secrets_file"]))
        self.assertIn(self.DATABASE, self.read("wrangler.jsonc", root=self.dest))
        self.assertEqual(self.read(".kb-deployed", root=self.dest), worker_hash() + "\n")

        self.assertEqual(self.ok("remind", "push", "deploy", "--ask"), "")
        again = self.ok("remind", "push", "deploy")
        self.assertIn("phone reminders: 1 phone(s) subscribed", again)
        self.assertEqual(self.wrangler()[-1], "deploy")
        with open(os.path.join(self.dest, ".kb-deployed"), "w", encoding="utf-8") as f:
            f.write("older\n")
        self.assertIn("has a new version -- updating it", self.ok("remind", "push", "deploy", "--ask"))

    def test_what_stops_a_deploy(self):
        result = self.kb("remind", "check", "--ask")
        self.assertEqual((result.returncode, result.stderr),
                         (2, "error: --ask only applies to `kb remind push deploy`\n"))
        declined = self.ok("remind", "push", "deploy", "--ask")  # no terminal: the offer is declined
        self.assertEqual(declined, "ok -- `kb remind push deploy` sets it up any time\n")
        self.assertTrue(self.config()["push_offer_declined"])
        self.assertEqual(self.ok("remind", "push", "deploy", "--ask"), "")  # and asked only once
        self.fake("pnpm", "if args[-2:] == ['whoami', '--json']: sys.exit(1)")
        result = self.kb("remind", "push", "deploy")
        self.assertEqual(result.returncode, 1)
        self.assertIn("error: not logged in to Cloudflare", result.stderr)
        self.fake("pnpm", "sys.exit(3)")
        result = self.kb("remind", "push", "deploy")
        self.assertEqual(result.stderr, "error: installing the Worker's dependencies failed (exit 3)\n")


if __name__ == "__main__":
    unittest.main()
