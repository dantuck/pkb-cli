"""kb setup: idempotent first-run/repair onboarding -- hook, index, skill link, optional tools, services."""
import contextlib
import io
import os
import shutil
import subprocess

from . import admin
from . import health
from . import notifier
from . import pkb_common as pc
from . import reminders
from . import report
from . import semantic
from . import service
from . import sources
from . import updater

PKG_DIR = os.path.dirname(os.path.abspath(__file__))
_confirm = pc.confirm


def _tilde(path):
    home = os.path.expanduser("~")
    return "~" + path[len(home):] if path.startswith(home + os.sep) else path


def cmd_setup(args):
    # root is optional: --install (and the tool/sync checks below) don't need a data
    # repo at all -- only the hook/index/bd/secrets steps do.
    ok, todo = [], []
    try:
        root = pc.get_repo_root()
    except SystemExit:
        # No data repo found anywhere (walking up from cwd) and no central kb at
        # ~/.pkb either -- this is a brand-new machine. Bootstrap the central kb
        # here instead of requiring a manual `mkdir -p ~/.pkb/.pkb && git init`
        # before setup can do anything, since that step was easy to miss (e.g.
        # when a scripted `kb setup --yes` runs non-interactively).
        central = os.path.join(os.path.expanduser("~"), ".pkb")
        os.makedirs(os.path.join(central, ".pkb"), exist_ok=True)
        if shutil.which("git") and not os.path.isdir(os.path.join(central, ".git")):
            subprocess.run(["git", "init", "-q"], cwd=central, check=True)
        pc.REPO_ROOT = central
        root = central
        ok.append(f"created central kb at {_tilde(central)} (none found)")

    # 0. kb itself is put on PATH by the installer (pipx/uv/pip); just confirm it.
    on_path = shutil.which("kb")
    if on_path:
        ok.append(f"kb on PATH ({_tilde(on_path)})")
    else:
        todo.append(report.Note("`kb` isn't on your PATH -- if installed with pipx, run this and open a new shell",
                                fix="pipx ensurepath"))

    # 0b. install the bundled Claude Code skill -- guided, default no (not
    # everyone using kb also uses Claude Code). A symlink, not a copy --
    # Claude Code follows a skill-directory symlink and reads SKILL.md from
    # the target, so this repo stays the single source of truth and a `kb
    # update` picks up any skill changes automatically, same reasoning as
    # symlinking the kb binary itself above.
    skill_src = os.path.join(PKG_DIR, "skills", "kb")
    skill_dir = os.path.expanduser("~/.claude/skills")
    skill_target = os.path.join(skill_dir, "kb")
    if os.path.islink(skill_target) and os.readlink(skill_target) == skill_src:
        ok.append(f"Claude Code skill ({_tilde(skill_target)})")
    elif os.path.islink(skill_target) and os.readlink(skill_target).endswith(os.path.join("skills", "kb")):
        # our own symlink from an older layout/install location -- repoint it
        os.remove(skill_target)
        os.symlink(skill_src, skill_target)
        ok.append(f"repointed kb skill -> {skill_src}")
    elif os.path.lexists(skill_target):
        todo.append(f"{skill_target} already exists and isn't this repo's skill -- remove it yourself "
                     f"if you want kb's version there")
    elif _confirm("Install the Claude Code skill for kb (lets Claude Code drive kb directly)?",
                   default=False, assume_yes=args.yes):
        os.makedirs(skill_dir, exist_ok=True)
        os.symlink(skill_src, skill_target)
        ok.append(f"installed kb skill -> {skill_target}")

    sync_sources = sources.discover_sync_sources()
    tools = health.tool_status(sync_sources)

    # 0c. install missing optional CLI deps via brew -- guided, default yes
    # (this is the "including optional tooling" part of setup: bd/beads,
    # glab/gh for sync sources, rg/fzf for Tier 1 search, sops for secrets).
    to_install = health.missing_deps_with_formulas(tools, sync_sources)
    if not to_install:
        ok.append("optional CLI tools installed")
    elif not shutil.which("brew"):
        todo.append(report.Note("brew not found -- install manually: " +
                                ", ".join(f"{t} (`{f}`)" for t, f in to_install), optional=True))
    else:
        names = ", ".join(t for t, _f in to_install)
        if not args.no_install and _confirm(f"Install missing optional CLI deps via brew ({names})?",
                                            default=True, assume_yes=args.yes):
            formulas = sorted({f for _t, f in to_install})
            result = subprocess.run(["brew", "install", *formulas], capture_output=True, text=True)
            if result.returncode == 0:
                ok.append(f"installed missing deps via brew: {', '.join(formulas)}")
                # just recheck presence of what we installed -- no need to re-discover
                # sync sources or re-run every auth_check subprocess again
                tools.update({t: shutil.which(t) is not None for t, _f in to_install})
            else:
                todo.append(f"brew install {' '.join(formulas)} failed: "
                            f"{result.stderr.strip() or result.stdout.strip()}")
        else:
            todo.append(report.Note(f"skipped installing optional deps: {names}",
                                    fix=f"brew install {' '.join(sorted({f for _t, f in to_install}))}",
                                    optional=True))

    if root is None:
        todo.append("not inside a pkb data repo (no .pkb/ found) -- cd into one to also set up the "
                     "pre-commit hook, search index, and local bd store")
    else:
        # 1. pre-commit hook -- generated directly (not a symlinked template) since it
        # must hardcode this machine's path to the tool install, which lives in a
        # separate repo from the data repo the hook runs in.
        git_dir = os.path.join(root, ".git")
        if not os.path.isdir(git_dir):
            todo.append("not a git repo (or .git not found here) -- pre-commit hook skipped")
        else:
            hook_content = health.hook_expected_content()
            hook_path, existing = health.read_hook(root)
            if existing == hook_content:
                ok.append("pre-commit hook")
            elif existing is not None and health.HOOK_MARKER not in existing:
                todo.append(f"{os.path.relpath(hook_path, root)} exists and isn't our hook -- leaving it alone")
            else:
                os.makedirs(os.path.dirname(hook_path), exist_ok=True)
                if os.path.lexists(hook_path):  # e.g. a stale/broken symlink from an older kb setup
                    os.remove(hook_path)
                with open(hook_path, "w", encoding="utf-8") as f:
                    f.write(hook_content)
                os.chmod(hook_path, 0o755)
                ok.append("installed pre-commit hook" if existing is None else "refreshed pre-commit hook path")

            # 1b. auto-commit excludes (fts.db, entry locks) -- every kb mutation
            # commits automatically, so these must be in place before that ever
            # runs, not just lazily on first write
            pc._ensure_git_excludes(root)

        # 2. FTS index
        db_path = health.index_status(root)
        full = not os.path.exists(db_path)
        rc = admin.reindex(root, full=full, quiet=True)  # warnings and errors still print
        if rc == 0:
            ok.append(f"search index {'built' if full else 'refreshed'}")
        else:
            todo.append(report.Note("index build failed -- see the error above, then rebuild", fix="kb index --full"))
        sem = health.semantic_status(root)
        if sem:
            (ok if sem[0] else todo).append(sem[1])
        elif semantic.missing_dependency() and semantic.config(root)[0]:
            todo.append(report.Note("semantic (meaning-based) search isn't installed",
                                    fix=updater.install_hint("semantic"), optional=True))

        # 3. local bd store
        if tools["bd"]:
            store_exists, _git_excluded = health.bd_store_status(root)
            if store_exists:
                ok.append("local bd (beads) store")
            else:
                result = subprocess.run(
                    ["bd", "init", "--stealth", "--non-interactive"],
                    cwd=root, capture_output=True, text=True,
                )
                if result.returncode == 0:
                    ok.append("initialized a local bd store (--stealth: excluded from git)")
                else:
                    todo.append(f"bd init failed: {result.stderr.strip() or result.stdout.strip()}")
            # 3b. TODO reminders -- opt-in, default no (a background job on a timer is
            # not something to turn on unasked, including under --yes)
            kind = service.service_kind()
            reminders_on, reminder_msg = reminders.reminder_status_line(kind)
            if reminders_on:
                ok.append(reminder_msg)
            elif kind is not None and not service._service_state(kind, "remind")["installed"]:
                if _confirm("Check for due TODOs every 5 minutes and send desktop notifications "
                            "(kb remind install)?", default=False, assume_yes=args.yes):
                    out = io.StringIO()
                    with contextlib.redirect_stdout(out):
                        rc = service._interval_service_install(kind, "remind", root, ["remind", "check"], 5,
                                                       "kb remind -- notify about due TODOs")
                    if rc != 0:
                        todo.append(f"kb remind install failed: {out.getvalue().strip()}")
                    else:
                        ok.append("installed the TODO reminder check (every 5 minutes)")
                        notified, note = notifier.finish_reminder_install()
                        (ok if notified else todo).append(note)
                else:
                    todo.append(reminder_msg)
            else:
                todo.append(reminder_msg)
        else:
            todo.append(report.Note("bd CLI not found -- only needed for local TODO tracking (kb sync beads)",
                                    fix="brew install beads", optional=True))

        # 4. secrets (sops), informational only -- never touch/create real secrets ourselves
        sops_configured, secrets_exists = health.secrets_status(root)
        if sops_configured:
            if secrets_exists:
                ok.append("secrets (.pkb/secrets.enc.env)")
            elif tools["sops"]:
                example_path = os.path.join(PKG_DIR, "templates", "secrets.env.example")
                todo.append(report.Note("no encrypted memos/gitlab/github credentials yet (expected keys: "
                                        f"{_tilde(os.path.normpath(example_path))})",
                                        fix="kb secrets", optional=True))
            else:
                todo.append("sops CLI not found -- install it to use encrypted credentials, or export "
                            "PKB_MEMOS_URL/PKB_MEMOS_TOKEN/PKB_GITLAB_PROJECT/PKB_GITHUB_REPO directly")

    # 5. cli_tool sync sources (e.g. glab/gh, required for GitLab/GitHub issue sync)
    todo.extend(sources.sync_tool_todos(sync_sources, tools))

    # 6. rg/fzf (Tier 1 search, optional -- kb search/index work without them)
    missing_search_tools = [t for t in ("rg", "fzf") if not tools[t]]
    if missing_search_tools:
        todo.append(health.search_tools_note(missing_search_tools))

    # 7. what's actually configured for sync right now (informational)
    configured = sources.sync_configured_sources(sync_sources, tools)
    if configured:
        ok.append(f"sync sources ready: {', '.join(configured)}")
    else:
        todo.append(report.Note("no sync source has credentials in this shell yet (memos/gitlab/github need "
                                "env vars, see README 'Ingestion credentials')", optional=True))

    report.print_report("kb setup", ok, todo)
    return 1 if any("failed" in t for t in todo) else 0
