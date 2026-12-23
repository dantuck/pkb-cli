# pkb-cli

The `kb` command-line tool for a [Diataxis](https://diataxis.fr/)-based personal
knowledge base. This repo is the tool only — it has no opinion about your actual
notes, which live in a separate (typically private) data repo containing
`tutorials/`, `how-to/`, `reference/`, `explanation/`, `notes/`, `journal/`, `inbox/`,
`sources/`, and a `.pkb/` config directory.

**Documentation** (also organized by Diataxis — see [docs/](docs/)):

- New here? Start with the [getting started tutorial](docs/tutorials/getting-started.md).
- Task in mind? See the [how-to guides](docs/how-to/) — pointing `kb` at a
  data repo, searching with no tooling at all, triaging the inbox, ingestion
  credentials, the Claude Code skill, the web UI.
- Looking something up? See [reference](docs/reference/) — the full CLI
  surface, `config.yml` keys, repo layout, frontmatter schema, ingestion contract, journal
  conventions.
- Curious why it's built this way? See [explanation](docs/explanation/) — design
  principles and the search architecture.

## Install

`kb` is a single program with nothing else to install. This downloads the latest release, checks it
and runs `kb setup`:

```bash
curl -fsSL https://raw.githubusercontent.com/dantuck/pkb-cli/main/install.sh | bash
```

Releases carry binaries for macOS on Apple silicon, Linux on x86_64 and Windows. By hand: take the
one for your machine and its `.sha256` from the
[releases page](https://github.com/dantuck/pkb-cli/releases/latest), check it, name it `kb`, put it
on your `PATH` and run `kb setup`.

Without a terminal, `kb setup` takes each prompt's default, which includes
installing missing optional tools with Homebrew. A script or app that
shouldn't do that can run `kb setup --no-install`, or install with
`| bash -s -- --no-install`.

Update with `kb update`. To build it yourself, `git clone` the repo and run
`cargo build --release`; the binary is `target/release/kb`.

Next: point it at a data repo — see [how-to: use a data
repo](docs/how-to/use-a-data-repo.md), or walk through the full
[getting started tutorial](docs/tutorials/getting-started.md).

On a network that inspects HTTPS, such as Zscaler? See
[how-to: work behind an inspecting proxy](docs/how-to/work-behind-an-inspecting-proxy.md).

## Jotlet: `kb` in your Mac's menu bar

[Jotlet](https://jotlet.plantolive.app/) is a free app for searching your notes,
writing the journal and managing TODOs without opening a terminal.
**[Try it in your browser](https://jotlet.plantolive.app/#demo)**, with nothing
to install.

[![The Jotlet panel searching notes. Select it to try the demo.](https://jotlet.plantolive.app/panel-dark.png)](https://jotlet.plantolive.app/#demo)

## Layout

```
pkb-cli/
  src/                  the `kb` binary (Rust)
  pkb_cli/              the Python original, kept to move existing installs; its templates
                        and skill are built into the binary
    cli.py              argparse wiring and command handlers
    sync_*.py, ...      ingestion, indexing, validation, `kb web` server
    skills/kb/          Claude Code skill (SKILL.md), `kb setup` offers to install it
    templates/          schema.sql (loaded at runtime, never copied into a data repo),
                        secrets.env.example (documentation only), and web/ (the
                        `kb web` front end: plain HTML/CSS/JS + vendored Alpine), and
                        worker/ (optional Cloudflare Worker for phone reminders; see
                        docs/how-to/get-phone-reminders.md)
  tests/                stdlib unittest suite
  docs/                 tutorials/, how-to/, reference/, explanation/
  install.sh
```

See [reference: repository layout](docs/reference/repository-layout.md) for
the data repo's own expected layout.

## Development

`kb` needs `cargo` to build; the tests also need Python 3.9+ (standard library only):

```bash
cargo test                                  # the Rust unit tests
python3 -m unittest discover -s tests -v    # black-box tests and the Python original
scripts/check.sh                            # both, plus lint and the black-box tests on the binary
```

CI ([.github/workflows/test.yml](.github/workflows/test.yml)) runs the same
command on Python 3.9 and 3.12, plus `ruff check .`, for every push/PR against
`main`. See [CONTRIBUTING.md](CONTRIBUTING.md) for the code map and how to add
a sync source.

## License

[Apache License 2.0](LICENSE).
