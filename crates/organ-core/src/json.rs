//! Deterministic JSON: ordered value model, Python-compatible parser errors,
//! and a byte-exact replica of `json.dumps(value, ensure_ascii=False, indent=2)`.
//!
//! Why a hand-written writer instead of serde_json?
//!
//! * Python keeps dict insertion order and distinguishes `int` from `float`
//!   (`1` prints as `1`, `1.0` prints as `1.0`; engine code that does
//!   `float(x)` turns integers into floats and the output must reflect that);
//! * Python floats print with `repr` (shortest round-trip, scientific notation
//!   only when the decimal exponent is < -4 or > 16);
//! * the writer must never reorder keys or normalise strings.
//!
//! The model mirrors exactly what `json.loads` produces in CPython.

use std::fmt::Write as _;

/// Ordered JSON value. Objects keep insertion order (like a Python dict) and
/// numbers keep the int/float distinction.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    /// Python ints are arbitrary precision; values outside i64 are kept as
    /// their canonical decimal digits.
    BigInt(String),
    Float(f64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    // ------------------------------------------------------------------ builders
    pub fn str<S: Into<String>>(s: S) -> JsonValue {
        JsonValue::Str(s.into())
    }
    pub fn int(i: i64) -> JsonValue {
        JsonValue::Int(i)
    }
    pub fn float(f: f64) -> JsonValue {
        JsonValue::Float(f)
    }
    pub fn obj(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
        JsonValue::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
    }
    pub fn obj_owned(pairs: Vec<(String, JsonValue)>) -> JsonValue {
        JsonValue::Object(pairs)
    }
    pub fn arr(items: Vec<JsonValue>) -> JsonValue {
        JsonValue::Array(items)
    }
    pub fn tuple2<A: Into<JsonValue>, B: Into<JsonValue>>(a: A, b: B) -> JsonValue {
        JsonValue::Array(vec![a.into(), b.into()])
    }

    // ------------------------------------------------------------------ accessors
    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }
    pub fn as_object(&self) -> Option<&[(String, JsonValue)]> {
        match self {
            JsonValue::Object(pairs) => Some(pairs),
            _ => None,
        }
    }
    pub fn as_object_mut(&mut self) -> Option<&mut Vec<(String, JsonValue)>> {
        match self {
            JsonValue::Object(pairs) => Some(pairs),
            _ => None,
        }
    }
    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
    /// Numeric view (Python `int | float`, never bool). Mirrors `isinstance(v, (int, float))`.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            JsonValue::Int(i) => Some(*i as f64),
            JsonValue::BigInt(s) => s.parse::<f64>().ok(),
            JsonValue::Float(f) => Some(*f),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            JsonValue::Int(i) => Some(*i),
            _ => None,
        }
    }
    /// `dict.get(key, None)` for objects, `None` for non-objects.
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn get_idx(&self, idx: usize) -> Option<&JsonValue> {
        match self {
            JsonValue::Array(items) => items.get(idx),
            _ => None,
        }
    }
    /// Python `d[key] = value` on an object: replaces in place (keeping the
    /// original position, like a Python dict) or appends.
    pub fn set(&mut self, key: &str, value: JsonValue) {
        if let JsonValue::Object(pairs) = self {
            if let Some(slot) = pairs.iter_mut().find(|(k, _)| k == key) {
                slot.1 = value;
            } else {
                pairs.push((key.to_string(), value));
            }
        }
    }
    /// Python `d.setdefault`-free variant of `dict.update`: extends with items.
    pub fn extend(&mut self, entries: Vec<(String, JsonValue)>) {
        for (k, v) in entries {
            self.set(&k, v);
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<JsonValue> {
        if let JsonValue::Object(pairs) = self {
            if let Some(pos) = pairs.iter().position(|(k, _)| k == key) {
                return Some(pairs.remove(pos).1);
            }
        }
        None
    }
    pub fn contains_key(&self, key: &str) -> bool {
        self.get(key).is_some()
    }
    /// Python truthiness: `bool(value)`.
    pub fn truthy(&self) -> bool {
        match self {
            JsonValue::Null => false,
            JsonValue::Bool(b) => *b,
            JsonValue::Int(i) => *i != 0,
            JsonValue::BigInt(s) => !s.chars().all(|c| c == '0' || c == '-' || c == '+'),
            JsonValue::Float(f) => *f != 0.0,
            JsonValue::Str(s) => !s.is_empty(),
            JsonValue::Array(items) => !items.is_empty(),
            JsonValue::Object(pairs) => !pairs.is_empty(),
        }
    }
    /// Python `type(value).__name__`.
    pub fn type_name(&self) -> &'static str {
        match self {
            JsonValue::Null => "NoneType",
            JsonValue::Bool(_) => "bool",
            JsonValue::Int(_) | JsonValue::BigInt(_) => "int",
            JsonValue::Float(_) => "float",
            JsonValue::Str(_) => "str",
            JsonValue::Array(_) => "list",
            JsonValue::Object(_) => "dict",
        }
    }

    // ------------------------------------------------------------------ py_repr
    /// Python `repr(value)` — used to mirror error messages such as
    /// `"%s 必须是数值：%r"` in the legacy engines.
    pub fn py_repr(&self) -> String {
        match self {
            JsonValue::Null => "None".to_string(),
            JsonValue::Bool(true) => "True".to_string(),
            JsonValue::Bool(false) => "False".to_string(),
            JsonValue::Int(i) => i.to_string(),
            JsonValue::BigInt(s) => s.clone(),
            JsonValue::Float(f) => py_float_repr(*f),
            JsonValue::Str(s) => py_repr_str(s),
            JsonValue::Array(items) => {
                let mut out = String::from("[");
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&item.py_repr());
                }
                out.push(']');
                out
            }
            JsonValue::Object(pairs) => {
                let mut out = String::from("{");
                for (i, (k, v)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&py_repr_str(k));
                    out.push_str(": ");
                    out.push_str(&v.py_repr());
                }
                out.push('}');
                out
            }
        }
    }

    // ------------------------------------------------------------------ writer
    /// `json.dumps(value, ensure_ascii=False, indent=2)` — no trailing newline.
    pub fn to_python(&self) -> String {
        let mut out = String::new();
        write_python(&mut out, self, 0);
        out
    }
    /// Same, plus the newline `print()` appends on stdout.
    pub fn to_python_line(&self) -> String {
        let mut s = self.to_python();
        s.push('\n');
        s
    }
    /// Appends the pretty Python rendering to `out`.
    pub fn write_python(&self, out: &mut String) {
        write_python(out, self, 0);
    }

    /// `json.dumps(value, ensure_ascii=False, separators=(",", ":"))` — compact.
    pub fn to_python_compact(&self) -> String {
        let mut out = String::new();
        write_compact(&mut out, self);
        out
    }
}

