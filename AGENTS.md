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

Commands: `cargo fmt --all`, `cargo test`, `cargo clippy --all-targets -- -D warnings`,
`nix develop`, `nix build`, and `nix run .`.
