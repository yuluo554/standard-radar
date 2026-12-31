//! Frozen basis packs: clause packs (`code + clause + version`) and rule packs
//! (`rule_id + rule_version`).
//!
//! An organ may only cite what the basis contains: `Basis::clause_ref` /
//! `Basis::rule_ref` return `ClauseMissing` / `RuleMissing` (exit code 3)
//! instead of letting an organ invent a reference.
//!
//! Two shapes exist in the legacy products and both are supported here:
//!
//! * speccalc / clauseproof — `{"version": ..., "clauses": [{code, clause, version, text}]}`
//! * byteproof — `{"version": ..., "rules": [{rule_id, version, title, source, text}]}`
//!
//! Loading semantics mirror the Python `Basis.from_dict` implementations
//! (including their exact `ContractError` messages).

use crate::exit::OrganError;
use crate::json::{py_str, JsonValue};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub struct Clause {
    pub code: String,
    pub clause: String,
    pub version: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClauseRef {
    pub code: String,
    pub clause: String,
    pub version: String,
    pub text: String,
}

impl ClauseRef {
    pub fn from_clause(c: &Clause) -> ClauseRef {
        ClauseRef { code: c.code.clone(), clause: c.clause.clone(), version: c.version.clone(), text: c.text.clone() }
    }
    /// Serialised as `basis_ref`: `{code, clause, version, text}` in this order.
    pub fn to_fields(&self) -> Vec<(String, JsonValue)> {
        vec![
            ("code".to_string(), JsonValue::str(self.code.clone())),
            ("clause".to_string(), JsonValue::str(self.clause.clone())),
            ("version".to_string(), JsonValue::str(self.version.clone())),
            ("text".to_string(), JsonValue::str(self.text.clone())),
        ]
    }
    /// Record-id suffix used by speccalc: `code:clause`.
    pub fn id_suffix(&self) -> String {
        format!("{}:{}", self.code, self.clause)
    }
    /// Human text used by speccalc's `as_line`: `code clause（version）`.
    pub fn where_text(&self) -> String {
        format!("{} {}（{}）", self.code, self.clause, self.version)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub rule_id: String,
    pub version: String,
    pub title: String,
    pub source: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuleRef {
    pub rule_id: String,
    pub rule_version: String,
    pub source: String,
    pub quote: String,
}

impl RuleRef {
    /// Serialised as `basis_ref`: `{rule_id, rule_version, source, quote}`.
    pub fn to_fields(&self) -> Vec<(String, JsonValue)> {
        vec![
            ("rule_id".to_string(), JsonValue::str(self.rule_id.clone())),
            ("rule_version".to_string(), JsonValue::str(self.rule_version.clone())),
            ("source".to_string(), JsonValue::str(self.source.clone())),
            ("quote".to_string(), JsonValue::str(self.quote.clone())),
        ]
    }
    /// byteproof downgrades a record to `info` when the version is missing.
    pub fn complete(&self) -> bool {
        !self.rule_version.trim().is_empty()
    }
}

#[derive(Debug, Clone)]
pub struct Basis {
    version: String,
    clauses: BTreeMap<(String, String), Clause>,
    rules: BTreeMap<String, Rule>,
}

fn require_text(value: Option<&JsonValue>, empty_msg: &str) -> Result<String, OrganError> {
    match value {
        None => Err(OrganError::contract_error(empty_msg)),
        Some(JsonValue::Null) => Err(OrganError::contract_error(empty_msg)),
        Some(v) => {
            let s = py_str(v);
            if s.trim().is_empty() {
                Err(OrganError::contract_error(empty_msg))
            } else {
                Ok(s)
            }
        }
    }
}

fn opt_text(value: Option<&JsonValue>) -> String {
    match value {
        None | Some(JsonValue::Null) => String::new(),
        Some(v) => py_str(v),
    }
}

impl Basis {
    /// Empty basis with version `"0"` (what the CLIs pass when `--basis` is absent).
    pub fn empty() -> Basis {
        Basis { version: "0".to_string(), clauses: BTreeMap::new(), rules: BTreeMap::new() }
    }

    /// `Basis(version=...)` with no entries.
    pub fn with_version(version: &str) -> Result<Basis, OrganError> {
        if version.trim().is_empty() {
            return Err(OrganError::contract_error("条文库版本为空（依据包版本缺失）"));
        }
        Ok(Basis { version: version.to_string(), clauses: BTreeMap::new(), rules: BTreeMap::new() })
    }

    /// `Basis.from_dict` for clause packs (speccalc / clauseproof).
    pub fn from_clauses_json(data: &JsonValue) -> Result<Basis, OrganError> {
        let version = require_text(data.get("version"), "条文库版本为空（依据包版本缺失）")?;
        let mut basis = Basis { version, clauses: BTreeMap::new(), rules: BTreeMap::new() };
        let raw: Vec<JsonValue> = match data.get("clauses") {
            None => Vec::new(),
            Some(JsonValue::Array(items)) => items.clone(),
            Some(_) => return Err(OrganError::contract_error("clauses 必须是数组")),
        };
        for item in &raw {
            if item.as_object().is_none() {
                return Err(OrganError::contract_error("clauses 条目必须是对象"));
            }
            let code = require_text(item.get("code"), "条款字段为空：code")?;
            let clause = require_text(item.get("clause"), "条款字段为空：clause")?;
            let cver = require_text(item.get("version"), "条款字段为空：version")?;
            let text = opt_text(item.get("text"));
            let key = (code.clone(), clause.clone());
            if basis.clauses.contains_key(&key) {
                return Err(OrganError::contract_error(format!("条款重复：{} {}", code, clause)));
            }
            basis.clauses.insert(key, Clause { code, clause, version: cver, text });
        }
        Ok(basis)
    }

    /// `Basis.from_dict` for rule packs (byteproof).
    pub fn from_rules_json(data: &JsonValue) -> Result<Basis, OrganError> {
        let version = require_text(data.get("version"), "规则包版本为空（依据包版本缺失）")?;
        let mut basis = Basis { version: version.clone(), clauses: BTreeMap::new(), rules: BTreeMap::new() };
        let raw: Vec<JsonValue> = match data.get("rules") {
            None => Vec::new(),
            Some(JsonValue::Array(items)) => items.clone(),
            Some(_) => return Err(OrganError::contract_error("rules 必须是数组")),
        };
        for item in &raw {
            if item.as_object().is_none() {
                return Err(OrganError::contract_error("rules 条目必须是对象"));
            }
            let rule_id = require_text(item.get("rule_id"), "规则字段为空：rule_id")?;
            if basis.rules.contains_key(&rule_id) {
                return Err(OrganError::contract_error(format!("规则重复：{}", rule_id)));
            }
            let mut rver = opt_text(item.get("version"));
            if rver.trim().is_empty() {
                // rule without its own version inherits the pack version
                rver = version.clone();
            }
            let title = opt_text(item.get("title"));
            let source = opt_text(item.get("source"));
            let text = opt_text(item.get("text"));
            basis.rules.insert(rule_id.clone(), Rule { rule_id, version: rver, title, source, text });
        }
        Ok(basis)
    }

    pub fn version(&self) -> &str {
        &self.version
    }
    pub fn len(&self) -> usize {
        self.clauses.len() + self.rules.len()
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn clause(&self, code: &str, clause: &str) -> Option<&Clause> {
        self.clauses.get(&(code.to_string(), clause.to_string()))
    }

    pub fn require_clause(&self, code: &str, clause: &str) -> Result<&Clause, OrganError> {
        self.clause(code, clause).ok_or_else(|| {
            OrganError::clause_missing(format!("条文库 {} 无此条款：{} {}", self.version, code, clause))
        })
    }

    /// The only way an organ may cite a clause: returns `ClauseMissing` if absent.
    pub fn clause_ref(&self, code: &str, clause: &str) -> Result<ClauseRef, OrganError> {
        Ok(ClauseRef::from_clause(self.require_clause(code, clause)?))
    }

    /// `"%s %s"` per clause, sorted by `(code, clause)` (BTreeMap order).
    pub fn clause_keys(&self) -> Vec<String> {
        self.clauses.keys().map(|(c, k)| format!("{} {}", c, k)).collect()
    }

    /// `{"version": ..., "clauses": [...]}` sorted like the Python `as_dict`.
    pub fn clauses_json(&self) -> JsonValue {
        let items: Vec<JsonValue> = self
            .clauses
            .values()
            .map(|c| {
                JsonValue::obj(vec![
                    ("code", JsonValue::str(c.code.clone())),
                    ("clause", JsonValue::str(c.clause.clone())),
                    ("version", JsonValue::str(c.version.clone())),
                    ("text", JsonValue::str(c.text.clone())),
                ])
            })
            .collect();
        JsonValue::obj(vec![
            ("version", JsonValue::str(self.version.clone())),
            ("clauses", JsonValue::Array(items)),
        ])
    }

    pub fn rule(&self, rule_id: &str) -> Option<&Rule> {
        self.rules.get(rule_id)
    }

    pub fn require_rule(&self, rule_id: &str) -> Result<&Rule, OrganError> {
        self.rule(rule_id).ok_or_else(|| {
            OrganError::rule_missing(format!("规则包 {} 无此规则：{}", self.version, rule_id))
        })
    }

    pub fn rule_ref(&self, rule_id: &str) -> Result<RuleRef, OrganError> {
        let r = self.require_rule(rule_id)?;
        Ok(RuleRef {
            rule_id: r.rule_id.clone(),
            rule_version: r.version.clone(),
            source: r.source.clone(),
            quote: r.text.clone(),
        })
    }

    pub fn rule_ids(&self) -> Vec<String> {
        self.rules.keys().cloned().collect()
    }

    /// `{"version": ..., "rules": [...]}` sorted by `rule_id`.
    pub fn rules_json(&self) -> JsonValue {
        let items: Vec<JsonValue> = self
            .rules
            .values()
            .map(|r| {
                JsonValue::obj(vec![
                    ("rule_id", JsonValue::str(r.rule_id.clone())),
                    ("version", JsonValue::str(r.version.clone())),
                    ("title", JsonValue::str(r.title.clone())),
                    ("source", JsonValue::str(r.source.clone())),
                    ("text", JsonValue::str(r.text.clone())),
                ])
            })
            .collect();
        JsonValue::obj(vec![
            ("version", JsonValue::str(self.version.clone())),
            ("rules", JsonValue::Array(items)),
        ])
    }
}