impl From<&str> for JsonValue {
    fn from(s: &str) -> Self {
        JsonValue::Str(s.to_string())
    }
}
impl From<String> for JsonValue {
    fn from(s: String) -> Self {
        JsonValue::Str(s)
    }
}
impl From<bool> for JsonValue {
    fn from(b: bool) -> Self {
        JsonValue::Bool(b)
    }
}
impl From<i64> for JsonValue {
    fn from(i: i64) -> Self {
        JsonValue::Int(i)
    }
}
impl From<usize> for JsonValue {
    fn from(i: usize) -> Self {
        JsonValue::Int(i as i64)
    }
}
impl From<f64> for JsonValue {
    fn from(f: f64) -> Self {
        JsonValue::Float(f)
    }
}

// ---------------------------------------------------------------------------
// Writer
// ---------------------------------------------------------------------------

/// Mirror of CPython's `json.encoder.ESCAPE_DCT` / `encode_basestring`
/// with `ensure_ascii=False`.
pub fn write_py_string(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_indent(out: &mut String, n: usize) {
    for _ in 0..n {
        out.push(' ');
    }
}

fn write_python(out: &mut String, value: &JsonValue, level: usize) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(true) => out.push_str("true"),
        JsonValue::Bool(false) => out.push_str("false"),
        JsonValue::Int(i) => {
            let _ = write!(out, "{}", i);
        }
        JsonValue::BigInt(s) => out.push_str(s),
        JsonValue::Float(f) => out.push_str(&format_float_python(*f)),
        JsonValue::Str(s) => write_py_string(out, s),
        JsonValue::Array(items) => {
            if items.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            let child = level + 1;
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                write_indent(out, (child) * 2);
                write_python(out, item, child);
            }
            out.push('\n');
            write_indent(out, level * 2);
            out.push(']');
        }
        JsonValue::Object(pairs) => {
            if pairs.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            let child = level + 1;
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push_str(",\n");
                }
                write_indent(out, child * 2);
                write_py_string(out, k);
                out.push_str(": ");
                write_python(out, v, child);
            }
            out.push('\n');
            write_indent(out, level * 2);
            out.push('}');
        }
    }
}

