//! Tiny CLI helpers: an argv tokenizer with argparse-like option syntax and a
//! `run` wrapper that turns [`OrganError`] into the legacy stderr line + exit
//! code.
//!
//! Scope: this is a *skeleton*, not a full argparse clone. It accepts
//! `--opt value`, `--opt=value` and boolean `--flag` anywhere on the line,
//! plus positionals. `--help` usage text is product-specific and is not
//! byte-compared against argparse (see docs/how-to-adopt.md).

use crate::exit::{ErrorStyle, OrganError, EXIT_INPUT};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Default)]
pub struct ParsedArgs {
    pub positional: Vec<String>,
    pub flags: BTreeSet<String>,
    pub values: Vec<(String, String)>,
}

impl ParsedArgs {
    /// Tokenize `argv` (without the program name).
    ///
    /// * `value_opts`: options taking exactly one value (`--input`, `--basis`)
    /// * `flag_opts`: boolean flags (`--json`)
    pub fn parse(
        argv: &[String],
        value_opts: &[&str],
        flag_opts: &[&str],
    ) -> Result<ParsedArgs, OrganError> {
        let mut out = ParsedArgs::default();
        let mut i = 0;
        while i < argv.len() {
            let tok = &argv[i];
            if let Some(rest) = tok.strip_prefix("--") {
                let (name, inline) = match rest.split_once('=') {
                    Some((n, v)) => (format!("--{}", n), Some(v.to_string())),
                    None => (format!("--{}", rest), None),
                };
                if value_opts.contains(&name.as_str()) {
                    let value = match inline {
                        Some(v) => v,
                        None => {
                            i += 1;
                            match argv.get(i) {
                                Some(v) => v.clone(),
                                None => {
                                    return Err(OrganError::input(
                                        "ArgumentError",
                                        format!("argument {}: expected one argument", name),
                                    ))
                                }
                            }
                        }
                    };
                    out.values.push((name, value));
                } else if flag_opts.contains(&name.as_str()) {
                    if inline.is_some() {
                        return Err(OrganError::input(
                            "ArgumentError",
                            format!("argument {}: ignored explicit argument", name),
                        ));
                    }
                    out.flags.insert(name);
                } else if name == "--help" {
                    return Err(OrganError::input("HelpRequested", "help"));
                } else {
                    return Err(OrganError::input(
                        "ArgumentError",
                        format!("unrecognized arguments: {}", tok),
                    ));
                }
            } else if tok == "-h" {
                return Err(OrganError::input("HelpRequested", "help"));
            } else {
                out.positional.push(tok.clone());
            }
            i += 1;
        }
        Ok(out)
    }

    pub fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    pub fn value(&self, name: &str) -> Option<&str> {
        self.values.iter().rev().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    /// Like argparse `required=True`: text for the process exit-2 path.
    pub fn required(&self, name: &str) -> Result<&str, OrganError> {
        self.value(name)
            .ok_or_else(|| OrganError::input("ArgumentError", format!("the following arguments are required: {}", name)))
    }

    pub fn positional(&self, idx: usize) -> Option<&str> {
        self.positional.get(idx).map(|s| s.as_str())
    }
}

/// Python prints stdout/stderr in text mode, so on Windows every `\n` becomes
/// `\r\n`. Products must apply the same translation to match the legacy bytes.
pub fn crlf_translate(bytes: &[u8]) -> Vec<u8> {
    if !cfg!(windows) {
        return bytes.to_vec();
    }
    let mut out = Vec::with_capacity(bytes.len() + bytes.len() / 16);
    for &b in bytes {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

/// `\n` -> `\r\n` on Windows (Python text-mode stdout/stderr), unchanged elsewhere.
pub fn crlf_translate_str(text: &str) -> String {
    if !cfg!(windows) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if c == '\n' {
            out.push('\r');
        }
        out.push(c);
    }
    out
}

/// Runs `f`; on success returns its exit code, on [`OrganError`] prints the
/// legacy stderr line and returns the contract exit code.
pub fn run<F>(style: ErrorStyle, f: F) -> i32
where
    F: FnOnce() -> Result<i32, OrganError>,
{
    match f() {
        Ok(code) => code,
        Err(err) => {
            let mut line = err.render(&style);
            line.push('\n');
            eprint!("{}", crlf_translate_str(&line));
            if err.name == "HelpRequested" {
                EXIT_INPUT
            } else {
                err.exit_code()
            }
        }
    }
}

/// Convenience wrapper: passes `argv[1..]` (the arguments after the program
/// name) to `f`.
pub fn run_with_argv<F>(style: ErrorStyle, f: F) -> i32
where
    F: FnOnce(&[String]) -> Result<i32, OrganError>,
{
    let argv: Vec<String> = std::env::args().skip(1).collect();
    run(style, || f(&argv))
}
