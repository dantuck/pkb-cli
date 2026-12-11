"""The bridge's move from a Python install to the binary (spec 0004, T10). A fake GitHub serves the
release, a fake `uv` removes the tool as the real one does, and the "binary" is a script that
records how it was run."""
import hashlib
import io
import os
import shutil
import stat
import tempfile
import threading
import unittest
from contextlib import redirect_stdout
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest import mock

from pkb_cli import migrate

ASSET = "kb-x86_64-unknown-linux-musl"
VERSION = "9.9.9"


def new_kb(version=VERSION, starts=True):
    if not starts:
        return b"#!/bin/sh\nexit 1\n"
    return (f'#!/bin/sh\n[ "$1" = --version ] && {{ echo "kb {version}"; exit 0; }}\n'
            'echo "$@" >> "$HOME/kb.log"\n[ -e "$HOME/migrate-fails" ] && exit 1\nexit 0\n').encode()


class Files(BaseHTTPRequestHandler):
    def do_GET(self):
        body = self.server.files.get(self.path)
        self.send_response(200 if body is not None else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")

    def log_message(self, *args):
        pass


class MigrateTest(unittest.TestCase):
    def setUp(self):
        self.home = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.home)
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Files)
        self.server.files = {}
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        patch = mock.patch.dict(os.environ, {
            "HOME": self.home, "PKB_CLI_DOWNLOADS": f"http://127.0.0.1:{self.server.server_port}"})
        patch.start()
        self.addCleanup(patch.stop)
        # what uv leaves: a tool environment, and a link to its `kb` on PATH
        self.env_dir = os.path.join(self.home, "uv", "tools", "pkb-cli")
        self.bin = os.path.join(self.home, ".local", "bin")
        self.python = os.path.join(self.env_dir, "bin", "python")
        self.target = os.path.join(self.env_dir, "bin", "kb")
        os.makedirs(self.bin)
        for path in (self.python, self.target):
            os.makedirs(os.path.dirname(path), exist_ok=True)
            with open(path, "w") as f:
                f.write("#!/bin/sh\necho python\n")
            os.chmod(path, 0o755)
        self.shim = os.path.join(self.bin, "kb")
        os.symlink(self.target, self.shim)
        # `uv tool uninstall pkb-cli`: the environment goes, and so does the link in the bin folder
        self.uv = os.path.join(self.home, "uv")
        with open(os.path.join(self.home, "uninstall"), "w") as f:
            f.write(f'#!/bin/sh\n[ -e "$HOME/uninstall-fails" ] && exit 1\nrm -rf "{self.env_dir}" "{self.shim}"\n')
        os.chmod(os.path.join(self.home, "uninstall"), 0o755)
        self.plan = migrate.Plan(version=VERSION, asset=ASSET, shim=self.shim, python=self.python,
                                 uninstall=[os.path.join(self.home, "uninstall")], slug="dantuck/pkb-cli")
        self.release()

    def release(self, program=None, checksum=None):
        program = new_kb() if program is None else program
        digest = checksum or hashlib.sha256(program).hexdigest()
        base = f"/dantuck/pkb-cli/releases/download/v{VERSION}"
        self.server.files = {f"{base}/{ASSET}": program, f"{base}/{ASSET}.sha256": f"{digest}  {ASSET}\n".encode()}

    def run_it(self):
        out = io.StringIO()
        with redirect_stdout(out):
            code = migrate.migrate(self.plan)
        return code, out.getvalue()

    def log(self):
        try:
            with open(os.path.join(self.home, "kb.log")) as f:
                return f.read().splitlines()
        except FileNotFoundError:
            return []

    def assertUntouched(self):
        self.assertEqual(os.readlink(self.shim), self.target)
        self.assertTrue(os.path.isfile(self.python))
        self.assertEqual(os.listdir(self.bin), ["kb"], "something was left behind")

    def test_the_binary_takes_the_place_of_the_python_install(self):
        code, out = self.run_it()
        self.assertEqual(code, 0, out)
        self.assertFalse(os.path.islink(self.shim))
        with open(self.shim, "rb") as f:
            self.assertEqual(f.read(), new_kb())
        self.assertTrue(os.stat(self.shim).st_mode & stat.S_IXUSR)
        self.assertEqual(self.log(), ["migrate"])
        self.assertFalse(os.path.exists(self.target))
        self.assertEqual(os.listdir(self.bin), ["kb"])
        self.assertIn(f"moved to the kb binary ({VERSION})", out)

    def test_hooks_that_still_name_the_old_python_keep_working(self):
        self.run_it()
        # the hook is `exec "<python>" -m pkb_cli.validate_frontmatter`, run in the repo
        with open(self.python) as f:
            self.assertEqual(f.read(), f'#!/bin/sh\nexec "{self.shim}" validate\n')
        self.assertTrue(os.stat(self.python).st_mode & stat.S_IXUSR)

    def refused(self, *needles):
        code, out = self.run_it()
        self.assertEqual(code, 1, out)
        for needle in needles:
            self.assertIn(needle, out)
        self.assertIn("the Python kb stays", out)
        self.assertUntouched()
        self.assertEqual(self.log(), [])

    def test_a_bad_checksum(self):
        self.release(checksum="0" * 64)
        self.refused("checksum")

    def test_a_binary_that_does_not_start(self):
        self.release(program=new_kb(starts=False))
        self.refused("wouldn't start")

    def test_a_binary_of_another_version(self):
        self.release(program=new_kb(version="1.0.0"))
        self.refused("wouldn't start")

    def test_a_download_that_fails(self):
        self.server.files = {}
        self.refused("couldn't download")

    def test_a_migration_that_fails_puts_everything_back(self):
        open(os.path.join(self.home, "migrate-fails"), "w").close()
        code, out = self.run_it()
        self.assertEqual(code, 1, out)
        self.assertIn("the Python kb stays", out)
        self.assertUntouched()
        self.assertFalse(os.path.islink(self.python))

    def test_an_uninstall_that_fails_leaves_python_beside_the_binary(self):
        open(os.path.join(self.home, "uninstall-fails"), "w").close()
        code, out = self.run_it()
        self.assertEqual(code, 0, out)
        self.assertIn("couldn't remove the Python install", out)
        with open(self.shim, "rb") as f:
            self.assertEqual(f.read(), new_kb())
        with open(self.python) as f:
            self.assertEqual(f.read(), "#!/bin/sh\necho python\n")  # not replaced by the shim
        self.assertEqual(os.listdir(self.bin), ["kb"])

    def test_a_kb_that_is_not_a_link_is_not_ours_to_replace(self):
        os.remove(self.shim)
        with open(self.shim, "w") as f:
            f.write("something else")
        code, out = self.run_it()
        self.assertEqual(code, 1, out)
        with open(self.shim) as f:
            self.assertEqual(f.read(), "something else")