fn write_compact(out: &mut String, value: &JsonValue) {
    match value {
        JsonValue::Null => out.push_str("null"),
        JsonValue::Bool(true) => out.push_str("true"),
        JsonValue::Bool(false) => out.push_str("false"),
        JsonValue::Int(i) => {
            let _ = write!(out, "{}", i);
        }
        JsonValue::BigInt(s) => out.push_str(s),
        JsonValue::Float(f) => out.push_str(&format_float_python(*f)),
        JsonValue::Str(s) => write_py_string(out, s),
        JsonValue::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_compact(out, item);
            }
            out.push(']');
        }
        JsonValue::Object(pairs) => {
            out.push('{');
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_py_string(out, k);
                out.push(':');
                write_compact(out, v);
            }
            out.push('}');
        }
    }
}

/// `format(value, "%r")`-equivalent of a Python float, i.e. what
/// `json.dumps` emits for floats: shortest round-trip digits, `.0` for
/// integral values in fixed notation, scientific notation iff the decimal
/// exponent is < -4 or > 16, `NaN`/`Infinity`/`-Infinity` for non-finite.
pub fn format_float_python(f: f64) -> String {
    if f.is_nan() {
        return "NaN".to_string();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    // Step 1: the shortest round-trip digit *count* (Rust's LowerExp is shortest,
    // but on exact decimal ties its last digit follows round-half-up while
    // CPython's dtoa uses round-half-even — so we only take the length here).
    let sci = format!("{:e}", f);
    let (mantissa, _) = sci.split_once('e').expect("LowerExp always contains e");
    let k = mantissa.trim_start_matches('-').chars().filter(|c| *c != '.').count();
    // Step 2: correctly round the exact binary value to k significant digits
    // (Rust's explicit-precision LowerExp rounds ties to even, like dtoa).
    let corrected = format!("{:.*e}", k - 1, f);
    let (mantissa, exp) = corrected.split_once('e').expect("LowerExp always contains e");
    let exp: i32 = exp.parse().expect("LowerExp exponent is an integer");
    let (neg, mantissa) = match mantissa.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, mantissa),
    };
    // digits: remove the decimal point and trailing zeros; decpt = position of
    // the decimal point relative to the start of digits (value = 0.digits * 10^decpt).
    let mut digits = String::with_capacity(mantissa.len());
    for c in mantissa.chars() {
        if c != '.' {
            digits.push(c);
        }
    }
    while digits.len() > 1 && digits.ends_with('0') {
        digits.pop();
    }
    let decpt = exp + 1;
    let nd = digits.len() as i32;
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    if decpt <= -4 || decpt > 16 {
        // scientific: d[.ddd]e±NN (exponent always signed, at least 2 digits)
        out.push(digits.as_bytes()[0] as char);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        if exp >= 0 {
            out.push('+');
        } else {
            out.push('-');
        }
        let abs = exp.unsigned_abs();
        if abs < 10 {
            out.push('0');
        }
        let _ = write!(out, "{}", abs);
    } else if decpt <= 0 {
        out.push_str("0.");
        for _ in 0..(-decpt) {
            out.push('0');
        }
        out.push_str(&digits);
    } else if decpt >= nd {
        out.push_str(&digits);
        for _ in 0..(decpt - nd) {
            out.push('0');
        }
        out.push_str(".0");
    } else {
        out.push_str(&digits[..decpt as usize]);
        out.push('.');
        out.push_str(&digits[decpt as usize..]);
    }
    out
}

/// Python `repr(float)`: same as the JSON form except lowercase `nan`,
/// `inf`, `-inf`.
pub fn py_float_repr(f: f64) -> String {
    if f.is_nan() {
        "nan".to_string()
    } else if f.is_infinite() {
        if f > 0.0 { "inf".to_string() } else { "-inf".to_string() }
    } else {
        format_float_python(f)
    }
}

