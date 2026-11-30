# How to use the web UI

`kb` ships a local-only web UI for browsing, capturing, and triaging your
knowledge base without a terminal.

## Start it

```bash
kb web
```

Starts a stdlib-only HTTP server bound to `127.0.0.1` (never a
network-reachable interface) and opens it in your browser. Default port is
`4173`; override with `--port`:

```bash
kb web --port 8080
```

Open it as `127.0.0.1` or `localhost`. Requests under any other host name are
refused, so a website can't read your notes by pointing its own domain at your
machine (DNS rebinding). This also rules out reaching it through a proxy that
passes its own host name along.

If a `kb web` is already listening on that port (for instance the login
service below), `kb web` doesn't fail: it just opens the running instance in
your browser and exits. It warns if that instance is serving a different data
repo than the one you're in. Use `--no-open` to skip opening the browser.

It runs in the foreground for as long as you're using it — `Ctrl-C` to stop.
Like every `kb` command, it operates on the resolved data repo (walking up
from the current directory, falling back to `~/.pkb`), so `cd` into a
specific data repo first if you want to browse something other than the
default.

## Run it as a login service instead

To have it always running at `http://127.0.0.1:4173/` without starting it by
hand each time:

```bash
kb service install                # serves the repo resolved from cwd (or --repo DIR)
kb service status
kb service uninstall
```

This installs a per-user launchd LaunchAgent on macOS, or a systemd `--user`
unit on Linux — no root/admin needed, and it still binds `127.0.0.1` only.
`--port PORT` and `--repo DIR` (at install time) work the same as `kb web
--port` / `cd`-ing into a repo first. Logs go to `~/Library/Logs/kb-web.log`
on macOS or `journalctl --user -u kb-web.service` on Linux.

## What's in it

An open page reloads its lists when your notes change, such as after a
`kb sync`. A hidden tab stops listening and catches up when you return to it.

- **Feed** — the main view: your Diataxis content, newest first, grouped by
  day and colour-coded by type (long entries are cut short; **Show more** opens
  them). Filter by
  type with the chips along the top (`tutorials`, `how-to`, `reference`,
  `explanation`, or All), or click any tag on an entry to filter by that tag
  (`clear` removes the filter). Click an entry to open it.
- **Media** — synced posts with images or videos render them inline (videos
  play in place; multiple attachments are laid out in a grid). Click any one
  to open a lightbox with next/previous navigation across that post's media.
- **Entry modal** — click any feed item to view it rendered as markdown; hit
  **edit** to change its title, body, tags, or links in place (tag/link
  inputs autocomplete against existing tags and entries). Corresponds to
  editing the file plus `kb tag`/`kb link` — never hand-edited frontmatter.
  Under the rendered entry, a **Linked from** list shows the entries that link
  to it (the same data as `kb links <id>`); click one to open it.
  Task list boxes (`- [ ]`) can be ticked right there, which saves the entry,
  and code blocks have a **Copy** button. Entries with tables, indented lines
  (such as nested lists) or hard-wrapped text are edited as markdown source
  rather than visually.
  Entries mirrored from an external source (`sources/…`) are read-only: the
  modal shows a banner linking to the origin instead of an edit button.
- **Write a full entry…** (link beside the Jot box's **Add** button) — opens a modal to
  create an entry: pick a Diataxis
  type, title, markdown body (with a preview toggle), tags, and links, then
  **create**. Equivalent to `kb new <type> "<title>" --tags ... --links ...`.
- **Search (⌘K)** — a command-palette-style jump-to-entry search over title
  and content, the same index `kb search` uses, with a line of each match.
- **Capture** — the **Jot** bar above the feed. Text typed here goes into
  *today's journal entry*, equivalent to `kb journal -m "<text>"` — this is
  quick capture, not a core-content entry.
- **Inbox** (header button, with a live count) — everything waiting for
  triage. For each item, pick a Diataxis type and **Promote**, or
  **Redirect** into today's journal, or **Discard**. Same three outcomes as
  `kb inbox <id> promote|redirect|discard`.
- **Todos** (header button, with a live count) — the full `bd` (beads) todo
  list: filter by title/id/label, or by a created/updated/closed date range
  (the **dates** button; days are in your local timezone, and "closed" appears
  once **show closed** is on), add a todo (with optional description and
  labels), and open one to change priority/type/assignee/labels/description,
  manage `blocked by`/`blocks` dependencies, add comments, and close, reopen,
  or permanently delete it. The circle on each row (coloured by priority)
  closes it on a second click.
- **Manage** (header button) — a tabbed panel that can run nearly everything
  `kb` can manage, with command output shown inline. Only one task runs at a
  time; a second request is refused until the first finishes.
  - **Overview** — kb's version with **Check for updates** / **Update now**
    (`kb update`; the login services are restarted afterwards and the page
    reloads once the server is back), a **Push** button when there are
    unpushed commits (see [how to use a data repo](use-a-data-repo.md)), and
    the same read-only checks `kb doctor` reports. Those are polled every
    couple of minutes while the tab is open and surfaced as a red count on the
    Manage button itself, so you don't need to click Doctor to find out;
    **Fix with setup** appears when something needs attention.
  - **Maintenance** — **Reindex** (with a full-rebuild option), **Sync**
    against a chosen source (`kb sync [memos|gitlab|github|beads|all]`),
    **Validate**, **Doctor**, **Triage report**, **Journal rollup**
    (`kb journal rollup [YYYY-MM]`: collects a month's daily entries into one page under `journal/summaries/`; pick from the months that have entries), and **Run setup** (`kb setup --yes`).
  - **Folders** — scan for projects with documentation, and add, remove or
    ignore them (see **Projects** below).
  - **Services** — status of the login services behind `kb service` and
    `kb sync-service`. Install, change, or remove the scheduled sync; refresh
    or uninstall the web service. Installing the web service itself stays a
    CLI step (`kb service install`), since this page is already running.
  - **Settings** — the editor preference (`kb config editor`; blank clears
    it) and which data repo is being served. Encrypted credentials are still
    edited with `kb secrets` in a terminal — they never pass through the browser.

  Update, setup, and service removal/restart ask for a second click to confirm.
  State-changing requests are also refused unless they come from this page
  itself (same-origin), so another site open in your browser can't trigger them.
- **Projects** — documentation from your other folders, with a page tree and
  working links; ⌘K searches it along with your notes. **Add folders…** (or
  **Manage** → **Folders**) scans for, adds, removes and ignores them, like
  `kb folders`. See [how to browse your projects' docs](browse-project-docs.md).
- **Theme toggle** — light / dark / system, in the header.
- **Keyboard** — `⌘K`/`Ctrl-K` search, `n` new entry, `j`/`k` next/previous
  entry, `Enter` open the focused one, `e` edit it, `Esc` close. Tab reaches
  every entry, todo and tag.

## When to reach for it instead of the CLI

The web UI is a convenience layer over the same operations as `kb`'s
subcommands — nothing it does is unavailable from the CLI, and nothing it
does bypasses frontmatter validation or reindexing. Reach for it when
browsing and clicking is more natural than remembering ids and flags (e.g.
skimming the feed by tag, or triaging a full inbox in one sitting); reach for
the CLI for scripting, automation, or when you already know an entry's id.

See [reference: CLI commands](../reference/cli.md) for the command-line
equivalents of everything above.
