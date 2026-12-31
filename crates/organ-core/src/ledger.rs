//! Ledger types: "no conclusion without a basis", stable ids, deterministic
//! order, summary and exit code.
//!
//! [`Record`] is the single output unit of an organ (speccalc calls it a
//! calculation record, byteproof a finding, clauseproof a judgment) and
//! [`Report`] is the single output document of a run.
//!
//! JSON shapes (key order matters and is fixed here):
//!
//! * record: `id, <key_field>, verdict, message, basis_ref, <extra...>, evidence`
//! * report: `product, organ, organ_version, subject, summary, records`
//! * summary: `blocking, total, verdicts{<verdict>: count ...}`

use crate::exit::OrganError;
use crate::json::{py_repr_str, JsonValue};
use std::cmp::Ordering;

/// The verdict vocabulary of one product: allowed values + which ones block.
#[derive(Debug, Clone, Copy)]
pub struct Verdicts {
    pub all: &'static [&'static str],
    pub blocking: &'static [&'static str],
}

impl Verdicts {
    pub const fn new(all: &'static [&'static str], blocking: &'static [&'static str]) -> Verdicts {
        Verdicts { all, blocking }
    }
    pub fn contains(&self, verdict: &str) -> bool {
        self.all.contains(&verdict)
    }
    pub fn is_blocking(&self, verdict: &str) -> bool {
        self.blocking.contains(&verdict)
    }
    /// Python tuple repr of the allowed verdicts: `('ok', 'rejected')`.
    pub fn python_tuple(&self) -> String {
        let parts: Vec<String> = self.all.iter().map(|v| py_repr_str(v)).collect();
        if parts.len() == 1 {
            format!("({},)", parts[0])
        } else {
            format!("({})", parts.join(", "))
        }
    }
}

/// speccalc: `ok` / `rejected`; only `rejected` blocks.
pub const SPECCALC: Verdicts = Verdicts::new(&["ok", "rejected"], &["rejected"]);
/// byteproof: `error` / `warn` / `info`; only `error` blocks.
pub const BYTEPROOF: Verdicts = Verdicts::new(&["error", "warn", "info"], &["error"]);
/// clauseproof: `pass` / `fail` / `not_applicable`; only `fail` blocks.
pub const CLAUSEPROOF: Verdicts = Verdicts::new(&["pass", "fail", "not_applicable"], &["fail"]);

/// One ledger row.
///
/// `key_field` is the name of the engine-level key in the JSON output
/// (`"item_id"` for speccalc, `"rule_id"` for byteproof / clauseproof).
/// `id` is the stable row id (`<key>@<suffix>`); it is set with
/// [`Record::id_suffix`] or [`Record::with_id`].
///
/// `extra` holds product-specific fields placed between `basis_ref` and
/// `evidence` (e.g. byteproof's `path`).
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub id: String,
    pub key_field: &'static str,
    pub key: String,
    pub verdict: String,
    pub message: String,
    pub basis_ref: Option<Vec<(String, JsonValue)>>,
    pub extra: Vec<(String, JsonValue)>,
    pub evidence: Vec<(String, JsonValue)>,
}

impl Record {
    pub fn new(
        key_field: &'static str,
        key: impl Into<String>,
        verdict: impl Into<String>,
        message: impl Into<String>,
    ) -> Record {
        Record {
            id: String::new(),
            key_field,
            key: key.into(),
            verdict: verdict.into(),
            message: message.into(),
            basis_ref: None,
            extra: Vec::new(),
            evidence: Vec::new(),
        }
    }

    /// `id = "<key>@<suffix>"` (the id rule shared by all three legacy products).
    pub fn id_suffix(mut self, suffix: impl AsRef<str>) -> Record {
        self.id = format!("{}@{}", self.key, suffix.as_ref());
        self
    }

    pub fn with_id(mut self, id: impl Into<String>) -> Record {
        self.id = id.into();
        self
    }

    /// Attach a `basis_ref` object (ordered fields).
    pub fn basis_fields(mut self, fields: Vec<(String, JsonValue)>) -> Record {
        self.basis_ref = Some(fields);
        self
    }

    /// Attach a clause reference (`{code, clause, version, text}`).
    pub fn clause_basis(mut self, r: &crate::basis::ClauseRef) -> Record {
        self.basis_ref = Some(r.to_fields());
        self
    }