/// Python `repr(str)`.
pub fn py_repr_str(s: &str) -> String {
    let has_single = s.contains('\'');
    let has_double = s.contains('"');
    let quote = if has_single && !has_double { '"' } else { '\'' };
    let mut out = String::with_capacity(s.len() + 2);
    out.push(quote);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\x{:02x}", c as u32);
            }
            c if c.is_control() => {
                let cp = c as u32;
                if cp <= 0xffff {
                    let _ = write!(out, "\\u{:04x}", cp);
                } else {
                    let _ = write!(out, "\\U{:08x}", cp);
                }
            }
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// Python `str(value)` for JSON values (the legacy engines call `str(x)` in
/// several validation paths, e.g. `str(block.get("status") or "")`).
pub fn py_str(v: &JsonValue) -> String {
    match v {
        JsonValue::Str(s) => s.clone(),
        JsonValue::Null => "None".to_string(),
        JsonValue::Bool(true) => "True".to_string(),
        JsonValue::Bool(false) => "False".to_string(),
        JsonValue::Int(i) => i.to_string(),
        JsonValue::BigInt(s) => s.clone(),
        JsonValue::Float(f) => py_float_repr(*f),
        other => other.py_repr(),
    }
}

// ---------------------------------------------------------------------------
// Parser — mirrors CPython's json module (message text, position, semantics).
// ---------------------------------------------------------------------------

/// A JSON decode failure; `Display` yields exactly what `str(JSONDecodeError)`
/// yields in Python (`"Expecting value: line 1 column 1 (char 0)"`).
#[derive(Debug, Clone, PartialEq)]
pub struct JsonError {
    pub msg: &'static str,
    /// Character (code point) offset, like Python's `e.pos`.
    pub pos: usize,
    pub lineno: usize,
    pub colno: usize,
}

impl std::fmt::Display for JsonError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: line {} column {} (char {})", self.msg, self.lineno, self.colno, self.pos)
    }
}
impl std::error::Error for JsonError {}

