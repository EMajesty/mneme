# mneme

Mneme is a small, local-first ebook library browser. It observes existing
files and stores identities, extracted metadata, tags, and locations in an
XDG SQLite database. It never moves, renames, deletes, or rewrites source
books.

## Run

```sh
nix run .
mneme roots add ~/Books
mneme sync
mneme
```

The first root can be added with the CLI. Configuration is stored at
`$XDG_CONFIG_HOME/mneme/config.toml` (or `~/.config/mneme/config.toml`), data
at `$XDG_DATA_HOME/mneme/library.sqlite3`, and disposable covers at
`$XDG_CACHE_HOME/mneme/covers/`. `--config PATH` is useful for tests.

Useful commands are `mneme list`, `mneme search 'author:gibson'`,
`mneme roots list`, `mneme doctor`, and `mneme sync --refresh-metadata`;
list and search accept `--json`.
Recognized formats are EPUB, PDF, MOBI, and AZW3. EPUB and PDF metadata use
bounded local parsing, with filename fallback for other formats.

In the browser, use `j/k` or arrows to navigate, `/` to search, `r` to sync,
`g/G` for first/last, `R` to refresh metadata without rehashing unchanged files,
`?` for help, and `q` to quit. Search supports terms and
filters such as `author:gibson`, `title:neuromancer`, `tag:cyberpunk`,
`format:epub`, `series:sprawl`, `missing:true`, and `duplicate:true`.

## Development

```sh
nix develop
cargo fmt --all
cargo test
cargo clippy --all-targets -- -D warnings
nix build
```

## M01 limitations

This proof of concept has no online metadata, filesystem watching, PDF cover
rendering, external-reader keybinding, or rich metadata/tag editing overlay.
The persistent database, reconciliation identity handling, CLI, background
startup indexing, search, and core TUI browser are implemented first.

Indexing is worker-owned and incremental. The TUI first receives cached
records from the worker, then applies bounded book/progress events as
reconciliation commits them. Filesystem traversal, hashing, parsing, and
SQLite writes never run on the TUI thread. Press `r` to start a sync, `r`
again or `Ctrl-C` to cancel it, and use `/` for non-blocking search input. A
slow or unavailable root reports an error and is not used for missing-file
reconciliation. Metadata extraction has a revision stored with each indexed
location. Refresh reparses unchanged files while retaining identities,
locations, tags, and user overrides. Display text is sanitized and truncated
by terminal cell width before reaching the terminal.
