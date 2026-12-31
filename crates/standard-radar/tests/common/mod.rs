#![allow(dead_code)]
//! Shared helpers for integration tests.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Unique temp directory per call (cleaned if it already existed).
pub fn temp_dir(tag: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sr-test-{}-{}-{}", tag, std::process::id(), n));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Repository data/ directory (tests run with cwd = crate root).
pub fn repo_data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("data")
}

/// Invoke the CLI in-process with string args.
pub fn run_cli(args: &[&str]) -> standard_radar::Outcome {
    let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    standard_radar::cli::execute(&owned)
}

pub fn stdout_str(o: &standard_radar::Outcome) -> String {
    String::from_utf8_lossy(&o.stdout).to_string()
}

pub fn stderr_str(o: &standard_radar::Outcome) -> String {
    String::from_utf8_lossy(&o.stderr).to_string()
}

/// Copy a directory tree (files only, recursive).
pub fn copy_tree(src: &std::path::Path, dst: &std::path::Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let p = entry.path();
        let target = dst.join(entry.file_name());
        if p.is_dir() {
            copy_tree(&p, &target);
        } else {
            std::fs::copy(&p, &target).unwrap();
        }
    }
}

/// Tiny deterministic LCG for generated-test entries.
pub struct Lcg(pub u64);
impl Lcg {
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 = (self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407))
            & 0x7fff_ffff_ffff_ffff;
        (self.0 >> 16) % n
    }
}
