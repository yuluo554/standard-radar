//! 双源适配器公共契约与请求常量（请求参数"一处定义"）。

use crate::models::StandardEntry;
use crate::sha256::sha256_hex;
use organ_core::json::{self, py_repr_str, py_str, JsonValue};

pub const PAGE_SIZE: i64 = 500;
pub const MAX_PAGES_DEFAULT: i64 = 5;
pub const MIN_INTERVAL_S: f64 = 1.0;
pub const TIMEOUT_S: f64 = 15.0;
pub const RETRIES: usize = 2;

pub const USER_AGENT: &str =
    "standard-radar (+https://github.com/yuluo554/standard-radar; local research tool)";

pub const GB_LIST_URL: &str = "https://std.samr.gov.cn/gb/search/gbQueryPage";
pub const HB_LIST_URL: &str = "https://std.samr.gov.cn/hb/search/hbPage";

pub const REASON_TIMEOUT: &str = "timeout";
pub const REASON_HTTP: &str = "http_status";
pub const REASON_PARSE: &str = "parse_error";
pub const REASON_MAPPING: &str = "mapping_skip";

pub const META_ASSET: &str = "raw-capture";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFailure {
    pub reason: String,
    pub message: String,
}

impl SourceFailure {
    pub fn new(reason: &str, message: impl Into<String>) -> SourceFailure {
        SourceFailure {
            reason: reason.to_string(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PageResponse {
    pub raw: Vec<u8>,
    pub status: i64,
    pub duration_s: f64,
    pub data: Option<JsonValue>,
    pub url: String,
}

/// 取页函数签名（默认真实 HTTP；测试注入假页）。
pub type Fetcher<'a> = dyn FnMut(&str) -> Result<PageResponse, SourceFailure> + 'a;
pub type SleepFn<'a> = dyn FnMut(f64) + 'a;

#[derive(Debug, Clone)]
pub struct Page {
    pub page_number: i64,
    pub url: String,
    pub http_status: i64,
    pub duration_s: f64,
    pub bytes: usize,
    pub sha256: String,
    pub raw: Vec<u8>,
    pub rows: Vec<JsonValue>,
    pub api_total: JsonValue,
    pub expected_rows: i64,
    pub rows_match: bool,
    pub total_consistent: bool,
    pub truncated: bool,
    pub truncated_reason: Option<String>,
    pub echo_page_number: JsonValue,
    pub page_number_ok: bool,
    /// 逐页 meta（skipped_mapping 由适配器在逐页映射后写入）。
    pub meta: JsonValue,
}

impl Page {
    pub fn params_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("pageSize".into(), JsonValue::Int(PAGE_SIZE)), // overwritten by caller-specific size below
            ("pageNumber".into(), JsonValue::Int(self.page_number)),
        ])
    }

    /// 逐页 meta（固定键序；`skipped_mapping` 随适配器累计值写入）。
    pub fn meta_with_skipped(&self, page_size: i64, skipped: i64) -> JsonValue {
        let params = JsonValue::Object(vec![
            ("pageSize".into(), JsonValue::Int(page_size)),
            ("pageNumber".into(), JsonValue::Int(self.page_number)),
        ]);
        let count_rec = JsonValue::Object(vec![
            ("api_total".into(), self.api_total.clone()),
            (
                "fetched_rows".into(),
                JsonValue::Int(self.rows.len() as i64),
            ),
            (
                "expected_rows_this_page".into(),
                JsonValue::Int(self.expected_rows),
            ),
            (
                "rows_match_expectation".into(),
                JsonValue::Bool(self.rows_match),
            ),
            (
                "total_consistent_across_pages".into(),
                JsonValue::Bool(self.total_consistent),
            ),
        ]);
        let param_echo = JsonValue::Object(vec![
            (
                "pageNumber_requested".into(),
                JsonValue::Int(self.page_number),
            ),
            ("pageNumber_echoed".into(), self.echo_page_number.clone()),
            ("pageNumber_ok".into(), JsonValue::Bool(self.page_number_ok)),
            ("pageSize_echoed".into(), JsonValue::Null),
        ]);
        JsonValue::Object(vec![
            ("page_number".into(), JsonValue::Int(self.page_number)),
            ("url".into(), JsonValue::Str(self.url.clone())),
            ("params".into(), params),
            ("http_status".into(), JsonValue::Int(self.http_status)),
            ("duration_s".into(), JsonValue::Float(self.duration_s)),
            ("bytes".into(), JsonValue::Int(self.bytes as i64)),
            ("sha256".into(), JsonValue::Str(self.sha256.clone())),
            ("api_total".into(), self.api_total.clone()),
            ("count_reconciliation".into(), count_rec),
            ("truncated".into(), JsonValue::Bool(self.truncated)),
            (
                "truncated_reason".into(),
                match &self.truncated_reason {
                    Some(s) => JsonValue::Str(s.clone()),
                    None => JsonValue::Null,
                },
            ),
            ("param_echo".into(), param_echo),
            ("skipped_mapping".into(), JsonValue::Int(skipped)),
        ])
    }
}

fn json_eq_int(v: Option<&JsonValue>, n: i64) -> bool {
    match v {
        Some(JsonValue::Int(i)) => *i == n,
        Some(JsonValue::Float(f)) => *f == n as f64,
        Some(JsonValue::Bool(b)) => (*b as i64) == n,
        _ => false,
    }
}

fn json_exc_repr(err: &json::JsonError) -> String {
    format!("JSONDecodeError({})", py_repr_str(&err.to_string()))
}

/// 共享翻页核心（GB/HB 两适配器唯一实现源）。
pub fn fetch_pages(
    url: &str,
    page_size: i64,
    max_pages: i64,
    fetcher: &mut Fetcher<'_>,
    sleep_fn: &mut SleepFn<'_>,
) -> Result<Vec<Page>, SourceFailure> {
    let mut pages: Vec<Page> = Vec::new();
    let mut page_number: i64 = 1;
    let mut fetched_total: i64 = 0;
    let mut total_reported: Option<i64> = None;
    let mut total_reported_set = false;
    while page_number <= max_pages {
        let full_url = format!("{}?pageSize={}&pageNumber={}", url, page_size, page_number);
        let mut result = fetcher(&full_url)?;
        let data = match result.data.take() {
            Some(d) => d,
            None => {
                let body = match std::str::from_utf8(&result.raw) {
                    Ok(t) => t,
                    Err(e) => {
                        return Err(SourceFailure::new(
                            REASON_PARSE,
                            format!(
                                "UnicodeDecodeError({}) ({})",
                                py_repr_str(&format!("utf-8: {}", e)),
                                url
                            ),
                        ))
                    }
                };
                match json::parse(body) {
                    Ok(d) => d,
                    Err(e) => {
                        return Err(SourceFailure::new(
                            REASON_PARSE,
                            format!("{} ({})", json_exc_repr(&e), url),
                        ))
                    }
                }
            }
        };
        let rows: Vec<JsonValue> = match data.get("rows") {
            Some(JsonValue::Array(a)) => a.clone(),
            _ => {
                return Err(SourceFailure::new(
                    REASON_PARSE,
                    format!("KeyError({}) ({})", py_repr_str("rows"), url),
                ))
            }
        };
        let echo = data.get("pageNumber").cloned();
        let page_number_ok = json_eq_int(echo.as_ref(), page_number);
        if !page_number_ok {
            let echoed = match &echo {
                Some(v) => v.py_repr(),
                None => "None".to_string(),
            };
            return Err(SourceFailure::new(
                REASON_PARSE,
                format!(
                    "参数回读不一致：请求 pageNumber={}，响应回显 {}（{}）",
                    page_number, echoed, url
                ),
            ));
        }
        let total = data.get("total").cloned();
        let total_int: Option<i64> = match &total {
            Some(JsonValue::Int(i)) => Some(*i),
            _ => None,
        };
        if !total_reported_set {
            total_reported = total_int;
            total_reported_set = true;
        }
        let mut expected_rows = page_size;
        if let Some(t) = total_int {
            let remaining = std::cmp::max(t - (page_number - 1) * page_size, 0);
            expected_rows = std::cmp::min(page_size, remaining);
        }
        let rows_len = rows.len() as i64;
        let rows_match = rows_len == expected_rows;
        let more_remaining = match total_int {
            Some(t) => t > fetched_total + rows_len,
            None => rows_len == page_size,
        };
        let truncated = more_remaining && page_number >= max_pages;
        let truncated_reason = if truncated {
            let total_str = match &total {
                Some(v) => py_str(v),
                None => "None".to_string(),
            };
            Some(format!(
                "max-pages 上限 {}：total={}，已取 {} 条，非全量",
                max_pages,
                total_str,
                fetched_total + rows_len
            ))
        } else {
            None
        };
        let total_consistent = match total_int {
            None => true,
            Some(t) => Some(t) == total_reported,
        };
        let digest = sha256_hex(&result.raw);
        let page = Page {
            page_number,
            url: result.url.clone(),
            http_status: result.status,
            duration_s: result.duration_s,
            bytes: result.raw.len(),
            sha256: digest,
            raw: result.raw,
            rows,
            api_total: total.unwrap_or(JsonValue::Null),
            expected_rows,
            rows_match,
            total_consistent,
            truncated,
            truncated_reason,
            echo_page_number: echo.unwrap_or(JsonValue::Null),
            page_number_ok,
            meta: JsonValue::Null,
        };
        let stop =
            page.rows.is_empty() || matches!(total_int, Some(t) if fetched_total + rows_len >= t);
        let page_rows_len = page.rows.len() as i64;
        pages.push(page);
        fetched_total += page_rows_len;
        if stop {
            return Ok(pages);
        }
        page_number += 1;
        sleep_fn(MIN_INTERVAL_S);
    }
    Ok(pages)
}

#[derive(Debug, Clone)]
pub struct SourceResult {
    pub lib: String,
    pub ok: bool,
    pub reason: Option<String>,
    pub error: Option<String>,
    pub entries: Vec<StandardEntry>,
    pub page_metas: Vec<Page>,
    pub skipped_mapping: i64,
}

impl SourceResult {
    pub fn failure(lib: &str, failure: &SourceFailure) -> SourceResult {
        SourceResult {
            lib: lib.to_string(),
            ok: false,
            reason: Some(failure.reason.clone()),
            error: Some(failure.message.clone()),
            entries: Vec::new(),
            page_metas: Vec::new(),
            skipped_mapping: 0,
        }
    }

