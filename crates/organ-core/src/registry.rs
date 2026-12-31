//! Explicit registry of organs: "a pack = one declaration + one evaluate".
//!
//! There is no dynamic discovery and no plugin entry point: adding or removing
//! an organ is a one-line edit here, and `list` output, `check` dispatch and
//! the packaging gate all read this single table (same contract as the legacy
//! `engines/registry.py`).

use crate::basis::Basis;
use crate::exit::OrganError;
use crate::json::{py_repr_str, JsonValue};
use crate::ledger::Record;
use std::collections::BTreeMap;

/// `evaluate(subject, basis) -> records`. Engines never read files.
pub type EvaluateFn = fn(&JsonValue, &Basis) -> Result<Vec<Record>, OrganError>;

#[derive(Clone, Debug)]
pub struct Pack {
    pub slug: String,
    pub version: String,
    pub summary: String,
    pub input_fields: Vec<String>,
    pub evaluate: EvaluateFn,
}

/// `^[a-z][a-z0-9-]*$`
pub fn valid_slug(slug: &str) -> bool {
    let mut chars = slug.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

impl Pack {
    /// Mirrors `Pack.__post_init__` validation (same messages as the ValueError
    /// raised at import time by the Python registry).
    pub fn new(
        slug: &str,
        version: &str,
        summary: &str,
        input_fields: &[&str],
        evaluate: EvaluateFn,
    ) -> Result<Pack, String> {
        if !valid_slug(slug) {
            return Err(format!("器官 slug 非法（要求 ^[a-z][a-z0-9-]*$）：{}", py_repr_str(slug)));
        }
        for (name, value) in [("version", version), ("summary", summary)] {
            if value.trim().is_empty() {
                return Err(format!("器官字段为空：{}", name));
            }
        }
        if input_fields.is_empty() {
            return Err(format!("器官 {} 未声明输入字段", slug));
        }
        Ok(Pack {
            slug: slug.to_string(),
            version: version.to_string(),
            summary: summary.to_string(),
            input_fields: input_fields.iter().map(|s| s.to_string()).collect(),
            evaluate,
        })
    }

    /// `{"slug", "version", "summary", "input_fields"}`.
    pub fn as_json(&self) -> JsonValue {
        JsonValue::obj(vec![
            ("slug", JsonValue::str(self.slug.clone())),
            ("version", JsonValue::str(self.version.clone())),
            ("summary", JsonValue::str(self.summary.clone())),
            (
                "input_fields",
                JsonValue::Array(self.input_fields.iter().map(|f| JsonValue::str(f.clone())).collect()),
            ),
        ])
    }
}

#[derive(Default)]
pub struct Registry {
    packs: BTreeMap<String, Pack>,
}

impl Registry {
    pub fn new() -> Registry {
        Registry { packs: BTreeMap::new() }
    }

    /// Duplicate slug is an error, like the legacy `register(pack, replace=False)`.
    pub fn register(&mut self, pack: Pack) -> Result<(), String> {
        if self.packs.contains_key(&pack.slug) {
            return Err(format!("器官重复注册：{}", pack.slug));
        }
        self.packs.insert(pack.slug.clone(), pack);
        Ok(())
    }

    pub fn register_all(&mut self, packs: Vec<Pack>) -> Result<(), String> {
        for pack in packs {
            self.register(pack)?;
        }
        Ok(())
    }

    /// `PackMissing: 未注册的器官：<slug>` (exit code 3).
    pub fn get(&self, slug: &str) -> Result<&Pack, OrganError> {
        self.packs
            .get(slug)
            .ok_or_else(|| OrganError::pack_missing(format!("未注册的器官：{}", slug)))
    }

    /// Sorted by slug (BTreeMap order), the order `list` prints.
    pub fn all(&self) -> Vec<&Pack> {
        self.packs.values().collect()
    }

    pub fn slugs(&self) -> Vec<&str> {
        self.packs.keys().map(|s| s.as_str()).collect()
    }

    pub fn len(&self) -> usize {
        self.packs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.packs.is_empty()
    }

    /// `[pack.as_dict() for pack in all_packs()]`.
    pub fn list_json(&self) -> JsonValue {
        JsonValue::Array(self.all().iter().map(|p| p.as_json()).collect())
    }

    /// `list` text: `"%-28s %-10s %s"` per pack, or "（未注册任何器官）".
    pub fn list_lines(&self) -> Vec<String> {
        if self.packs.is_empty() {
            return vec!["（未注册任何器官）".to_string()];
        }
        self.all()
            .iter()
            .map(|p| format!("{:<28} {:<10} {}", p.slug, p.version, p.summary))
            .collect()
    }
}
