# How to browse and search your projects' documentation

Use this guide to read the markdown in your other projects and note folders
from `kb`, without copying it anywhere.

## Add folders in the web UI

In `kb web`, click **Add folders…** under **Projects** in the sidebar (on a
narrower window, choose it in the **Projects…** menu), or open **Manage** →
**Folders**.

- **Find documentation** — enter a directory such as `~/Code` and **Scan**. Each
  project found shows its page count and which Diataxis folders it has. **Add**
  or **Ignore** them one at a time, or **Add all**. Scanning alone adds nothing.
- **Add one folder** — enter its path, and a name if you don't want the
  directory's. Use this too when two projects share a directory name.
- **Added folders** — open, **Remove** or **Ignore** one (click twice).
- **Ignored by scans** — **Stop ignoring** lets scans find a directory again.

Type paths in full or starting with `~/`.

## Add folders in a terminal

Find the projects that have a `docs/` folder, then add the ones you want:

```bash
kb folders scan ~/Code                      # lists them; changes nothing
kb folders add ~/Code/my-app                # add one
kb folders add ~/Code/site.com/www --name site
kb folders scan ~/Code --add                # or add everything it finds
```

Any folder works. When it has markdown under `docs/`, those are its pages;
otherwise every `.md` file under the folder is. Hidden folders,
`node_modules`, `vendor`, build output and docs-site menus (`_sidebar.md` and
the like) are left out.

Run `kb folders scan ~/Code --add` again whenever you start new projects: it
adds only those that aren't on the list yet, and marks them `new`.

`kb folders list` shows what is added, and `kb folders pages my-app` lists one
folder's pages. `kb folders rm my-app` takes a folder off the list and leaves
its files alone.

## Leave folders out of scans

A later `scan --add` brings back anything you only removed. To keep a folder
out, ignore it:

```bash
kb folders ignore my-app                    # removes it and keeps it out
kb folders ignore ~/Code/archive            # a directory and everything under it
kb folders ignore                           # list what is ignored
kb folders unignore ~/Code/archive          # let scans find it again
```

Ignoring a parent directory doesn't remove folders under it that are already
added. `kb folders add` on an ignored folder adds it and stops ignoring it.

## Search and read in a terminal

```bash
kb search "deploy"                          # your notes and every added folder
kb search "deploy" --project my-app         # one folder only
kb show my-app:how-to/deploy                # a page is <folder>:<path under docs>
```

`--type how-to` also matches pages in a `how-to/` (or `how-to-guides/`)
folder. Pages have no tags, so `--tag` returns only notes.

## Read in the web UI

Run `kb web`. Added folders are listed under **Projects** in the sidebar, or in
the **Projects…** menu on a narrower window. A project opens as a reading page:

- the tree on the left has the four Diataxis folders first, then your others;
- links between pages work, as do links to headings and to the project's other
  markdown files. A link to anything else is underlined with dots;
- **Back** works, and each page has its own address you can bookmark;
- **Open in editor** opens the file with your `kb config editor` if that editor
  opens its own window (VS Code, Cursor, Zed, Sublime Text and similar), and
  otherwise with the system's default text editor. **Copy path** copies the
  file's location;
- **⌘K** searches notes and pages together; tick **only <project>** to narrow it.

Pages are read from disk each time, so edits and `git pull` show up when you
reopen a page or return to the tab.

## Limits

- Pages are read-only in `kb`: edit them where they live.
- Pages are matched by keyword only, even with
  [semantic search](search-by-meaning.md) installed.
- Pages stay out of the notes feed.

The folder list is kept in this machine's
[`config.json`](../reference/config.md#machine-local-preferences), so project
paths never reach your data repo. See [reference: CLI commands](../reference/cli.md).
