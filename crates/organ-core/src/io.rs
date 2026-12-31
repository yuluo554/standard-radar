//! File / stdio boundary: JSON reading, atomic UTF-8 writes, and Python-shaped
//! error messages (`[Errno 2] No such file or directory: 'x.json'`).

use crate::basis::Basis;
use crate::exit::OrganError;
use crate::json::{self, JsonValue};
use std::io::Read;
use std::path::Path;

/// Python `repr(str)` for file names in OSError messages.
fn quoted(path: &str) -> String {
    json::py_repr_str(path)
}

/// Map a std::io error on `path` to the text CPython would put in `str(exc)`.
pub fn py_os_error(path: &str, err: &std::io::Error) -> OrganError {
    use std::io::ErrorKind::*;
    let msg = match err.kind() {
        NotFound => format!("[Errno 2] No such file or directory: {}", quoted(path)),
        PermissionDenied => format!("[Errno 13] Permission denied: {}", quoted(path)),
        _ => {
            let code = err.raw_os_error().unwrap_or(0);
            format!("[Errno {}] {}: {}", code, err, quoted(path))
        }
    };
    OrganError::os_error(msg)
}

/// Decode UTF-8 like Python's strict utf-8 codec, with the same error text.
pub fn decode_utf8(bytes: &[u8]) -> Result<String, OrganError> {
    match std::str::from_utf8(bytes) {
        Ok(s) => Ok(s.to_string()),
        Err(e) => {
            let pos = e.valid_up_to();
            let bad = bytes.get(pos).copied().unwrap_or(0);
            let reason = match e.error_len() {
                None => "unexpected end of data",
                Some(_) => {
                    if bad < 0x80 || (0x80..0xC2).contains(&bad) || bad >= 0xF5 {
                        "invalid start byte"
                    } else {
                        "invalid continuation byte"
                    }
                }
            };
            Err(OrganError::input(
                "UnicodeDecodeError",
                format!(
                    "'utf-8' codec can't decode byte 0x{:02x} in position {}: {}",
                    bad, pos, reason
                ),
            ))
        }
    }
}

/// `files.read_text`: `-` reads stdin, anything else a UTF-8 file.
pub fn read_text(source: &str) -> Result<String, OrganError> {
    if source == "-" {
        let mut buf = Vec::new();
        std::io::stdin()
            .read_to_end(&mut buf)
            .map_err(|e| py_os_error("<stdin>", &e))?;
        decode_utf8(&buf)
    } else {
        let bytes = std::fs::read(source).map_err(|e| py_os_error(source, &e))?;
        decode_utf8(&bytes)
    }
}

/// `files.read_json`. Parse failures become exit-2 `JSONDecodeError` text.
pub fn read_json(source: &str) -> Result<JsonValue, OrganError> {
    let text = read_text(source)?;
    json::parse(&text).map_err(|e| OrganError::json_error(&e))
}

/// `files.read_json_object`: top-level value must be an object.
pub fn read_json_object(source: &str) -> Result<JsonValue, OrganError> {
    let data = read_json(source)?;
    if data.as_object().is_none() {
        return Err(OrganError::value_error("输入必须是 JSON 对象"));
    }
    Ok(data)
}

/// `files.load_basis`: clause-pack shaped basis (speccalc / clauseproof).
pub fn load_basis(path: &str) -> Result<Basis, OrganError> {
    let data = read_json_object(path)?;
    Basis::from_clauses_json(&data)
}

/// Rule-pack shaped basis (byteproof).
pub fn load_rule_basis(path: &str) -> Result<Basis, OrganError> {
    let data = read_json_object(path)?;
    Basis::from_rules_json(&data)
}

/// `files.json_text`: pretty JSON + trailing newline.
pub fn json_text(payload: &JsonValue) -> String {
    payload.to_python_line()
}

/// `files.write_text_atomic`: write `.tmp-<name>` next to the target, then rename.
pub fn write_text_atomic(path: &Path, text: &str) -> Result<(), OrganError> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("out");
    let tmp = parent.join(format!(".tmp-{}", name));
    let label = tmp.to_string_lossy().to_string();
    std::fs::write(&tmp, text.as_bytes()).map_err(|e| py_os_error(&label, &e))?;
    let target = path.to_string_lossy().to_string();
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(py_os_error(&target, &e));
    }
    Ok(())
}

/// `files.write_json_atomic`.
pub fn write_json_atomic(path: &Path, payload: &JsonValue) -> Result<(), OrganError> {
    write_text_atomic(path, &json_text(payload))
}

/// `subject_label`: `-` -> `<stdin>`, else the base name (both separators).
pub fn subject_label(source: &str) -> String {
    if source == "-" {
        return "<stdin>".to_string();
    }
    let trimmed = source.trim_end_matches(['/', '\\']);
    let base = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed);
    if base.is_empty() {
        source.to_string()
    } else {
        base.to_string()
    }
}
