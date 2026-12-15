# Mneme development guide

Mneme is a single-crate, local-first Rust application. Source ebook files are
never moved, renamed, deleted, or rewritten by the application. SQLite stores
logical book identities, content identities, locations, extracted metadata,
overrides, and tags. A file becoming unavailable must not delete its book or
user metadata.

Keep filesystem work off the TUI thread. Reconciliation only marks files
missing after a successful scan of the relevant configured root. Do not follow
directory symlinks by default, do not shell-interpolate paths, and treat books
as untrusted input. Keep dependencies and abstractions small.

The TUI owns only an in-memory book model. A worker owns the SQLite connection
and publishes cached-load, scan, incremental-book, progress, error, completion,
and cancellation events over a bounded channel. Do not reintroduce a shared
`Arc<Mutex<Connection>>`, synchronous database reads from rendering/input
code, nested blocking input loops, or full-database reloads for each book.
SQLite uses WAL mode; database locks and NAS calls belong to the worker.
Metadata parsers validate candidates and use `metadata::fallback` rather than
inventing authors or duplicating filename parsing. Increment the metadata
revision when extraction behavior changes; refresh must reuse stored hashes.
All strings entering Ratatui or CLI output pass through `display` sanitization
and cell-width truncation.

Commands: `cargo fmt --all`, `cargo test`, `cargo clippy --all-targets -- -D warnings`,
`nix develop`, `nix build`, and `nix run .`.
