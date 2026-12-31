//! 标准号解析与版本归并（stdno）。

use crate::models::PENDING;
use crate::pyfmt::{is_py_space, py_strip};
use std::collections::BTreeMap;

const DASHES: [char; 8] = [
    '\u{2010}', '\u{2011}', '\u{2012}', '\u{2013}', '\u{2014}', '\u{2015}', '\u{2212}', '\u{ff0d}',
];

#[derive(Debug, Clone, PartialEq)]
pub struct ParsedStdno {
    pub raw: String,
    pub ok: bool,
    pub code: Option<String>,
    pub ordinal: Option<String>,
    pub year: Option<i64>,
    pub norm_key: Option<String>,
}

impl ParsedStdno {
    /// 输出侧标签；解析失败 = pending。
    pub fn label(&self) -> String {
        if self.ok {
            self.raw.clone()
        } else {
            PENDING.to_string()
        }
    }
}

/// 写法归一（键级）：去空白 → 全角/变体连接号转半角 → 去斜杠 → 大写。
pub fn normalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if !is_py_space(c) {
            out.push(c);
        }
    }
    let mut dashed = String::with_capacity(out.len());
    for c in out.chars() {
        if DASHES.contains(&c) {
            dashed.push('-');
        } else {
            dashed.push(c);
        }
    }
    dashed.replace('/', "").to_uppercase()
}

fn is_dash(c: char) -> bool {
    c == '-' || DASHES.contains(&c)
}

fn is_ws_or_nbsp(c: char) -> bool {
    is_py_space(c) || c == '\u{a0}'
}

/// 标准号原文 → ParsedStdno（纯函数；解析失败 ok=False 原样保留）。
pub fn parse_stdno(raw: &str) -> ParsedStdno {
    let fail = || ParsedStdno {
        raw: raw.to_string(),
        ok: false,
        code: None,
        ordinal: None,
        year: None,
        norm_key: None,
    };
    let text = py_strip(raw);
    let b: Vec<char> = text.chars().collect();
    let n = b.len();
    let mut i = 0usize;
    let cstart = i;
    while i < n && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == cstart {
        return fail();
    }
    while i < n && b[i] == '/' {
        let mut j = i + 1;
        let s2 = j;
        while j < n && b[j].is_ascii_alphabetic() {
            j += 1;
        }
        if j == s2 {
            break;
        }
        i = j;
    }
    let code: String = b[cstart..i].iter().collect::<String>().to_uppercase();
    while i < n && is_ws_or_nbsp(b[i]) {
        i += 1;
    }
    let ostart = i;
    while i < n && b[i].is_ascii_digit() {
        i += 1;
    }
    if i == ostart {
        return fail();
    }
    if i < n && b[i] == '.' {
        let mut j = i + 1;
        let s2 = j;
        while j < n && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > s2 {
            i = j;
        }
    }
    let ordinal: String = b[ostart..i].iter().collect();
    while i < n && is_ws_or_nbsp(b[i]) {
        i += 1;
    }
    if i >= n || !is_dash(b[i]) {
        return fail();
    }
    i += 1;
    while i < n && is_ws_or_nbsp(b[i]) {
        i += 1;
    }
    if n - i != 4 || !b[i..n].iter().all(|c| c.is_ascii_digit()) {
        return fail();
    }
    let year: i64 = match b[i..n].iter().collect::<String>().parse() {
        Ok(y) => y,
        Err(_) => return fail(),
    };
    let norm_key = normalize(text);
    ParsedStdno {
        raw: raw.to_string(),
        ok: true,
        code: Some(code),
        ordinal: Some(ordinal),
        year: Some(year),
        norm_key: Some(norm_key),
    }
}

/// 批量解析（保持输入顺序）。
pub fn parse_all(raws: &[String]) -> Vec<ParsedStdno> {
    raws.iter().map(|r| parse_stdno(r)).collect()
}

/// 同前缀标准号集合 → 归一化家族键 → 旧→新版本序列（年份升序，去重到每年份首个原文）。
pub fn version_series(raws: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut families: BTreeMap<String, Vec<ParsedStdno>> = BTreeMap::new();
    for parsed in parse_all(raws) {
        if !parsed.ok {
            continue;
        }
        let key = parsed.norm_key.clone().unwrap_or_default();
        let family_key = match key.rsplit_once('-') {
            Some((head, _)) => head.to_string(),
            None => key.clone(),
        };
        families.entry(family_key).or_default().push(parsed);
    }
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (family_key, mut members) in families {
        members.sort_by(|a, b| {
            (a.year.unwrap_or(0), a.raw.as_str()).cmp(&(b.year.unwrap_or(0), b.raw.as_str()))
        });
        let mut ordered: Vec<String> = Vec::new();
        let mut seen_years: Vec<i64> = Vec::new();
        for p in members {
            let y = p.year.unwrap_or(0);
            if seen_years.contains(&y) {
                continue;
            }
            seen_years.push(y);
            ordered.push(p.raw);
        }
        out.insert(family_key, ordered);
    }
    out
}

/// 同族版本序列的最新原文（无可用解析时 None）。
pub fn latest_of(raws: &[String]) -> Option<String> {
    let series = version_series(raws);
    if series.is_empty() {
        return None;
    }
    let mut best: Option<String> = None;
    for (_k, list) in series.iter() {
        let newest = match list.last() {
            Some(v) => v,
            None => continue,
        };
        let p = parse_stdno(newest);
        let replace = match &best {
            None => true,
            Some(b) => {
                let pb = parse_stdno(b);
                p.ok && p.year.unwrap_or(0) > pb.year.unwrap_or(0)
            }
        };
        if replace {
            best = Some(newest.clone());
        }
    }
    best
}
