//! HB 行标库适配器（不共享 GB 字段假设；dept←CHARGE_DEPT，变体 STD_CODE2..5 留 extra）。

use crate::adapters::base::{
    fetch_pages, is_missing_value, Fetcher, SleepFn, SourceResult, HB_LIST_URL,
};
use crate::models::{StandardEntry, SOURCE_HB};
use organ_core::json::{py_str, JsonValue};

pub const LIB: &str = "hb";
pub const URL: &str = HB_LIST_URL;

pub const FIELD_MAP: [(&str, &str); 7] = [
    ("std_code", "C_STD_CODE"),
    ("name_cn", "C_C_NAME"),
    ("nature", "STD_NATURE"),
    ("issue_date", "ISSUE_DATE"),
    ("act_date", "ACT_DATE"),
    ("state", "STATE"),
    ("dept", "CHARGE_DEPT"),
];
pub const REQUIRED_KEYS: [&str; 3] = ["id", "C_STD_CODE", "C_C_NAME"];
pub const VARIANT_FIELDS: [&str; 4] = ["STD_CODE2", "STD_CODE3", "STD_CODE4", "STD_CODE5"];

pub fn map_entry(row: &JsonValue) -> Option<StandardEntry> {
    let pairs = row.as_object()?;
    for key in REQUIRED_KEYS {
        if is_missing_value(row.get(key)) {
            return None;
        }
    }
    let mut entry = StandardEntry::new(
        &py_str(row.get("id")?),
        SOURCE_HB,
        &py_str(row.get("C_STD_CODE")?),
        &py_str(row.get("C_C_NAME")?),
    );
    for (model_field, api_key) in FIELD_MAP {
        let value = row.get(api_key);
        if !is_missing_value(value) {
            let text = py_str(value.unwrap());
            match model_field {
                "std_code" => entry.set_std_code(&text),
                "name_cn" => entry.set_name_cn(&text),
                "nature" => entry.set_nature(Some(&text)),
                "issue_date" => entry.set_issue_date(Some(&text)),
                "act_date" => entry.set_act_date(Some(&text)),
                "state" => entry.set_state(Some(&text)),
                "dept" => entry.set_dept(Some(&text)),
                _ => {}
            }
        }
    }
    let mapped: Vec<&str> = FIELD_MAP.iter().map(|(_, k)| *k).collect();
    let _ = VARIANT_FIELDS;
    for (key, value) in pairs {
        if key == "id" || mapped.contains(&key.as_str()) {
            continue;
        }
        if !is_missing_value(Some(value)) && !entry.has_extra(key) {
            entry.push_extra(key.clone(), JsonValue::Str(py_str(value)));
        }
    }
    Some(entry)
}

/// 抓取 HB 列表页 → 原始 JSON 留证 + 归一化条目（失败隔离同 GB）。
pub fn fetch(
    page_size: i64,
    max_pages: i64,
    fetcher: &mut Fetcher<'_>,
    sleep_fn: &mut SleepFn<'_>,
) -> SourceResult {
    let mut entries: Vec<StandardEntry> = Vec::new();
    let mut skipped_mapping: i64 = 0;
    let mut page_metas = Vec::new();
    match fetch_pages(URL, page_size, max_pages, fetcher, sleep_fn) {
        Ok(pages) => {
            for mut page in pages {
                for row in &page.rows {
                    match map_entry(row) {
                        Some(entry) => entries.push(entry),
                        None => skipped_mapping += 1,
                    }
                }
                page.meta = page.meta_with_skipped(page_size, skipped_mapping);
                page_metas.push(page);
            }
        }
        Err(failure) => return SourceResult::failure(LIB, &failure),
    }
    SourceResult {
        lib: LIB.to_string(),
        ok: true,
        reason: None,
        error: None,
        entries,
        page_metas,
        skipped_mapping,
    }
}
