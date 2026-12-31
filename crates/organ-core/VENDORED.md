# organ-core (vendored)

- Source: `artifacts/rewrite/organ-core-rs/crates/organ-core` (shared Phase 0 organ framework)
- Source commit: `d0470be` (organ-core-rs), copied 2026-12-31
- Files copied: `src/*.rs`, `Cargo.toml`, `LICENSE` (zero third-party dependencies; Rust std only)
- Local changes: 2 clippy-only edits in `src/ledger.rs` (`iter().any(|v| *v == verdict)` -> `contains(&verdict)`) so `cargo clippy --all-targets -- -D warnings` is clean on rustc 1.95; no behavior change. Everything else byte-identical.
