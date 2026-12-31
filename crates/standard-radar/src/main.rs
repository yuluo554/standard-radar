//! standard-radar binary entry: run the CLI, translate newlines like Python text mode.

use organ_core::cli::crlf_translate;
use std::io::Write;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let outcome = standard_radar::execute(&argv);
    let stdout = crlf_translate(&outcome.stdout);
    let stderr = crlf_translate(&outcome.stderr);
    let mut so = std::io::stdout();
    let _ = so.write_all(&stdout);
    let _ = so.flush();
    let mut se = std::io::stderr();
    let _ = se.write_all(&stderr);
    let _ = se.flush();
    std::process::exit(outcome.code);
}
