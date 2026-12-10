"""sync and push: what is mirrored, remembered and reported -- against stand-in tools and a local server."""
import glob
import http.server
import json
import os
import stat
import threading
import unittest
import urllib.parse

from .harness import KbTestCase

ISSUE = {"number": 7, "iid": 7, "title": "Broken: pipe", "body": "it broke", "description": "it broke",
         "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z",
         "html_url": "https://example.invalid/7", "web_url": "https://example.invalid/7"}


def printing(value):
    return f"print({json.dumps(json.dumps(value))})"


class SyncCase(KbTestCase):
    def files(self, *parts):
        return sorted(glob.glob(os.path.join(self.root, *parts, "*.md")))

    def cursors(self):
        return json.loads(self.read(".pkb/cursors.json"))

    def health(self, job):
        return json.loads(self.read(f".pkb/health/{job}.json"))

    def config(self, text):
        with open(os.path.join(self.root, ".pkb", "config.yml"), "w", encoding="utf-8") as f:
            f.write(text)


class IssueTest(SyncCase):
    def setUp(self):
        super().setUp()
        self.env["PKB_GITHUB_REPO"] = "me/app"

    def test_a_first_sync(self):
        self.fake("gh", printing([ISSUE, {**ISSUE, "number": 8, "pull_request": {}}]))
        out = self.ok("sync", "github")
        self.assertEqual(out, "--- sync: github ---\n"
                              "sync_github: 1 new, 0 updated, cursor advanced to 2026-01-02T00:00:00Z\n"
                              "index: 2 added, 0 updated, 0 pruned, 0 unchanged\n")
        [mirror], [stub] = self.files("sources", "github"), self.files("inbox")
        mirror_id = os.path.basename(mirror)[:-3]
        self.assertEqual(self.read(mirror).split("\n", 1)[1],
                         f'id: {mirror_id}\ncreated: "2026-01-01T00:00:00Z"\nupdated: "2026-01-02T00:00:00Z"\n'
                         'type: source\nextension: source\nsource: github\nsource_id: 7\ntags: []\nlinks: []\n'
                         'title: "Broken: pipe"\n---\n\nit broke\n\n[GitHub issue](https://example.invalid/7)\n')
        self.assertIn(f"links: [{mirror_id}]\n", self.read(stub))
        self.assertTrue(self.read(stub).endswith(
            f"Synced from GitHub (see [{mirror_id}]).\n\nit broke\n\n[GitHub issue](https://example.invalid/7)\n"))
        self.assertEqual(self.cursors(), {"github": {"last_updated_after": "2026-01-02T00:00:00Z"}})
        self.assertEqual(self.git("log", "-1", "--format=%s"), "sync: github\n")
        self.assertEqual(self.health("sync-github")["runs"][-1]["ok"], True)
        self.assertEqual(self.calls("gh"), [["api", "repos/me/app/issues", "-X", "GET", "-f", "state=all",
                                             "-f", "sort=updated", "-f", "direction=asc", "-f", "per_page=100"]])

    def test_a_later_sync_updates_in_place_and_looks_back(self):
        self.fake("gh", printing([ISSUE]))
        self.ok("sync", "github")
        self.assertIn("sync_github: 0 new, 0 updated", self.ok("sync", "github"))
        self.assertEqual(self.calls("gh")[-1][-2:], ["-f", "since=2026-01-01T23:59:58Z"])
        self.fake("gh", printing([{**ISSUE, "title": "Fixed", "updated_at": "2026-01-03T00:00:00Z"}]))
        self.assertIn("sync_github: 0 new, 1 updated", self.ok("sync", "github"))
        [mirror] = self.files("sources", "github")
        self.assertIn('title: "Fixed"', self.read(mirror))
        self.assertEqual(len(self.files("inbox")), 1)
        self.fake("gh", printing([]))
        self.assertIn("sync_github: no new/updated issues\n", self.ok("sync", "github"))

    def test_gitlab_and_config(self):
        self.config("sync:\n  gitlab:\n    project_env: MY_PROJECT\n    inbox_all_issues: false\n")
        self.env["MY_PROJECT"] = "me/app group"
        self.fake("glab", printing([ISSUE]))
        self.ok("sync", "gitlab")
        self.assertEqual(self.calls("glab")[0][:2], ["api", "projects/me%2Fapp%20group/issues"])
        self.assertEqual((len(self.files("sources", "gitlab")), self.files("inbox")), (1, []))

    def test_failures_are_reported_and_recorded_without_secrets(self):
        self.fake("gh", "sys.stderr.write('bad token=hunter2\\n'); sys.exit(1)")
        result = self.kb("sync", "github")
        self.assertEqual(result.returncode, 1)
        self.assertIn("error: gh api failed: bad token=hunter2\n", result.stdout)
        run = self.health("sync-github")["runs"][-1]
        self.assertEqual((run["ok"], run["errors"]), (False, ["gh api failed: bad token=[redacted]"]))
        os.remove(os.path.join(self.bin, "gh"))
        self.env["PATH"] = self.bin  # Linux runners have a real gh in /usr/bin
        self.assertIn("error: gh CLI not found on PATH\n", self.kb("sync", "github").stdout)
        self.assertFalse(os.path.exists(os.path.join(self.root, ".pkb", "cursors.json")))

    def test_secrets_are_read_through_sops(self):
        with open(os.path.join(self.root, ".pkb", "secrets.enc.env"), "w", encoding="utf-8") as f:
            f.write("encrypted\n")
        del self.env["PKB_GITHUB_REPO"]
        self.fake("gh", printing([ISSUE]))
        # without sops the secrets cannot be read: a failure, not an unused source
        result = self.kb("sync")
        self.assertIn("error: missing GitHub repo: set $PKB_GITHUB_REPO", result.stdout)
        self.assertEqual(result.returncode, 1)
        self.fake("sops", "import subprocess\nsys.exit(subprocess.call(args[2], shell=True, "
                          "env={**os.environ, 'PKB_GITHUB_REPO': 'from/sops'}))")
        self.ok("sync", "github")
        self.assertEqual(self.calls("sops")[0][:2], ["exec-env", os.path.join(self.root, ".pkb", "secrets.enc.env")])
        self.assertEqual(self.calls("gh")[-1][1], "repos/from/sops/issues")


