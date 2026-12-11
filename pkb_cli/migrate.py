"""`kb migrate`: move this install to the kb binary (spec 0004, T10).

The updates already in the field end with `kb service refresh`, which is where a bridge release
starts this. Everything is checked before anything is changed, and a failure after the binary is
in place puts the Python install back, so a move either completes or leaves kb as it was."""
import hashlib
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import typing

from . import __version__
from . import updater

# the same names `.github/workflows/binaries.yml` gives the files of a release
ASSETS = {("Darwin", "arm64"): "kb-aarch64-apple-darwin", ("Linux", "x86_64"): "kb-x86_64-unknown-linux-musl"}


class Plan(typing.NamedTuple):
    version: str
    asset: str
    shim: str       # `kb` on PATH, a link into the uv/pipx environment
    python: str     # the environment's interpreter, which hooks written by this install name
    uninstall: list
    slug: str


def asset_name(system, machine):
    return ASSETS.get((system, machine))


def uninstall_command(installer):
    return ["uv", "tool", "uninstall", "pkb-cli"] if installer == "uv" else ["pipx", "uninstall", "pkb-cli"]


def make_plan():
    """(Plan, None), or (None, why this install can't be moved)."""
    if updater._checkout_root():
        return None, ("this kb runs from a source checkout -- build the binary with `cargo build --release` "
                      "and run `target/release/kb migrate`")
    installer = updater._installer()
    if not installer:
        return None, "this kb wasn't installed with uv or pipx -- install the binary with install.sh"
    system, machine = platform.system(), platform.machine()
    asset = asset_name(system, machine)
    if not asset:
        return None, f"there is no kb binary for {system} on {machine} yet"
    if not re.fullmatch(r"\d+(\.\d+)*", __version__):
        return None, f"kb {__version__} has no release to take the binary from"
    shim = shutil.which("kb")
    prefix = os.path.realpath(sys.prefix)
    if not shim or not os.path.realpath(shim).startswith(prefix + os.sep):
        return None, "the `kb` on PATH isn't this install's"
    return Plan(__version__, asset, shim, sys.executable, uninstall_command(installer), updater.TOOL_REPO_SLUG), None


def _stay(why):
    print(f"kb migrate: {why} -- the Python kb stays; `kb update` will try again")
    return 1


def _fetch(plan, stage, binary):
    """Download the binary into `binary` and check it. None if all is well, else why not."""
    base = os.environ.get("PKB_CLI_DOWNLOADS") or "https://github.com"
    from_ = f"{base.rstrip('/')}/{plan.slug}/releases/download/v{plan.version}"
    sums = os.path.join(stage, "sum")
    # curl, so that the operating system verifies certificates
    for name, dest in ((plan.asset, binary), (plan.asset + ".sha256", sums)):
        try:
            done = subprocess.run(["curl", "-fsSL", "-o", dest, f"{from_}/{name}"], capture_output=True, text=True)
        except OSError as e:
            return f"couldn't run curl: {e}"
        if done.returncode != 0:
            return f"couldn't download {from_}/{name}"
    with open(sums, encoding="utf-8") as f:
        want = (f.read().split() or [""])[0]
    with open(binary, "rb") as f:
        if hashlib.sha256(f.read()).hexdigest() != want:
            return "the download doesn't match its checksum"
    os.chmod(binary, 0o755)
    try:
        said = subprocess.run([binary, "--version"], capture_output=True, text=True, timeout=30).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        said = ""
    if said != f"kb {plan.version}":
        return f"the downloaded kb {plan.version} wouldn't start here"
    return None


def _restore(shim, original):
    """Put the link to the Python install back, in one rename."""
    link = shim + ".restore"
    if os.path.lexists(link):
        os.remove(link)
    os.symlink(original, link)
    os.replace(link, shim)


def migrate(plan):
    """Move this install to the binary. 0 if it moved, 1 if the Python kb stays."""
    if not os.path.islink(plan.shim):
        return _stay(f"{plan.shim} isn't a link into the uv/pipx environment")
    original = os.readlink(plan.shim)
    stage = tempfile.mkdtemp(prefix=".kb-migrate.", dir=os.path.dirname(plan.shim))  # one rename from where it lives
    swapped = False
    try:
        binary = os.path.join(stage, plan.asset)
        why = _fetch(plan, stage, binary)
        if why:
            return _stay(why)
        keep = os.path.join(stage, "keep")
        shutil.copy2(binary, keep)
        os.replace(binary, plan.shim)
        swapped = True
        # the binary repoints services, hooks and the skill at itself
        if subprocess.run([plan.shim, "migrate"]).returncode != 0:
            _restore(plan.shim, original)
            swapped = False
            return _stay("the binary's own `kb migrate` failed")
        # no way back from here: the binary works, whatever happens to the Python install
        swapped = False
        removed = subprocess.run(plan.uninstall, capture_output=True, text=True)
        # the uninstall takes `kb` out of the bin folder too
        os.replace(keep, plan.shim)
        if removed.returncode == 0 and not os.path.exists(plan.python):
            # git hooks written by this install run `<python> -m pkb_cli.validate_frontmatter`, in
            # repos nobody may know of: answer them with the binary
            os.makedirs(os.path.dirname(plan.python), exist_ok=True)
            with open(plan.python, "w", encoding="utf-8") as f:
                f.write(f'#!/bin/sh\nexec "{plan.shim}" validate\n')
            os.chmod(plan.python, 0o755)
        elif removed.returncode != 0:
            print(f"kb migrate: couldn't remove the Python install ({' '.join(plan.uninstall)}); it is harmless, "
                  "and can be removed by hand")
        print(f"kb moved to the kb binary ({plan.version}) at {plan.shim}")
        return 0
    except OSError as e:
        if swapped:
            try:
                _restore(plan.shim, original)
            except OSError:
                pass
        return _stay(str(e))
    finally:
        shutil.rmtree(stage, ignore_errors=True)


def attempt():
    """Move if this install can, for `kb service refresh`. True if it moved. Quiet if this install
    isn't one that moves; PKB_CLI_NO_MIGRATE=1 stops it."""
    if os.environ.get("PKB_CLI_NO_MIGRATE"):
        return False
    plan, _ = make_plan()
    return plan is not None and migrate(plan) == 0


def cmd_migrate(args):
    plan, why = make_plan()
    if plan is None:
        print(f"kb migrate: {why}", file=sys.stderr)
        return 1
    return migrate(plan)