    /// 本轮原因码列表（库级失败码 + 条目级跳过码）。
    pub fn reason_codes(&self) -> Vec<String> {
        let mut codes: Vec<String> = Vec::new();
        if let Some(r) = &self.reason {
            codes.push(r.clone());
        }
        if self.skipped_mapping > 0 {
            codes.push(REASON_MAPPING.to_string());
        }
        codes
    }

    /// 轮次留证摘要。
    pub fn to_json(&self) -> JsonValue {
        let truncated = if self.page_metas.iter().any(|p| p.truncated) {
            JsonValue::Bool(true)
        } else {
            JsonValue::Null
        };
        JsonValue::Object(vec![
            ("lib".into(), JsonValue::Str(self.lib.clone())),
            ("ok".into(), JsonValue::Bool(self.ok)),
            (
                "reason".into(),
                match &self.reason {
                    Some(s) => JsonValue::Str(s.clone()),
                    None => JsonValue::Null,
                },
            ),
            (
                "error".into(),
                match &self.error {
                    Some(s) => JsonValue::Str(s.clone()),
                    None => JsonValue::Null,
                },
            ),
            (
                "entry_count".into(),
                JsonValue::Int(self.entries.len() as i64),
            ),
            ("pages".into(), JsonValue::Int(self.page_metas.len() as i64)),
            (
                "skipped_mapping".into(),
                JsonValue::Int(self.skipped_mapping),
            ),
            (
                "reason_codes".into(),
                JsonValue::Array(
                    self.reason_codes()
                        .into_iter()
                        .map(JsonValue::Str)
                        .collect(),
                ),
            ),
            ("truncated".into(), truncated),
        ])
    }
}

/// `row.get(key) in (None, "")` 判定。
pub fn is_missing_value(v: Option<&JsonValue>) -> bool {
    match v {
        None | Some(JsonValue::Null) => true,
        Some(JsonValue::Str(s)) => s.is_empty(),
        _ => false,
    }
}