class BeadsTest(SyncCase):
    BEAD = {"id": "kb-1", "title": "From beads", "description": "do it",
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z"}

    def test_the_data_repos_store_by_default(self):
        self.fake("bd", printing([self.BEAD]))
        self.assertIn("sync_beads: 1 new, 0 updated", self.ok("sync", "beads"))
        self.assertEqual(self.calls("bd")[0], ["list", "--json", "--all", "--limit", "0", "-C", self.root])
        self.assertEqual(self.files("inbox"), [])
        self.assertEqual(self.cursors(), {"beads": {"last_timestamp": "2026-01-02T00:00:00Z"}})
        self.env["PKB_BEADS_GLOBAL"] = "1"
        self.ok("sync", "beads")
        self.assertEqual(self.calls("bd")[-1], ["list", "--json", "--all", "--limit", "0", "--global",
                                                "--updated-after", "2026-01-01T23:59:58Z"])

    def test_sync_all_skips_what_is_not_configured_and_forgets_its_record(self):
        self.fake("bd", printing([]))
        os.makedirs(os.path.join(self.root, ".pkb", "health"))
        with open(os.path.join(self.root, ".pkb", "health", "sync-github.json"), "w", encoding="utf-8") as f:
            f.write('{"runs": []}')
        out = self.ok("sync")
        self.assertEqual([line for line in out.splitlines() if line.startswith(("---", "skipped"))], [
            "--- sync: beads ---", "--- sync: github ---",
            "skipped, not configured: missing GitHub repo: set $PKB_GITHUB_REPO in the environment (owner/repo)",
            "--- sync: gitlab ---",
            "skipped, not configured: missing GitLab project: set $PKB_GITLAB_PROJECT in the environment",
            "--- sync: memos ---",
            "skipped, not configured: missing memos credentials: set $PKB_MEMOS_URL and $PKB_MEMOS_TOKEN in the "
            "environment"])
        self.assertFalse(os.path.exists(os.path.join(self.root, ".pkb", "health", "sync-github.json")))


class MemosTest(SyncCase):
    def setUp(self):
        super().setUp()
        self.memo = {"name": "memos/1", "content": "short one\nsecond line", "tags": ["errand"],
                     "createTime": "2026-01-01T00:00:00Z", "updateTime": "2026-01-02T00:00:00Z",
                     "attachments": [{"name": "attachments/a9", "filename": "../my photo.png", "type": "image/png"},
                                     {"name": "attachments/b2", "filename": "a.pdf", "type": "application/pdf"}]}
        self.second = {"name": "memos/2", "content": "x" * 280, "createTime": "2026-01-03T00:00:00Z",
                       "updateTime": "2026-01-03T00:00:00Z"}
        self.requests = []
        self.status = 200
        case = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                url = urllib.parse.urlsplit(self.path)
                query = dict(urllib.parse.parse_qsl(url.query))
                case.requests.append((url.path, query, self.headers.get("Authorization")))
                if url.path.startswith("/file/"):
                    body = b"bytes of " + url.path.encode()
                elif query.get("pageToken") == "2":
                    body = json.dumps({"memos": [case.memo]}).encode()
                else:
                    body = json.dumps({"memos": [case.second], "nextPageToken": "2"}).encode()
                self.send_response(case.status)
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        self.url = f"http://127.0.0.1:{server.server_address[1]}"
        self.env.update(PKB_MEMOS_URL=self.url + "/", PKB_MEMOS_TOKEN="s3cret")

    def test_pages_attachments_and_stubs(self):
        out = self.ok("sync", "memos")
        self.assertIn("sync_memos: 2 new, 0 updated, cursor advanced to 2026-01-03T00:00:00Z\n", out)
        self.assertEqual(self.requests[0], ("/api/v1/memos", {"pageSize": "100", "orderBy": "update_time asc"},
                                            "Bearer s3cret"))
        self.assertEqual(self.requests[1][1]["pageToken"], "2")
        first, second = sorted(self.files("sources", "memos"), key=lambda p: "source_id: 2\n" in self.read(p))
        entry = os.path.basename(first)[:-3]
        asset = f"/sources/memos/assets/{entry}/a9-my_photo.png"
        self.assertTrue(self.read(first).endswith(
            f'tags: [errand]\nlinks: []\ntitle: "short one"\n---\n\nshort one\nsecond line\n\n![a9-my_photo.png]({asset})\n'
            f"[b2-a.pdf](/sources/memos/assets/{entry}/b2-a.pdf)\n\n[Memo]({self.url}/memos/1)\n"), self.read(first))
        self.assertEqual(self.read(asset[1:]), "bytes of /file/attachments/a9/..%2Fmy%20photo.png".replace(
            "%2F", "/"))
        self.assertEqual(stat.S_IMODE(os.stat(first).st_mode), 0o444)
        # only the long one is worth triaging
        [stub] = self.files("inbox")
        self.assertIn("Synced from memos (see [", self.read(stub))
        self.assertIn("x" * 280, self.read(stub))

    def test_a_later_sync_rewrites_only_what_changed(self):
        self.ok("sync", "memos")
        self.assertIn("sync_memos: 0 new, 0 updated", self.ok("sync", "memos"))
        self.assertEqual(self.requests[-1][1]["filter"], 'updated_ts > timestamp("2026-01-02T23:59:58Z")')
        self.memo["content"] = "changed"
        self.assertIn("sync_memos: 0 new, 1 updated", self.ok("sync", "memos"))
        self.assertEqual(len(self.files("sources", "memos")), 2)

    def test_failures(self):
        self.status = 401
        result = self.kb("sync", "memos")
        self.assertEqual(result.returncode, 1)
        self.assertRegex(result.stdout, r"error: memos API at http\S+ auth/HTTP error \(401\)")
        del self.env["PKB_MEMOS_TOKEN"]
        self.assertIn("error: missing memos credentials", self.kb("sync").stdout)


class PushTest(KbTestCase):
    def test_what_it_says(self):
        self.assertEqual(self.kb("push").stderr, "error: no upstream configured -- `git push -u <remote> <branch>` "
                                                 "once to set one\n")
        remote = os.path.join(self.tmp, "remote.git")
        self.git("init", "--quiet", "--bare", remote)
        self.new()
        self.git("remote", "add", "origin", remote)
        self.git("push", "--quiet", "-u", "origin", "HEAD")
        branch = self.git("rev-parse", "--abbrev-ref", "HEAD").strip()
        self.assertEqual(self.ok("push"), f"up to date with origin/{branch}\n")
        self.new(title="Another")
        self.assertEqual(self.ok("push"),
                         f"pushing 1 commit(s) to origin/{branch}...\npushed -> origin/{branch}\n")


if __name__ == "__main__":
    unittest.main()
