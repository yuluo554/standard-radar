//! GB 国标库适配器（字段映射冻结 v1：dept 恒 pending，PROJECT_ID 进 extra）。

use crate::adapters::base::{
    fetch_pages, is_missing_value, Fetcher, SleepFn, SourceResult, GB_LIST_URL,
};
use crate::models::{StandardEntry, PENDING, SOURCE_GB};
use organ_core::json::{py_str, JsonValue};

pub const LIB: &str = "gb";
pub const URL: &str = GB_LIST_URL;

pub const FIELD_MAP: [(&str, &str); 6] = [
    ("std_code", "C_STD_CODE"),
    ("name_cn", "C_C_NAME"),
    ("nature", "STD_NATURE"),
    ("issue_date", "ISSUE_DATE"),
    ("act_date", "ACT_DATE"),
    ("state", "STATE"),
];
pub const REQUIRED_KEYS: [&str; 3] = ["id", "C_STD_CODE", "C_C_NAME"];
pub const EXTRA_FIELDS: [&str; 1] = ["PROJECT_ID"];

pub fn map_entry(row: &JsonValue) -> Option<StandardEntry> {
    let pairs = row.as_object()?;
    for key in REQUIRED_KEYS {
        if is_missing_value(row.get(key)) {
            return None;
        }
    }
    let mut entry = StandardEntry::new(
        &py_str(row.get("id")?),
        SOURCE_GB,
        &py_str(row.get("C_STD_CODE")?),
        &py_str(row.get("C_C_NAME")?),
    );
    entry.set_dept(Some(PENDING));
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
                _ => {}
            }
        }
    }
    for k in EXTRA_FIELDS {
        let value = row.get(k);
        if !is_missing_value(value) {
            entry.push_extra(k.to_string(), JsonValue::Str(py_str(value.unwrap())));
        }
    }
    let mapped: Vec<&str> = FIELD_MAP.iter().map(|(_, k)| *k).collect();
    for (key, value) in pairs {
        if key == "id" || EXTRA_FIELDS.contains(&key.as_str()) || mapped.contains(&key.as_str()) {
            continue;
        }
        if !is_missing_value(Some(value)) && !entry.has_extra(key) {
            entry.push_extra(key.clone(), JsonValue::Str(py_str(value)));
        }
    }
    Some(entry)
}

/// 抓取 GB 列表页 → 原始 JSON 留证 + 归一化条目（失败单列原因码）。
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
