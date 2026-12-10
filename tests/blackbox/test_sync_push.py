"""sync (memos, github, gitlab, beads) and push."""
import glob
import http.server
import json
import os
import threading
import unittest

from .fake_bd import BD
from .harness import KbTestCase

ISSUE = {"number": 7, "iid": 7, "title": "Broken pipe", "body": "it broke", "description": "it broke",
         "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z",
         "html_url": "https://example.invalid/7", "web_url": "https://example.invalid/7"}


class SyncTest(KbTestCase):
    def mirrors(self, source):
        paths = glob.glob(os.path.join(self.root, "sources", source, "*.md"))
        return [self.read(p) for p in paths]

    def check_issue_source(self, source, tool, env):
        self.fake(tool, f"print({json.dumps(json.dumps([ISSUE]))})")
        self.env.update(env)
        self.ok("sync", source)
        self.ok("sync", source)  # a second run must not add it again
        [mirror] = self.mirrors(source)
        self.assertIn("Broken pipe", mirror)
        self.assertIn("it broke", mirror)
        self.assertEqual(len(glob.glob(os.path.join(self.root, "inbox", "*.md"))), 1)

    def test_github(self):
        self.check_issue_source("github", "gh", {"PKB_GITHUB_REPO": "me/app"})

    def test_gitlab(self):
        self.check_issue_source("gitlab", "glab", {"PKB_GITLAB_PROJECT": "me/app"})

    def test_beads(self):
        self.fake("bd", BD)
        self.ok("todo", "-a", "from beads")
        self.ok("sync", "beads")
        [mirror] = self.mirrors("beads")
        self.assertIn("from beads", mirror)

    def test_memos_over_http_with_the_token(self):
        seen = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                seen.append(self.headers.get("Authorization"))
                body = json.dumps({"memos": [{"name": "memos/1", "content": "remember the milk #errand",
                                              "createTime": "2026-01-01T00:00:00Z",
                                              "updateTime": "2026-01-01T00:00:00Z"}]}).encode()
                self.send_response(200)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.env.update(PKB_MEMOS_URL=f"http://127.0.0.1:{server.server_address[1]}", PKB_MEMOS_TOKEN="s3cret")
        self.ok("sync", "memos")
        [mirror] = self.mirrors("memos")
        self.assertIn("remember the milk", mirror)
        self.assertEqual(seen[0], "Bearer s3cret")

    def test_an_unconfigured_source_is_skipped_by_sync_all_but_a_failing_one_is_not(self):
        self.fake("bd", BD)  # beads has nothing to configure: without bd, `sync` fails
        self.ok("sync")
        self.env["PKB_GITHUB_REPO"] = "me/app"
        self.fake("gh", "sys.exit('boom')")
        self.assertNotEqual(self.kb("sync", "github").returncode, 0)


class PushTest(KbTestCase):
    def test_push_sends_commits_to_the_upstream(self):
        self.assertEqual(self.kb("push").returncode, 1)  # nothing to push to yet
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--quiet", "--bare", remote)
        self.new()
        self.git("remote", "add", "origin", remote)
        self.git("push", "--quiet", "-u", "origin", "HEAD")
        self.new(title="Another")
        self.ok("push")
        self.assertEqual(self.git("rev-parse", "HEAD"), self.git("rev-parse", "@{upstream}"))
        self.assertIn("up to date", self.ok("push"))


if __name__ == "__main__":
    unittest.main()