class PlanTest(unittest.TestCase):
    def test_the_binaries_there_are(self):
        self.assertEqual(migrate.asset_name("Darwin", "arm64"), "kb-aarch64-apple-darwin")
        self.assertEqual(migrate.asset_name("Linux", "x86_64"), "kb-x86_64-unknown-linux-musl")
        self.assertIsNone(migrate.asset_name("Darwin", "x86_64"))
        self.assertIsNone(migrate.asset_name("Windows", "AMD64"))

    def test_the_uninstall_command_is_the_installers(self):
        self.assertEqual(migrate.uninstall_command("uv"), ["uv", "tool", "uninstall", "pkb-cli"])
        self.assertEqual(migrate.uninstall_command("pipx"), ["pipx", "uninstall", "pkb-cli"])

    def test_a_source_checkout_is_told_to_build(self):
        with mock.patch.object(migrate.updater, "_checkout_root", return_value="/src/pkb-cli"):
            plan, why = migrate.make_plan()
        self.assertIsNone(plan)
        self.assertIn("cargo build --release", why)

    def test_an_install_that_is_not_uv_or_pipx_is_left_alone(self):
        with mock.patch.object(migrate.updater, "_checkout_root", return_value=None), \
                mock.patch.object(migrate.updater, "_installer", return_value=None):
            plan, why = migrate.make_plan()
        self.assertIsNone(plan)
        self.assertIn("uv or pipx", why)

    def test_the_automatic_move_can_be_switched_off(self):
        with mock.patch.dict(os.environ, {"PKB_CLI_NO_MIGRATE": "1"}), \
                mock.patch.object(migrate, "migrate") as move:
            self.assertFalse(migrate.attempt())
        move.assert_not_called()


class ServiceRefreshTest(unittest.TestCase):
    """The updates already out there end with `kb service refresh`, which is how this starts."""

    def run_refresh(self, moved):
        from pkb_cli import service
        with mock.patch.object(migrate, "attempt", return_value=moved), \
                mock.patch.object(service, "service_kind", return_value="systemd"), \
                mock.patch.object(service, "_service_refresh", return_value=0) as refresh:
            args = mock.Mock(action="refresh")
            self.assertEqual(service.cmd_service(args), 0)
        return refresh

    def test_a_kb_that_moved_has_nothing_more_to_refresh(self):
        self.run_refresh(True).assert_not_called()

    def test_a_kb_that_stayed_refreshes_as_before(self):
        self.run_refresh(False).assert_called_once()


class UpdateTest(unittest.TestCase):
    """Not every machine runs `kb service refresh` after an update, so the bridge's own `kb update`
    moves as well."""

    def run_update(self, moved, check=False):
        from pkb_cli import updater
        with mock.patch.object(migrate, "attempt", return_value=moved), \
                mock.patch.object(updater, "apply_update", return_value=(0, False)) as apply:
            self.assertEqual(updater.cmd_update(mock.Mock(check=check)), 0)
        return apply

    def test_a_kb_that_moved_has_nothing_to_update(self):
        self.run_update(True).assert_not_called()

    def test_a_kb_that_stayed_updates_as_before(self):
        self.run_update(False).assert_called_once()

    def test_checking_moves_nothing(self):
        with mock.patch.object(migrate, "attempt") as attempt:
            self.run_update(False, check=True)
        attempt.assert_not_called()


if __name__ == "__main__":
    unittest.main()
