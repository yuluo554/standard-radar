//! 关键词订阅规则（subscribe）：version 1 + groups: name/keywords/exclude。

use crate::models::StandardEntry;
use crate::pyfmt::RuleError;
use organ_core::json::py_repr_str;
use organ_core::json::{self, JsonValue};

pub const RULES_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub keywords: Vec<String>,
    pub exclude: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rules {
    pub groups: Vec<Group>,
}

/// 订阅规则文件 → Rules。
/// - 文件不存在 → None（不过滤形态）；
/// - JSON 坏 / 结构非法 → RuleError。
pub fn load_rules(path: &str) -> Result<Option<Rules>, RuleError> {
    let p = std::path::Path::new(path);
    if !p.is_file() {
        return Ok(None);
    }
    let bytes = std::fs::read(p).map_err(|e| {
        RuleError(format!(
            "订阅规则文件不可解析（{}）：OSError({})",
            path,
            py_repr_str(&e.to_string())
        ))
    })?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t.to_string(),
        Err(e) => {
            return Err(RuleError(format!(
                "订阅规则文件不可解析（{}）：UnicodeDecodeError({})",
                path,
                py_repr_str(&format!("utf-8: {}", e))
            )))
        }
    };
    let doc = match json::parse(&text) {
        Ok(d) => d,
        Err(e) => {
            return Err(RuleError(format!(
                "订阅规则文件不可解析（{}）：JSONDecodeError({})",
                path,
                py_repr_str(&e.to_string())
            )))
        }
    };
    if doc.as_object().is_none() {
        return Err(RuleError(format!(
            "订阅规则文件 version 必须为 {}：None",
            RULES_VERSION
        )));
    }
    let version = doc.get("version").cloned().unwrap_or(JsonValue::Null);
    let version_ok = match &version {
        JsonValue::Int(i) => *i == RULES_VERSION,
        JsonValue::Float(f) => *f == RULES_VERSION as f64,
        JsonValue::Bool(b) => *b,
        _ => false,
    };
    if !version_ok {
        return Err(RuleError(format!(
            "订阅规则文件 version 必须为 {}：{}",
            RULES_VERSION,
            version.py_repr()
        )));
    }
    let groups_val = doc.get("groups");
    let groups = match groups_val {
        Some(JsonValue::Array(a)) => a,
        other => {
            let tname = match other {
                Some(v) => v.type_name(),
                None => "NoneType",
            };
            return Err(RuleError(format!(
                "订阅规则 groups 必须为列表：{}",
                py_repr_str(tname)
            )));
        }
    };
    let mut normalized: Vec<Group> = Vec::new();
    for (i, group) in groups.iter().enumerate() {
        if group.as_object().is_none() {
            return Err(RuleError(format!("订阅规则第 {} 组必须为对象", i + 1)));
        }
        let keywords_val = group.get("keywords");
        let kw_ok = match keywords_val {
            Some(JsonValue::Array(items)) => {
                !items.is_empty()
                    && items
                        .iter()
                        .all(|k| matches!(k, JsonValue::Str(s) if !s.is_empty()))
            }
            _ => false,
        };
        if !kw_ok {
            return Err(RuleError(format!(
                "订阅规则第 {} 组 keywords 必须为非空字符串列表",
                i + 1
            )));
        }
        let keywords: Vec<String> = keywords_val
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|k| k.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let exclude_raw = group.get("exclude");
        let exclude_val: Vec<JsonValue> = match exclude_raw {
            None => Vec::new(),
            Some(v) if !v.truthy() => Vec::new(),
            Some(JsonValue::Array(a)) => a.clone(),
            Some(_) => {
                return Err(RuleError(format!(
                    "订阅规则第 {} 组 exclude 必须为字符串列表",
                    i + 1
                )))
            }
        };
        if !exclude_val.iter().all(|k| matches!(k, JsonValue::Str(_))) {
            return Err(RuleError(format!(
                "订阅规则第 {} 组 exclude 必须为字符串列表",
                i + 1
            )));
        }
        let exclude: Vec<String> = exclude_val
            .iter()
            .filter_map(|k| k.as_str().map(|s| s.to_string()))
            .collect();
        let default_name = format!("订阅组{}", i + 1);
        let name = match group.get("name") {
            Some(v) if v.truthy() => organ_core::json::py_str(v),
            _ => default_name,
        };
        normalized.push(Group {
            name,
            keywords,
            exclude,
        });
    }
    Ok(Some(Rules { groups: normalized }))
}

/// 条目 × 规则 → 命中的组名；不命中 → None。无规则/空 groups → "全部"。
pub fn match_entry(entry: &StandardEntry, rules: Option<&Rules>) -> Option<String> {
    let rules = match rules {
        None => return Some("全部".to_string()),
        Some(r) => r,
    };
    if rules.groups.is_empty() {
        return Some("全部".to_string());
    }
    let text = format!("{} {}", entry.name_cn(), entry.std_code());
    for group in &rules.groups {
        let hit = group.keywords.iter().any(|k| text.contains(k.as_str()));
        if hit && !group.exclude.iter().any(|k| text.contains(k.as_str())) {
            return Some(group.name.clone());
        }
    }
    None
}

/// 条目列表 → 命中条目（组名第一个命中者胜出）。
pub fn filter_entries(
    entries: &[StandardEntry],
    rules: Option<&Rules>,
) -> Vec<(StandardEntry, String)> {
    let mut out = Vec::new();
    for entry in entries {
        if let Some(group) = match_entry(entry, rules) {
            out.push((entry.clone(), group));
        }
    }
    out
}
