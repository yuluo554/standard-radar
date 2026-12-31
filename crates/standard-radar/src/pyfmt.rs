//! Python-compatible formatting/printing helpers (JSON default separators, padding, HTML escape).

use organ_core::json::JsonValue;

/// `json.dumps(v, ensure_ascii=False)` — default separators (", ", ": "), no indent.
pub fn dumps_default(v: &JsonValue) -> String {
    let mut s = String::new();
    write_default(&mut s, v);
    s
}

fn write_default(out: &mut String, v: &JsonValue) {
    match v {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonValue::Int(i) => out.push_str(&i.to_string()),
        JsonValue::BigInt(s) => out.push_str(s),
        JsonValue::Float(f) => out.push_str(&organ_core::json::format_float_python(*f)),
        JsonValue::Str(s) => organ_core::json::write_py_string(out, s),
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_default(out, item);
            }
            out.push(']');
        }
        JsonValue::Object(pairs) => {
            out.push('{');
            for (i, (k, val)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                organ_core::json::write_py_string(out, k);
                out.push_str(": ");
                write_default(out, val);
            }
            out.push('}');
        }
    }
}

/// Python `"%-Ns" % text` (width counted in code points).
pub fn pad_right(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n >= width {
        text.to_string()
    } else {
        format!("{}{}", text, " ".repeat(width - n))
    }
}

/// Python `"%Ns" % text` (width counted in code points).
pub fn pad_left(text: &str, width: usize) -> String {
    let n = text.chars().count();
    if n >= width {
        text.to_string()
    } else {
        format!("{}{}", " ".repeat(width - n), text)
    }
}

/// Python `html.escape(text, quote=True)`.
pub fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(c),
        }
    }
    out
}

/// Python `str.isspace()`-ish test used by strip helpers.
pub fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

pub fn py_strip(text: &str) -> &str {
    text.trim_matches(is_py_space)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleError(pub String);