    /// Attach a rule reference (`{rule_id, rule_version, source, quote}`).
    pub fn rule_basis(mut self, r: &crate::basis::RuleRef) -> Record {
        self.basis_ref = Some(r.to_fields());
        self
    }

    /// Append a product-specific field after `basis_ref`.
    pub fn extra(mut self, key: &str, value: impl Into<JsonValue>) -> Record {
        self.extra.push((key.to_string(), value.into()));
        self
    }

    /// Append an evidence entry.
    pub fn evidence(mut self, key: &str, value: impl Into<JsonValue>) -> Record {
        self.evidence.push((key.to_string(), value.into()));
        self
    }

    /// Extend the evidence map (Python `evidence.update(...)`).
    pub fn evidence_entries(mut self, entries: Vec<(String, JsonValue)>) -> Record {
        self.evidence.extend(entries);
        self
    }

    /// Set/replace an evidence entry in place (Python `evidence[k] = v`).
    pub fn set_evidence(&mut self, key: &str, value: JsonValue) {
        if let Some(slot) = self.evidence.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value;
        } else {
            self.evidence.push((key.to_string(), value));
        }
    }

    pub fn evidence_get(&self, key: &str) -> Option<&JsonValue> {
        self.evidence.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// N-th string field of `basis_ref` (used by the deterministic sort keys),
    /// empty when the record has no basis.
    pub fn basis_field_text(&self, idx: usize) -> &str {
        self.basis_ref
            .as_ref()
            .and_then(|fields| fields.get(idx))
            .and_then(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    pub fn extra_text(&self, key: &str) -> &str {
        self.extra.iter().find(|(k, _)| k == key).and_then(|(_, v)| v.as_str()).unwrap_or("")
    }

    /// Serialise the record. The key order is fixed:
    /// `id, <key_field>, verdict, message, basis_ref, <extra...>, evidence`.
    pub fn as_json(&self) -> JsonValue {
        let mut pairs: Vec<(String, JsonValue)> = Vec::with_capacity(7 + self.extra.len());
        pairs.push(("id".to_string(), JsonValue::str(self.id.clone())));
        pairs.push((self.key_field.to_string(), JsonValue::str(self.key.clone())));
        pairs.push(("verdict".to_string(), JsonValue::str(self.verdict.clone())));
        pairs.push(("message".to_string(), JsonValue::str(self.message.clone())));
        pairs.push((
            "basis_ref".to_string(),
            match &self.basis_ref {
                Some(fields) => JsonValue::Object(fields.clone()),
                None => JsonValue::Null,
            },
        ));
        for (k, v) in &self.extra {
            pairs.push((k.clone(), v.clone()));
        }
        pairs.push(("evidence".to_string(), JsonValue::Object(self.evidence.clone())));
        JsonValue::Object(pairs)
    }

    /// Text form shared by the legacy `as_line` methods:
    /// `[<verdict>] <key> — <message> :: <where>`.
    pub fn line_with(&self, where_text: &str) -> String {
        format!("[{}] {} — {} :: {}", self.verdict, self.key, self.message, where_text)
    }
}

/// Sort function used to order records deterministically inside a [`Report`].
pub type SortFn = fn(&Record, &Record) -> Ordering;

/// speccalc: `(item_id, verdict, basis.code, basis.clause, message)`.
pub fn sort_speccalc(a: &Record, b: &Record) -> Ordering {
    a.key
        .cmp(&b.key)
        .then_with(|| a.verdict.cmp(&b.verdict))
        .then_with(|| a.basis_field_text(0).cmp(b.basis_field_text(0)))
        .then_with(|| a.basis_field_text(1).cmp(b.basis_field_text(1)))
        .then_with(|| a.message.cmp(&b.message))
}

/// byteproof: `(rule_id, verdict, path, message)`.
pub fn sort_byteproof(a: &Record, b: &Record) -> Ordering {
    a.key
        .cmp(&b.key)
        .then_with(|| a.verdict.cmp(&b.verdict))
        .then_with(|| a.extra_text("path").cmp(b.extra_text("path")))
        .then_with(|| a.message.cmp(&b.message))
}

/// clauseproof: `(rule_id, verdict, anchor.clause_id, message)`.
pub fn sort_clauseproof(a: &Record, b: &Record) -> Ordering {
    a.key
        .cmp(&b.key)
        .then_with(|| a.verdict.cmp(&b.verdict))
        .then_with(|| a.basis_field_text(0).cmp(b.basis_field_text(0)))
        .then_with(|| a.message.cmp(&b.message))
}

/// Product-neutral defaults for a [`Report`].
#[derive(Debug, Clone, Copy)]
pub struct ReportOptions {
    pub verdicts: Verdicts,
    /// Reject a blocking record that carries no `basis_ref`.
    pub require_basis_for_blocking: bool,
    /// Message prefix used when the flag above fires.
    pub no_basis_blocking_msg: &'static str,
    /// Sort applied to records; `None` keeps the engine order.
    pub sort: Option<SortFn>,
    /// Noun used in header/duplicate messages: "计算书" (speccalc) / "账本".
    pub header_label: &'static str,
    /// Full message prefix for duplicate ids, e.g.
    /// "计算书 id 冲突（同一计算项命中同一条款两次）".
    pub duplicate_prefix: &'static str,
}

impl ReportOptions {
    pub const fn speccalc() -> ReportOptions {
        ReportOptions {
            verdicts: SPECCALC,
            require_basis_for_blocking: true,
            no_basis_blocking_msg: "无规范条款依据不得入账",
            sort: Some(sort_speccalc as SortFn),
            header_label: "计算书",
            duplicate_prefix: "计算书 id 冲突（同一计算项命中同一条款两次）",
        }
    }
    pub const fn byteproof() -> ReportOptions {
        ReportOptions {
            verdicts: BYTEPROOF,
            require_basis_for_blocking: true,
            no_basis_blocking_msg: "无规则依据不得下 error",
            sort: Some(sort_byteproof as SortFn),
            header_label: "账本",
            duplicate_prefix: "账本 id 冲突（同一规则命中同一位置两次）",
        }
    }
    pub const fn clauseproof() -> ReportOptions {
        ReportOptions {
            verdicts: CLAUSEPROOF,
            require_basis_for_blocking: false,
            no_basis_blocking_msg: "无条款锚点不得下判定",
            sort: Some(sort_clauseproof as SortFn),
            header_label: "账本",
            duplicate_prefix: "账本 id 冲突（同一规则命中同一锚点两次）",
        }
    }
}

/// A finished run: header + validated, deterministically ordered records.
#[derive(Debug, Clone)]
pub struct Report {
    pub product: String,
    pub organ: String,
    pub organ_version: String,
    pub subject: String,
    pub options: ReportOptions,
    pub records: Vec<Record>,
}

impl Report {
    /// speccalc shape: `计算书` header, `ok/rejected`, sorted by `sort_speccalc`.
    pub fn speccalc(
        product: &str,
        organ: &str,
        organ_version: &str,
        subject: &str,
        records: Vec<Record>,
    ) -> Result<Report, OrganError> {
        Report::with_options(product, organ, organ_version, subject, records, ReportOptions::speccalc())
    }
    pub fn byteproof(
        product: &str,
        organ: &str,
        organ_version: &str,
        subject: &str,
        records: Vec<Record>,
    ) -> Result<Report, OrganError> {
        Report::with_options(product, organ, organ_version, subject, records, ReportOptions::byteproof())
    }
    pub fn clauseproof(
        product: &str,
        organ: &str,
        organ_version: &str,
        subject: &str,
        records: Vec<Record>,
    ) -> Result<Report, OrganError> {
        Report::with_options(product, organ, organ_version, subject, records, ReportOptions::clauseproof())
    }

    /// Validates header, verdicts, basis rule, duplicate ids; then sorts.
    pub fn with_options(
        product: &str,
        organ: &str,
        organ_version: &str,
        subject: &str,
        mut records: Vec<Record>,
        options: ReportOptions,
    ) -> Result<Report, OrganError> {
        for (name, value) in [
            ("product", product),
            ("organ", organ),
            ("organ_version", organ_version),
            ("subject", subject),
        ] {
            if value.trim().is_empty() {
                return Err(OrganError::contract_error(format!(
                    "{}表头字段为空：{}",
                    options.header_label, name
                )));
            }
        }
        for record in &records {
            if record.id.trim().is_empty() {
                return Err(OrganError::contract_error(format!(
                    "{}行 id 为空（key={}）；请用 Record::id_suffix / with_id 设置稳定 id",
                    options.header_label, record.key
                )));
            }
            if !options.verdicts.contains(&record.verdict) {
                return Err(OrganError::contract_error(format!(
                    "非法结论：{}（允许 {}）",
                    record.verdict,
                    options.verdicts.python_tuple()
                )));
            }
            if options.require_basis_for_blocking
                && options.verdicts.is_blocking(&record.verdict)
                && record.basis_ref.is_none()
            {
                return Err(OrganError::contract_error(format!(
                    "{}（{}={}）",
                    options.no_basis_blocking_msg, record.key_field, record.key
                )));
            }
        }
        // duplicate ids: "（…）: [<sorted ids>]" like Python's sorted(set)
        let mut ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        ids.sort_unstable();
        let mut dups: Vec<String> = Vec::new();
        for w in ids.windows(2) {
            if w[0] == w[1] && !dups.iter().any(|d| d == w[0]) {
                dups.push(w[0].to_string());
            }
        }
        if !dups.is_empty() {
            let list: Vec<String> = dups.iter().map(|d| py_repr_str(d)).collect();
            return Err(OrganError::contract_error(format!(
                "{}：{}",
                options.duplicate_prefix,
                format_list(&list)
            )));
        }
        if let Some(sort) = options.sort {
            records.sort_by(sort);
        }
        Ok(Report {
            product: product.to_string(),
            organ: organ.to_string(),
            organ_version: organ_version.to_string(),
            subject: subject.to_string(),
            options,
            records,
        })
    }

    pub fn blocking(&self) -> Vec<&Record> {
        self.records.iter().filter(|r| self.options.verdicts.is_blocking(&r.verdict)).collect()
    }

    pub fn count(&self, verdict: &str) -> usize {
        self.records.iter().filter(|r| r.verdict == verdict).count()
    }

    pub fn total(&self) -> usize {
        self.records.len()
    }

    /// `{"blocking": N, "total": N, "verdicts": {<verdict>: count, ...}}`
    pub fn summary_json(&self) -> JsonValue {
        let mut counts: Vec<(String, JsonValue)> = Vec::new();
        for verdict in self.options.verdicts.all {
            counts.push((verdict.to_string(), JsonValue::Int(self.count(verdict) as i64)));
        }
        JsonValue::obj(vec![
            ("blocking", JsonValue::Int(self.blocking().len() as i64)),
            ("total", JsonValue::Int(self.total() as i64)),
            ("verdicts", JsonValue::Object(counts)),
        ])
    }

    /// 1 when at least one blocking verdict exists, else 0.
    pub fn exit_code(&self) -> i32 {
        if self.blocking().is_empty() {
            crate::exit::EXIT_OK
        } else {
            crate::exit::EXIT_BLOCKED
        }
    }

    /// The report as an ordered JSON document.
    pub fn to_json(&self) -> JsonValue {
        let records: Vec<JsonValue> = self.records.iter().map(|r| r.as_json()).collect();
        JsonValue::obj(vec![
            ("product", JsonValue::str(self.product.clone())),
            ("organ", JsonValue::str(self.organ.clone())),
            ("organ_version", JsonValue::str(self.organ_version.clone())),
            ("subject", JsonValue::str(self.subject.clone())),
            ("summary", self.summary_json()),
            ("records", JsonValue::Array(records)),
        ])
    }

    /// `json_text()` in the legacy io layer: pretty JSON + trailing newline.
    pub fn json_text(&self) -> String {
        self.to_json().to_python_line()
    }

    /// Text output: header line, one line per record, trailing summary line.
    /// `where_of` formats the `:: <where>` tail of each record line;
    /// `summary_tail` is the product-specific "合计 …" line.
    pub fn lines(&self, where_of: &dyn Fn(&Record) -> String, summary_tail: &str) -> Vec<String> {
        let mut out = vec![format!(
            "{} :: {} {} :: {}",
            self.product, self.organ, self.organ_version, self.subject
        )];
        for r in &self.records {
            out.push(r.line_with(&where_of(r)));
        }
        out.push(summary_tail.to_string());
        out
    }
}

/// Python `sorted(set)` repr for a list of already-quoted strings: `['a', 'b']`.
fn format_list(quoted: &[String]) -> String {
    format!("[{}]", quoted.join(", "))
}
