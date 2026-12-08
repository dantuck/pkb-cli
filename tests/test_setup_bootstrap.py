"""Tests for `kb setup` bootstrapping a central kb at ~/.pkb when no data repo
exists anywhere -- previously this just printed a todo telling the user to
`mkdir -p ~/.pkb/.pkb && git init` by hand, which made every brand-new
machine's first `kb setup` (including the one install.sh runs automatically)
a no-op unless you already had a data repo.
"""
import argparse
import contextlib
import io
import os
import shutil
import tempfile
import unittest
from unittest import mock


from pkb_cli import pkb_common as pc  # noqa: E402


import fakes  # noqa: E402
from pkb_cli import onboarding
from pkb_cli import cli as kb_cli
from pkb_cli import service  # noqa: E402


@unittest.skipUnless(shutil.which("git"), "git required for setup bootstrap")
class SetupBootstrapTest(unittest.TestCase):
    def setUp(self):
        fakes.patch_tool_status(self)
        self._home = tempfile.TemporaryDirectory()
        self._cwd = tempfile.TemporaryDirectory()
        self.addCleanup(self._home.cleanup)
        self.addCleanup(self._cwd.cleanup)

        self._orig_home = os.environ.get("HOME")
        self._orig_cwd = os.getcwd()
        self._orig_repo_root = pc.REPO_ROOT
        os.environ["HOME"] = self._home.name
        os.chdir(self._cwd.name)
        pc.REPO_ROOT = None

        def restore():
            os.chdir(self._orig_cwd)
            if self._orig_home is None:
                os.environ.pop("HOME", None)
            else:
                os.environ["HOME"] = self._orig_home
            pc.REPO_ROOT = self._orig_repo_root

        self.addCleanup(restore)

    def _run_setup(self):
        # cmd_setup's optional-deps step is guided but unconditional with --yes,
        # so a real `brew` on the test machine would actually get shelled out
        # to. Hide it so this test can't touch the real machine.
        args = argparse.Namespace(yes=True, no_install=False)
        buf = io.StringIO()
        real_which = shutil.which
        with contextlib.redirect_stdout(buf), \
                mock.patch.object(kb_cli.shutil, "which", side_effect=lambda name: None if name == "brew" else real_which(name)):
            onboarding.cmd_setup(args)
        return buf.getvalue()

    def test_bootstraps_central_kb_when_none_found(self):
        central = os.path.join(self._home.name, ".pkb")
        self.assertFalse(os.path.isdir(central))

        output = self._run_setup()

        self.assertTrue(os.path.isdir(os.path.join(central, ".pkb")))
        self.assertTrue(os.path.isdir(os.path.join(central, ".git")))
        self.assertIn("created central kb", output)

    def test_second_run_does_not_reinit_git(self):
        self._run_setup()
        central = os.path.join(self._home.name, ".pkb")
        git_dir = os.path.join(central, ".git")
        before = os.stat(git_dir).st_mtime_ns

        pc.REPO_ROOT = None
        self._run_setup()

        self.assertEqual(before, os.stat(git_dir).st_mtime_ns)

    def test_yes_never_installs_the_reminder_job_but_points_at_it(self):
        # a scheduled background job is opt-in: --yes accepts defaults, and the default is no
        with mock.patch.object(service, "_interval_service_install") as install, \
                mock.patch.object(service, "_service_state",
                                  return_value={"installed": False, "running": False, "detail": "not installed"}):
            output = self._run_setup()
        install.assert_not_called()
        if shutil.which("bd"):
            self.assertIn("kb remind install", output)

    def test_no_install_never_runs_brew(self):
        # parsed from the real command line, with --yes, so the flag has to win over it
        args = kb_cli.build_parser().parse_args(["setup", "--yes", "--no-install"])
        buf = io.StringIO()
        real_which, real_run = shutil.which, onboarding.subprocess.run
        ran = []

        def run(cmd, *a, **kw):
            ran.append(cmd[0])
            return real_run(cmd, *a, **kw) if cmd[0] == "git" else mock.Mock(returncode=0, stdout="", stderr="")

        with contextlib.redirect_stdout(buf), \
                mock.patch.object(onboarding.shutil, "which",
                                  side_effect=lambda name: "/fake/brew" if name == "brew" else real_which(name)), \
                mock.patch.object(onboarding.health, "missing_deps_with_formulas", return_value=[("rg", "ripgrep")]), \
                mock.patch.object(onboarding.subprocess, "run", side_effect=run):
            onboarding.cmd_setup(args)

        self.assertNotIn("brew", ran)
        self.assertIn("brew install ripgrep", buf.getvalue())

    def test_existing_data_repo_elsewhere_is_not_overridden(self):
        # A repo found by walking up from cwd should win over bootstrapping a
        # central kb, same as pc.find_repo_root's normal precedence.
        os.makedirs(os.path.join(self._cwd.name, ".pkb"), exist_ok=True)
        pc.REPO_ROOT = None

        self._run_setup()

        central = os.path.join(self._home.name, ".pkb")
        self.assertFalse(os.path.isdir(central))


if __name__ == "__main__":
    unittest.main()