const WHITESPACE: &[u8] = b" \t\n\r";

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    /// byte offset -> char offset lazily computed on error
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Parser<'a> {
        Parser { text, bytes: text.as_bytes(), depth: 0 }
    }

    fn err(&self, msg: &'static str, byte_pos: usize) -> JsonError {
        let limit = byte_pos.min(self.bytes.len());
        // Convert the byte offset to a code-point offset and derive line/column
        // exactly like Python's JSONDecodeError (1-based line and column).
        let mut pos = 0usize;
        let mut lineno = 1usize;
        let mut line_start = 0usize;
        for (b, ch) in self.text.char_indices() {
            if b >= limit {
                break;
            }
            pos += 1;
            if ch == '\n' {
                lineno += 1;
                line_start = pos;
            }
        }
        let colno = pos - line_start + 1;
        JsonError { msg, pos, lineno, colno }
    }

    fn skip_ws(&self, mut i: usize) -> usize {
        while i < self.bytes.len() && WHITESPACE.contains(&self.bytes[i]) {
            i += 1;
        }
        i
    }

    fn peek(&self, i: usize) -> Option<u8> {
        self.bytes.get(i).copied()
    }

    fn parse_value(&mut self, i: usize) -> Result<(JsonValue, usize), JsonError> {
        let i = self.skip_ws(i);
        match self.peek(i) {
            Some(b'"') => {
                let (s, end) = self.scan_string(i + 1)?;
                Ok((JsonValue::Str(s), end))
            }
            Some(b'{') => self.parse_object(i + 1),
            Some(b'[') => self.parse_array(i + 1),
            Some(b'n') if self.bytes[i..].starts_with(b"null") => Ok((JsonValue::Null, i + 4)),
            Some(b't') if self.bytes[i..].starts_with(b"true") => Ok((JsonValue::Bool(true), i + 4)),
            Some(b'f') if self.bytes[i..].starts_with(b"false") => Ok((JsonValue::Bool(false), i + 5)),
            Some(b) if b == b'-' || b.is_ascii_digit() => self.scan_number(i),
            _ => Err(self.err("Expecting value", i)),
        }
    }

    fn parse_object(&mut self, mut end: usize) -> Result<(JsonValue, usize), JsonError> {
        self.depth += 1;
        if self.depth > 512 {
            return Err(self.err("maximum recursion depth exceeded", end));
        }
        let mut pairs: Vec<(String, JsonValue)> = Vec::new();
        // Mirror CPython JSONObject.__new__
        let mut nextchar = end < self.bytes.len() && self.bytes[end] == b'"';
        if !nextchar {
            end = self.skip_ws(end);
            match self.peek(end) {
                Some(b'}') => {
                    self.depth -= 1;
                    return Ok((JsonValue::Object(pairs), end + 1));
                }
                Some(b'"') => nextchar = true,
                _ => return Err(self.err("Expecting property name enclosed in double quotes", end)),
            }
        }
        let _ = nextchar;
        end += 1; // skip the opening quote
        loop {
            let (key, after_key) = self.scan_string(end)?;
            end = self.skip_ws(after_key);
            if self.peek(end) != Some(b':') {
                return Err(self.err("Expecting ':' delimiter", end));
            }
            end = self.skip_ws(end + 1);
            let (value, after_value) = self.parse_value(end)?;
            // dict semantics: duplicate key replaces the value but keeps the
            // original insertion position (like Python dict).
            if let Some(slot) = pairs.iter_mut().find(|(k, _)| *k == key) {
                slot.1 = value;
            } else {
                pairs.push((key, value));
            }
            // CPython skips whitespace before looking at the next delimiter
            end = self.skip_ws(after_value);
            let ch = self.peek(end);
            end += 1;
            match ch {
                Some(b'}') => {
                    self.depth -= 1;
                    return Ok((JsonValue::Object(pairs), end));
                }
                Some(b',') => {
                    let comma_pos = end - 1;
                    end = self.skip_ws(end);
                    if self.peek(end) == Some(b'}') {
                        // CPython 3.13+ wording for a trailing comma
                        return Err(self.err("Illegal trailing comma before end of object", comma_pos));
                    }
                    if self.peek(end) != Some(b'"') {
                        return Err(self.err(
                            "Expecting property name enclosed in double quotes",
                            end,
                        ));
                    }
                    end += 1;
                }
                _ => {
                    return Err(self.err("Expecting ',' delimiter", end - 1));
                }
            }
        }
    }

    fn parse_array(&mut self, mut end: usize) -> Result<(JsonValue, usize), JsonError> {
        self.depth += 1;
        if self.depth > 512 {
            return Err(self.err("maximum recursion depth exceeded", end));
        }
        let mut items: Vec<JsonValue> = Vec::new();
        let mut nextchar = self.peek(end);
        if nextchar == Some(b' ') || nextchar == Some(b'\t') || nextchar == Some(b'\n') || nextchar == Some(b'\r') {
            end = self.skip_ws(end);
            nextchar = self.peek(end);
        }
        if nextchar == Some(b']') {
            self.depth -= 1;
            return Ok((JsonValue::Array(items), end + 1));
        }
        loop {
            let (value, after) = self.parse_value(end)?;
            items.push(value);
            end = self.skip_ws(after);
            let ch = self.peek(end);
            end += 1;
            match ch {
                Some(b']') => {
                    self.depth -= 1;
                    return Ok((JsonValue::Array(items), end));
                }
                Some(b',') => {
                    let comma_pos = end - 1;
                    end = self.skip_ws(end);
                    if self.peek(end) == Some(b']') {
                        return Err(self.err("Illegal trailing comma before end of array", comma_pos));
                    }
                }
                _ => return Err(self.err("Expecting ',' delimiter", end - 1)),
            }
        }
    }

    /// Scans a number starting at `i`; mirrors `_NUMBER_RE` =
    /// `(-?(?:0|[1-9]\d*))(\.\d+)?([eE][-+]?\d+)?`.
    fn scan_number(&mut self, i: usize) -> Result<(JsonValue, usize), JsonError> {
        let b = self.bytes;
        let mut j = i;
        if j < b.len() && b[j] == b'-' {
            j += 1;
        }
        // integer part
        match b.get(j) {
            Some(b'0') => j += 1,
            Some(c) if c.is_ascii_digit() => {
                j += 1;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
            }
            _ => return Err(self.err("Expecting value", i)),
        }
        let int_end = j;
        let mut is_float = false;
        // fraction
        if b.get(j) == Some(&b'.') && b.get(j + 1).map(|c| c.is_ascii_digit()).unwrap_or(false) {
            j += 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            is_float = true;
        }
        // exponent
        if matches!(b.get(j), Some(b'e') | Some(b'E')) {
            let mut k = j + 1;
            if matches!(b.get(k), Some(b'+') | Some(b'-')) {
                k += 1;
            }
            if b.get(k).map(|c| c.is_ascii_digit()).unwrap_or(false) {
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                j = k;
                is_float = true;
            }
        }
        let token = &self.text[i..j];
        if is_float {
            let f: f64 = token.parse().unwrap_or(f64::NAN);
            Ok((JsonValue::Float(f), j))
        } else {
            match token.parse::<i64>() {
                Ok(v) => Ok((JsonValue::Int(v), j)),
                Err(_) => {
                    let _ = int_end;
                    Ok((JsonValue::BigInt(token.to_string()), j))
                }
            }
        }
    }

    /// Scans a string whose opening quote was at `end - 1`.
    fn scan_string(&mut self, mut end: usize) -> Result<(String, usize), JsonError> {
        let b = self.bytes;
        let begin = end - 1;
        let mut out = String::new();
        loop {
            // fast path: copy a run of plain characters
            let run_start = end;
            while end < b.len() {
                let c = b[end];
                if c == b'"' || c == b'\\' || c < 0x20 {
                    break;
                }
                end += 1;
            }
            if end > run_start {
                out.push_str(&self.text[run_start..end]);
            }
            match b.get(end) {
                None => return Err(self.err("Unterminated string starting at", begin)),
                Some(b'"') => return Ok((out, end + 1)),
                Some(b'\\') => {
                    end += 1;
                    let esc = match b.get(end) {
                        None => return Err(self.err("Unterminated string starting at", begin)),
                        Some(&c) => c as char,
                    };
                    if esc != 'u' {
                        let mapped = match esc {
                            '"' => '"',
                            '\\' => '\\',
                            '/' => '/',
                            'b' => '\u{08}',
                            'f' => '\u{0c}',
                            'n' => '\n',
                            'r' => '\r',
                            't' => '\t',
                            _ => return Err(self.err("Invalid \\escape", end - 1)),
                        };
                        out.push(mapped);
                        end += 1;
                    } else {
                        // \uXXXX
                        let hex = |byte_off: usize| -> Option<u32> {
                            let ch = *b.get(byte_off)? as char;
                            ch.to_digit(16)
                        };
                        let mut cp: u32 = 0;
                        let mut ok = true;
                        for k in 0..4 {
                            match hex(end + 1 + k) {
                                Some(d) => cp = (cp << 4) | d,
                                None => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        if !ok {
                            // Python points at the 'u' of the broken \uXXXX escape
                            return Err(self.err("Invalid \\uXXXX escape", end));
                        }
                        end += 5; // now points past the 4 hex digits
                        if (0xD800..0xDC00).contains(&cp) {
                            // high surrogate: expect a following \uXXXX low surrogate
                            if b.get(end) == Some(&b'\\') && b.get(end + 1) == Some(&b'u') {
                                let mut lo: u32 = 0;
                                let mut ok2 = true;
                                for k in 0..4 {
                                    match hex(end + 2 + k) {
                                        Some(d) => lo = (lo << 4) | d,
                                        None => {
                                            ok2 = false;
                                            break;
                                        }
                                    }
                                }
                                if ok2 && (0xDC00..0xE000).contains(&lo) {
                                    end += 6;
                                    let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(c).unwrap_or('\u{FFFD}'));
                                    continue;
                                }
                            }
                            // lone surrogate: Python keeps it in the str; we cannot
                            // represent it, so use U+FFFD (documented deviation).
                            out.push('\u{FFFD}');
                        } else if (0xDC00..0xE000).contains(&cp) {
                            out.push('\u{FFFD}');
                        } else {
                            out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                        }
                    }
                }
                Some(&c) if c < 0x20 => {
                    return Err(self.err("Invalid control character at", end));
                }
                _ => unreachable!(),
            }
        }
    }
}

/// `json.loads(text)`. Errors render exactly like Python's `JSONDecodeError`.
pub fn parse(text: &str) -> Result<JsonValue, JsonError> {
    let mut p = Parser::new(text);
    let start = p.skip_ws(0);
    let (value, end) = p.parse_value(start)?;
    let end2 = p.skip_ws(end);
    if end2 != p.bytes.len() {
        return Err(p.err("Extra data", end2));
    }
    Ok(value)
}

/// Result type alias for JSON operations inside engines.
pub type JsonResult<T> = Result<T, JsonError>;
