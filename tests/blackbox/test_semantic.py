"""Search by meaning (spec 0004 T7), with a made-up model small enough to build here: a few words,
each standing for one of three ideas. Python kb needs its `semantic` extra to run these."""
import http.server
import importlib.util
import json
import os
import sqlite3
import struct
import threading
import unittest

from .harness import KbTestCase
from .test_web_read import WebCase

IDEAS = {"bread": 0, "baking": 0, "flour": 0, "vpn": 1, "tailnet": 1, "remote": 1,
         "flaky": 2, "intermittent": 2, "failures": 2}


def model_files():
    """{name: bytes} of a model2vec model whose meaning of a word is its idea."""
    words = ["[UNK]", *IDEAS]
    rows = b"".join(struct.pack("<3f", *(1.0 if IDEAS.get(w) == i else 0.0 for i in range(3))) for w in words)
    header = json.dumps({"embeddings": {"dtype": "F32", "shape": [len(words), 3],
                                        "data_offsets": [0, len(rows)]}}).encode()
    tokenizer = {
        "version": "1.0", "truncation": None, "padding": None, "added_tokens": [],
        "normalizer": {"type": "BertNormalizer", "clean_text": True, "handle_chinese_chars": True,
                       "strip_accents": None, "lowercase": True},
        "pre_tokenizer": {"type": "BertPreTokenizer"}, "post_processor": None, "decoder": None,
        "model": {"type": "WordPiece", "unk_token": "[UNK]", "continuing_subword_prefix": "##",
                  "max_input_chars_per_word": 100, "vocab": {w: n for n, w in enumerate(words)}},
    }
    return {"model.safetensors": struct.pack("<Q", len(header)) + header + rows,
            "tokenizer.json": json.dumps(tokenizer).encode(),
            "config.json": json.dumps({"normalize": True}).encode()}


@unittest.skipUnless(os.environ.get("KB_BIN") or importlib.util.find_spec("model2vec"),
                     "needs the semantic extra")
class SemanticCase(KbTestCase):
    BREAD, MESH = "2026-01-01-0001", "2026-01-01-0002"
    entry, write = WebCase.entry, WebCase.write

    def setUp(self):
        super().setUp()
        self.model = os.path.join(self.tmp, "model")
        os.makedirs(self.model)
        for name, data in model_files().items():
            with open(os.path.join(self.model, name), "wb") as f:
                f.write(data)
        self.env["PKB_SEMANTIC_MODEL"] = self.model
        self.entry("how-to/bread.md", self.BREAD, "Sourdough starter", body="Feed flour daily.")
        self.entry("how-to/mesh.md", self.MESH, "Mesh network", body="Join the tailnet.")

    def found(self, *args):
        return [row["id"] for row in self.json("search", *args)]

    def vectors(self):
        db = sqlite3.connect(os.path.join(self.root, ".pkb", "fts.db"))
        try:
            return dict(db.execute("SELECT id, hash FROM embeddings"))
        finally:
            db.close()


