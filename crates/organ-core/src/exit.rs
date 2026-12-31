//! Exit-code contract and the single error type used across the framework.
//!
//! All organ products share one contract (identical to the legacy Python CLIs):
//!
//! | code | meaning                                                      |
//! |------|--------------------------------------------------------------|
//! | 0    | ran, nothing blocking                                        |
//! | 1    | ran, at least one blocking verdict                           |
//! | 2    | input invalid (bad JSON, missing field, bad value, IO error) |
//! | 3    | contract breach (no basis, missing clause/rule, bad verdict) |
//!
//! The legacy CLIs print input errors as `输入不合法：<str(exc)>` and contract
//! errors as `<ExcClassName>: <str(exc)>`; [`OrganError::render`] reproduces
//! both so that stderr is byte-comparable between Python and Rust.

use crate::json::JsonError;

pub const EXIT_OK: i32 = 0;
pub const EXIT_BLOCKED: i32 = 1;
pub const EXIT_INPUT: i32 = 2;
pub const EXIT_CONTRACT: i32 = 3;

/// A failed run: exit code + Python exception class name + message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrganError {
    pub code: i32,
    /// Python exception class name (`ValueError`, `ContractError`, ...) — only
    /// printed for contract errors (exit 3), exactly like the legacy CLI.
    pub name: String,
    pub message: String,
}

impl OrganError {
    pub fn new(code: i32, name: &str, message: impl Into<String>) -> OrganError {
        OrganError { code, name: name.to_string(), message: message.into() }
    }
    /// Exit 2: input invalid; `name` is the Python class the legacy code raised.
    pub fn input(name: &str, message: impl Into<String>) -> OrganError {
        OrganError::new(EXIT_INPUT, name, message)
    }
    /// Exit 3: contract breach.
    pub fn contract(name: &str, message: impl Into<String>) -> OrganError {
        OrganError::new(EXIT_CONTRACT, name, message)
    }
    pub fn value_error(message: impl Into<String>) -> OrganError {
        OrganError::input("ValueError", message)
    }
    pub fn os_error(message: impl Into<String>) -> OrganError {
        OrganError::input("OSError", message)
    }
    pub fn json_error(err: &JsonError) -> OrganError {
        OrganError::input("JSONDecodeError", err.to_string())
    }
    pub fn contract_error(message: impl Into<String>) -> OrganError {
        OrganError::contract("ContractError", message)
    }
    pub fn clause_missing(message: impl Into<String>) -> OrganError {
        OrganError::contract("ClauseMissing", message)
    }
    pub fn rule_missing(message: impl Into<String>) -> OrganError {
        OrganError::contract("RuleMissing", message)
    }
    pub fn pack_missing(message: impl Into<String>) -> OrganError {
        OrganError::contract("PackMissing", message)
    }
    pub fn exit_code(&self) -> i32 {
        self.code
    }
    pub fn is_contract(&self) -> bool {
        self.code == EXIT_CONTRACT
    }
    /// The stderr line (without trailing newline) the legacy CLI would print.
    pub fn render(&self, style: &ErrorStyle) -> String {
        if self.code == EXIT_INPUT {
            format!("{}{}", style.input_prefix, self.message)
        } else {
            format!("{}: {}", self.name, self.message)
        }
    }
}

/// How errors are rendered on stderr. Every current product uses
/// `输入不合法：` for exit-2 errors and `<Name>: ` for exit-3 errors.
#[derive(Debug, Clone, Copy)]
pub struct ErrorStyle {
    pub input_prefix: &'static str,
}

impl ErrorStyle {
    pub const fn new(input_prefix: &'static str) -> ErrorStyle {
        ErrorStyle { input_prefix }
    }
    pub const fn standard() -> ErrorStyle {
        ErrorStyle { input_prefix: "输入不合法：" }
    }
}

impl Default for ErrorStyle {
    fn default() -> Self {
        ErrorStyle::standard()
    }
}
