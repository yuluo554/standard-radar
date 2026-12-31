//! standard-radar (Rust rewrite): 标准变更雷达 — GB/HB 标准快照 diff 变更检测与中文日报.
//!
//! Single binary + library. The core is pure offline (zero third-party crates):
//! it reuses the vendored `organ-core` JSON model/writer, exit-code contract,
//! IO helpers and CLI helpers. Network fetch lives behind the optional `fetch`
//! feature (`ureq` + rustls).

pub mod adapters;
pub mod benchmark;
pub mod cli;
pub mod date;
pub mod diffing;
pub mod models;
pub mod paths;
pub mod pyfmt;
pub mod report;
pub mod sha256;
pub mod snapshot;
pub mod states;
pub mod stdno;
pub mod subscribe;
pub mod tools;

#[cfg(feature = "fetch")]
pub mod net;

/// Version of the Rust implementation (single source: CARGO_PKG_VERSION).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Everything an invocation produced (before OS newline translation).
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Outcome {
    pub fn ok(stdout: String) -> Outcome {
        Outcome {
            code: 0,
            stdout: stdout.into_bytes(),
            stderr: Vec::new(),
        }
    }
}

/// Run the CLI with `argv` (arguments after the program name), returning raw
/// buffers with `\n` newlines (no CRLF translation yet).
pub fn execute(argv: &[String]) -> Outcome {
    cli::execute(argv)
}

/// In-process entry used by the bench driver: run `argv`, discard stderr and
/// append stdout bytes to `sink`. Returns the exit code.
pub fn run(argv: &[String], sink: &mut Vec<u8>) -> i32 {
    let out = cli::execute(argv);
    sink.extend_from_slice(&out.stdout);
    out.code
}