class SearchTest(SemanticCase):
    def test_meaning_finds_what_words_miss(self):
        self.assertIn("2 added, 0 updated, 0 pruned, 0 unchanged, 2 embedded", self.ok("index"))
        # "baking" is in no note
        self.assertEqual(self.found("baking", "--keyword"), [])
        self.assertEqual(self.found("baking", "--semantic"), [self.BREAD])
        self.assertEqual(self.found("baking"), [self.BREAD])
        self.assertEqual(self.found("tailnet"), [self.MESH])
        self.assertEqual(self.found("baking", "--type", "reference"), [])
        self.assertEqual(self.found("baking", "--tag", "nope"), [])
        self.assertNotIn("embedded", self.ok("index"))

    def test_only_what_changed_is_embedded_again(self):
        self.ok("index")
        before = self.vectors()
        self.assertEqual(sorted(before), [self.BREAD, self.MESH])
        self.entry("how-to/bread.md", self.BREAD, "Sourdough starter", body="Feed flour, then bread.")
        self.assertIn("1 embedded", self.ok("index"))
        self.assertNotEqual(self.vectors()[self.BREAD], before[self.BREAD])
        os.remove(os.path.join(self.root, "how-to", "mesh.md"))
        self.ok("index", "--full")
        self.assertEqual(sorted(self.vectors()), [self.BREAD])

    def test_writes_and_searches_keep_the_vectors_up_to_date(self):
        self.ok("index")
        self.ok("new", "how-to", "VPN", "--body", "remote access")
        self.assertEqual(len(self.vectors()), 3)
        db = sqlite3.connect(os.path.join(self.root, ".pkb", "fts.db"))
        db.execute("DELETE FROM embeddings")
        db.commit()
        db.close()
        result = self.kb("search", "baking", "--json")
        self.assertEqual([row["id"] for row in json.loads(result.stdout)], [self.BREAD])
        self.assertIn("building the semantic index (3 entries)...", result.stderr)

    def test_without_the_model(self):
        self.env["PKB_SEMANTIC_MODEL"] = "nobody/missing"
        indexed = self.kb("index")
        self.assertEqual(indexed.returncode, 0)
        self.assertIn("semantic index skipped: model 'nobody/missing' isn't available locally", indexed.stdout)
        result = self.kb("search", "flour", "--json")
        self.assertEqual([row["id"] for row in json.loads(result.stdout)], [self.BREAD])
        self.assertIn("semantic search unavailable, using keyword only", result.stderr)
        refused = self.kb("search", "flour", "--semantic", "--json")
        self.assertEqual((refused.returncode, refused.stdout), (1, ""))
        self.assertIn("semantic search unavailable: model 'nobody/missing'", json.loads(refused.stderr)["error"])

    def test_switched_off(self):
        with open(os.path.join(self.root, ".pkb", "config.yml"), "w") as f:
            f.write("semantic:\n  enabled: false\n")
        self.assertNotIn("embedded", self.ok("index"))
        self.assertEqual(self.found("baking"), [])
        self.assertIn("switched off", self.kb("search", "baking", "--semantic").stderr)

    def test_doctor_says_how_it_stands(self):
        self.ok("index")
        self.assertIn(f"semantic index is current (2/2 embedded, {self.model})", self.kb("doctor").stdout)


class Hub(http.server.BaseHTTPRequestHandler):
    """The two requests it takes to fetch a model from Hugging Face."""

    def do_GET(self):
        self.server.asked.append(self.path)
        sha = "0123456789abcdef0123456789abcdef01234567"
        files = {f"/test/tiny/resolve/{sha}/{name}": data for name, data in model_files().items()}
        files["/api/models/test/tiny/revision/main"] = json.dumps({"sha": sha}).encode()
        data = files.get(self.path)
        self.send_response(200 if data is not None else 404)
        self.send_header("Content-Length", str(len(data or b"")))
        self.end_headers()
        self.wfile.write(data or b"")

    def log_message(self, *args):
        pass


@unittest.skipUnless(os.environ.get("KB_BIN"), "Python kb downloads through huggingface_hub")
class DownloadTest(SemanticCase):
    def setUp(self):
        super().setUp()
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Hub)
        server.asked = []
        self.server = server
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        del self.env["HF_HUB_OFFLINE"]
        self.env["HF_ENDPOINT"] = f"http://127.0.0.1:{server.server_address[1]}"
        self.env["PKB_SEMANTIC_MODEL"] = "test/tiny"

    def test_index_fetches_a_missing_model_once(self):
        # an ordinary write never reaches the network
        self.ok("new", "how-to", "Quiet")
        self.ok("search", "flour")
        self.assertEqual(self.server.asked, [])
        self.assertIn("embedded", self.ok("index"))
        self.assertEqual(len(self.server.asked), 4)
        cache = os.path.join(self.home, ".cache", "huggingface", "hub", "models--test--tiny")
        with open(os.path.join(cache, "refs", "main")) as f:
            self.assertTrue(os.path.isfile(os.path.join(cache, "snapshots", f.read(), "model.safetensors")))
        self.assertEqual(self.found("baking"), [self.BREAD])
        self.ok("index")
        self.assertEqual(len(self.server.asked), 4)

    def test_a_failed_download_leaves_nothing_half_done(self):
        self.env["PKB_SEMANTIC_MODEL"] = "test/absent"
        result = self.kb("index")
        self.assertEqual(result.returncode, 0)
        self.assertIn("semantic index skipped: model 'test/absent' isn't available", result.stdout)
        self.assertFalse(os.path.exists(os.path.join(self.home, ".cache", "huggingface", "hub",
                                                     "models--test--absent", "refs")))


del SemanticCase
if __name__ == "__main__":
    unittest.main()
