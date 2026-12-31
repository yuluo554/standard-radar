//! # organ-core
//!
//! Shared "organ" framework for the yuluo554 deterministic rule engines
//! (speccalc / byteproof / clauseproof / standard-radar / mrqc ...).
//!
//! The framework is deliberately **zero-dependency** so any rewrite can vendor
//! it or depend on it by path without touching the network:
//!
//! * [`json`] — ordered JSON value model, parser with Python-compatible error
//!   messages, and a writer that is byte-identical to
//!   `json.dumps(value, ensure_ascii=False, indent=2)`.
//! * [`exit`] — exit-code contract (0 ok / 1 blocked / 2 input / 3 contract)
//!   and the [`OrganError`] type every layer returns.
//! * [`ledger`] — [`Record`], [`Report`], [`Verdicts`]: "no conclusion without
//!   a basis", stable ids, deterministic ordering, summary + exit code.
//! * [`basis`] — [`Basis`]: clause packs (`code + clause + version`) and rule
//!   packs (`rule_id + rule_version`) loaded from frozen JSON.
//! * [`registry`] — explicit [`Registry`] of [`Pack`]s (no dynamic discovery).
//! * [`io`] — file/stdin JSON reading, atomic UTF-8 writes, Python-style
//!   OSError messages.
//! * [`cli`] — tiny argument tokenizer + `run` entry point that renders errors
//!   exactly like the Python CLIs (`输入不合法：...` / `<ExcName>: ...`).

pub mod basis;
pub mod cli;
pub mod exit;
pub mod io;
pub mod json;
pub mod ledger;
pub mod num;
pub mod registry;

pub use basis::{Basis, Clause, ClauseRef, Rule, RuleRef};
pub use exit::{ErrorStyle, OrganError, EXIT_BLOCKED, EXIT_CONTRACT, EXIT_INPUT, EXIT_OK};
pub use json::JsonValue;
pub use ledger::{Record, Report, Verdicts};
pub use registry::{Pack, Registry};
