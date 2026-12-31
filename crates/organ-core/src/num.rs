//! Numeric formatting helpers that mirror CPython's float formatting, so engine
//! messages built with `"%.4f" % x` / `round(x, 6)` stay byte-identical.

/// C `printf("%.{digits}f", v)` — what Python's `"%.{digits}f" % v` produces
/// (correct rounding, ties to even, `nan`/`inf`/`-inf` lowercase).
pub fn py_format_fixed(v: f64, digits: usize) -> String {
    if v.is_nan() {
        return "nan".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "inf".to_string() } else { "-inf".to_string() };
    }
    format!("{:.*}", digits, v)
}

/// Python `round(v, digits)` (correct decimal rounding, ties to even) —
/// returns the double nearest to the rounded decimal.
pub fn py_round(v: f64, digits: usize) -> f64 {
    if !v.is_finite() {
        return v;
    }
    format!("{:.*}", digits, v).parse::<f64>().unwrap_or(v)
}

/// speccalc's `_fmt`: `("%.4f" % v).rstrip("0").rstrip(".")`.
pub fn py_strip_fixed4(v: f64) -> String {
    let s = py_format_fixed(v, 4);
    let s = s.trim_end_matches('0');
    let s = s.trim_end_matches('.');
    s.to_string()
}
