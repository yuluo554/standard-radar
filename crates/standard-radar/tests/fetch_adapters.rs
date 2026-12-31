//! Adapter / fetch pipeline tests with injected fake pages (zero network).

mod common;
use common::*;

use organ_core::json::{self, JsonValue};
use standard_radar::adapters::base::{
    PageResponse, SourceFailure, MIN_INTERVAL_S, REASON_HTTP, REASON_MAPPING, REASON_PARSE,
    REASON_TIMEOUT,
};
use standard_radar::adapters::{gb, hb};
use standard_radar::cli::{run_diff, run_fetch, run_report, run_snapshot};
use standard_radar::sha256::sha256_hex;

#[derive(Clone)]
struct PageSpec {
    rows: Vec<JsonValue>,
    total: Option<JsonValue>,
    echo: Option<JsonValue>,
}

fn spec(rows: Vec<JsonValue>, total: Option<i64>, echo: Option<i64>) -> PageSpec {
    PageSpec {
        rows,
        total: total.map(JsonValue::Int),
        echo: echo.map(JsonValue::Int),
    }
}

fn jrow(pairs: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn s(v: &str) -> JsonValue {
    JsonValue::Str(v.to_string())
}

fn gb_rows() -> Vec<JsonValue> {
    (0..3)
        .map(|i| {
            jrow(vec![
                ("id", s(&format!("G{}", i))),
                ("C_STD_CODE", s(&format!("GB/T 4822{}-2026", i))),
                ("C_C_NAME", s(&format!("国标{}", i))),
                ("STD_NATURE", s("推荐性")),
                ("ISSUE_DATE", s("2026-09-28")),
                ("ACT_DATE", s("2027-04-01")),
                ("STATE", s("即将实施")),
                ("PROJECT_ID", JsonValue::Int(1017143 + i)),
            ])
        })
        .collect()
}

fn hb_rows() -> Vec<JsonValue> {
    (0..2)
        .map(|i| {
            jrow(vec![
                ("id", s(&format!("H{}", i))),
                ("C_STD_CODE", s(&format!("MH/T 109{}—2026", i))),
                ("C_C_NAME", s(&format!("行标{}", i))),
                ("CHARGE_DEPT", s("中国民用航空局")),
                ("STD_NATURE", s("推荐性")),
                ("STATE", s("现行")),
                ("STD_CODE2", s(&format!("MHT109{}—2026", i))),
            ])
        })
        .collect()
}

type Pages = Vec<Result<PageSpec, SourceFailure>>;

fn fake_fetcher(
    gb_pages: Pages,
    hb_pages: Pages,
    urls: Option<std::rc::Rc<std::cell::RefCell<Vec<String>>>>,
) -> impl FnMut(&str) -> Result<PageResponse, SourceFailure> {
    move |url: &str| {
        if let Some(u) = &urls {
            u.borrow_mut().push(url.to_string());
        }
        let page_number: i64 = url
            .split("pageNumber=")
            .nth(1)
            .and_then(|rest| rest.split('&').next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let pages = if url.contains("gbQueryPage") {
            &gb_pages
        } else {
            &hb_pages
        };
        let page = pages
            .get((page_number - 1) as usize)
            .cloned()
            .unwrap_or_else(|| Err(SourceFailure::new(REASON_PARSE, "no such fake page")));
        match page {
            Err(failure) => Err(failure),
            Ok(p) => {
                let body = JsonValue::Object(vec![
                    (
                        "total".to_string(),
                        p.total
                            .clone()
                            .unwrap_or(JsonValue::Int(p.rows.len() as i64)),
                    ),
                    (
                        "pageNumber".to_string(),
                        p.echo.clone().unwrap_or(JsonValue::Int(page_number)),
                    ),
                    ("rows".to_string(), JsonValue::Array(p.rows.clone())),
                ]);
                Ok(PageResponse {
                    raw: body.to_python().into_bytes(),
                    status: 200,
                    duration_s: 0.01,
                    data: None,
                    url: url.to_string(),
                })
            }
        }
    }
}

fn noop_sleep() -> impl FnMut(f64) {
    |_| {}
}

fn read_json(path: &std::path::Path) -> JsonValue {
    json::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn gb_mapping_frozen_v1() {
    let mut fetcher = fake_fetcher(vec![Ok(spec(gb_rows(), None, None))], vec![], None);
    let mut sleep = noop_sleep();
    let result = gb::fetch(10, 1, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.lib, "gb");
    assert_eq!(result.entries.len(), 3);
    let d = result.entries[0].to_json();
    assert_eq!(d.get("source_lib").unwrap().as_str(), Some("GB"));
    assert_eq!(d.get("std_id").unwrap().as_str(), Some("G0"));
    assert_eq!(d.get("std_code").unwrap().as_str(), Some("GB/T 48220-2026"));
    assert_eq!(d.get("name_cn").unwrap().as_str(), Some("国标0"));
    assert_eq!(d.get("dept").unwrap().as_str(), Some("pending"));
    assert_eq!(d.get("nature").unwrap().as_str(), Some("推荐性"));
    assert_eq!(d.get("issue_date").unwrap().as_str(), Some("2026-09-28"));
    assert_eq!(d.get("act_date").unwrap().as_str(), Some("2027-04-01"));
    assert_eq!(d.get("state").unwrap().as_str(), Some("即将实施"));
    let extra = d.get("extra").unwrap().as_object().unwrap();
    assert_eq!(extra.len(), 1);
    assert_eq!(extra[0].0, "PROJECT_ID");
    assert_eq!(extra[0].1.as_str(), Some("1017143")); // int -> str
    assert_eq!(result.skipped_mapping, 0);
    assert!(result.reason_codes().is_empty());
}

#[test]
fn gb_mapping_keeps_unknown_fields_and_skips_bad_rows() {
    let rows = vec![
        jrow(vec![
            ("id", s("G1")),
            ("C_STD_CODE", s("GB/T 1-2026")),
            ("C_C_NAME", s("甲")),
            ("STD_NATURE", s("")),
            ("STATE", s("现行")),
            ("UNKNOWN_FIELD", s("保留")),
            ("EMPTY_FIELD", s("")),
            ("NULL_FIELD", JsonValue::Null),
        ]),
        jrow(vec![("id", s("G2")), ("C_STD_CODE", s("GB/T 2-2026"))]), // missing C_C_NAME -> skipped
        jrow(vec![
            ("id", s("")),
            ("C_STD_CODE", s("GB/T 3-2026")),
            ("C_C_NAME", s("乙")),
        ]), // empty id -> skipped
        jrow(vec![
            ("id", JsonValue::Int(5)),
            ("C_STD_CODE", s("GB/T 4-2026")),
            ("C_C_NAME", s("丙")),
            ("STATE", JsonValue::Null),
        ]),
    ];
    let mut fetcher = fake_fetcher(vec![Ok(spec(rows, None, None))], vec![], None);
    let mut sleep = noop_sleep();
    let result = gb::fetch(10, 1, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.entries.len(), 2);
    assert_eq!(result.skipped_mapping, 2);
    assert_eq!(result.reason_codes(), vec![REASON_MAPPING.to_string()]);
    let d = result.entries[0].to_json();
    assert!(d.get("nature").unwrap().is_null()); // STD_NATURE "" -> absent -> None
    let extra_keys: Vec<String> = d
        .get("extra")
        .unwrap()
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(extra_keys, vec!["UNKNOWN_FIELD"]);
    assert_eq!(result.entries[1].std_id(), "5");
    assert_eq!(result.entries[1].state(), None);
}

#[test]
fn hb_mapping_dept_and_variants() {
    let mut fetcher = fake_fetcher(vec![], vec![Ok(spec(hb_rows(), None, None))], None);
    let mut sleep = noop_sleep();
    let result = hb::fetch(10, 1, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.entries.len(), 2);
    let d = result.entries[0].to_json();
    assert_eq!(d.get("dept").unwrap().as_str(), Some("中国民用航空局"));
    assert_eq!(d.get("source_lib").unwrap().as_str(), Some("HB"));
    let extra = d.get("extra").unwrap().as_object().unwrap();
    let m: std::collections::BTreeMap<String, String> = extra
        .iter()
        .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string()))
        .collect();
    assert_eq!(m.get("STD_CODE2").map(|x| x.as_str()), Some("MHT1090—2026"));
    assert!(!m.contains_key("CHARGE_DEPT"));
}

#[test]
fn pagination_multi_page_stops_when_total_reached() {
    let rows = gb_rows();
    let pages = vec![
        Ok(spec(rows[0..2].to_vec(), Some(3), None)),
        Ok(spec(rows[2..3].to_vec(), Some(3), None)),
    ];
    let urls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut fetcher = fake_fetcher(pages, vec![], Some(urls.clone()));
    let mut sleep = noop_sleep();
    let result = gb::fetch(2, 5, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.entries.len(), 3);
    assert_eq!(result.page_metas.len(), 2);
    let requested = urls.borrow();
    assert_eq!(requested.len(), 2);
    assert!(
        requested[0].ends_with("?pageSize=2&pageNumber=1"),
        "{}",
        requested[0]
    );
    assert!(requested[1].ends_with("?pageSize=2&pageNumber=2"));
}

#[test]
fn truncated_when_max_pages_reached() {
    let rows = gb_rows();
    let pages = vec![
        Ok(spec(rows.clone(), Some(7), None)),
        Ok(spec(rows.clone(), Some(7), None)),
    ];
    let mut fetcher = fake_fetcher(pages, vec![], None);
    let mut sleep = noop_sleep();
    let result = gb::fetch(3, 2, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.page_metas.len(), 2);
    let last = &result.page_metas[1];
    assert!(last.truncated);
    assert_eq!(
        last.truncated_reason.as_deref(),
        Some("max-pages 上限 2：total=7，已取 6 条，非全量")
    );
    let m = last.meta_with_skipped(3, 0);
    assert_eq!(m.get("truncated").unwrap().as_bool(), Some(true));
    assert_eq!(
        m.get("truncated_reason").unwrap().as_str(),
        Some("max-pages 上限 2：total=7，已取 6 条，非全量")
    );
    assert_eq!(
        m.get("count_reconciliation")
            .unwrap()
            .get("rows_match_expectation")
            .unwrap()
            .as_bool(),
        Some(true)
    );
    assert!(m
        .get("param_echo")
        .unwrap()
        .get("pageSize_echoed")
        .unwrap()
        .is_null());
    let sum = result.to_json();
    assert_eq!(sum.get("truncated").unwrap().as_bool(), Some(true));
}

#[test]
fn echo_mismatch_is_parse_failure() {
    let mut fetcher = fake_fetcher(vec![Ok(spec(gb_rows(), None, Some(99)))], vec![], None);
    let mut sleep = noop_sleep();
    let result = gb::fetch(3, 1, &mut fetcher, &mut sleep);
    assert!(!result.ok);
    assert_eq!(result.reason.as_deref(), Some(REASON_PARSE));
    let err = result.error.unwrap();
    assert!(
        err.starts_with("参数回读不一致：请求 pageNumber=1，响应回显 99（"),
        "{}",
        err
    );
    assert!(result.entries.is_empty());
    assert!(result.page_metas.is_empty());
}

#[test]
fn run_fetch_success_writes_raw_meta_and_round_meta() {
    let tmp = temp_dir("fetch");
    let store = tmp.join("store");
    let mut fetcher = fake_fetcher(
        vec![Ok(spec(gb_rows(), None, None))],
        vec![Ok(spec(hb_rows(), None, None))],
        None,
    );
    let mut sleep = noop_sleep();
    let mut out = String::new();
    let mut err = String::new();
    let code = run_fetch(
        &store,
        "both",
        3,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0, "{}", err);
    assert!(
        out.contains("[fetch] gb: ok entries=3 pages=1\n"),
        "{}",
        out
    );
    assert!(
        out.contains("[fetch] hb: ok entries=2 pages=1\n"),
        "{}",
        out
    );
    assert!(
        out.contains("[fetch] 留证目录: ") && out.contains("(round R0001)"),
        "{}",
        out
    );
    let rd = store.join("raw").join("R0001");
    for name in [
        "gb-p1.json",
        "hb-p1.json",
        "gb-p1.meta.json",
        "hb-p1.meta.json",
        "round-meta.json",
    ] {
        assert!(rd.join(name).is_file(), "missing {}", name);
    }
    let meta = read_json(&rd.join("gb-p1.meta.json"));
    let keys: Vec<String> = meta
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            "page_number",
            "url",
            "params",
            "http_status",
            "duration_s",
            "bytes",
            "sha256",
            "api_total",
            "count_reconciliation",
            "truncated",
            "truncated_reason",
            "param_echo",
            "skipped_mapping",
            "asset",
            "source_lib",
            "round_id",
            "captured_at",
            "raw_file"
        ]
    );
    assert_eq!(meta.get("asset").unwrap().as_str(), Some("raw-capture"));
    assert_eq!(meta.get("source_lib").unwrap().as_str(), Some("GB"));
    assert_eq!(meta.get("round_id").unwrap().as_str(), Some("R0001"));
    assert_eq!(
        meta.get("raw_file").unwrap().as_str(),
        Some("store/raw/R0001/gb-p1.json")
    );
    assert_eq!(
        meta.get("count_reconciliation")
            .unwrap()
            .get("api_total")
            .unwrap()
            .as_i64(),
        Some(3)
    );
    assert_eq!(
        meta.get("param_echo")
            .unwrap()
            .get("pageNumber_ok")
            .unwrap()
            .as_bool(),
        Some(true)
    );
    assert!(meta
        .get("param_echo")
        .unwrap()
        .get("pageSize_echoed")
        .unwrap()
        .is_null());
    let raw_bytes = std::fs::read(rd.join("gb-p1.json")).unwrap();
    assert_eq!(
        meta.get("bytes").unwrap().as_i64(),
        Some(raw_bytes.len() as i64)
    );
    assert_eq!(
        meta.get("sha256").unwrap().as_str(),
        Some(sha256_hex(&raw_bytes).as_str())
    );
    let round_meta = read_json(&rd.join("round-meta.json"));
    let rkeys: Vec<String> = round_meta
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        rkeys,
        vec!["asset", "round_id", "params", "captured_at", "sources"]
    );
    let params = round_meta.get("params").unwrap();
    assert_eq!(params.get("page_size").unwrap().as_i64(), Some(3));
    assert_eq!(params.get("max_pages").unwrap().as_i64(), Some(1));
    assert_eq!(params.get("source").unwrap().as_str(), Some("both"));
    let sources = round_meta.get("sources").unwrap();
    let skeys: Vec<String> = sources
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(skeys, vec!["gb", "hb"]);
    assert_eq!(
        sources
            .get("hb")
            .unwrap()
            .get("entry_count")
            .unwrap()
            .as_i64(),
        Some(2)
    );
    assert_eq!(
        sources.get("gb").unwrap().get("ok").unwrap().as_bool(),
        Some(true)
    );
}

#[test]
fn run_fetch_isolates_single_lib_failure_and_increments_rounds() {
    let tmp = temp_dir("fetchfail");
    let store = tmp.join("store");
    let mut fetcher = fake_fetcher(
        vec![Err(SourceFailure::new(REASON_TIMEOUT, "timed out"))],
        vec![Ok(spec(hb_rows(), None, None))],
        None,
    );
    let mut sleep = noop_sleep();
    let mut out = String::new();
    let mut err = String::new();
    let code = run_fetch(
        &store,
        "both",
        2,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0, "{}", err);
    assert!(
        out.contains("[fetch] gb: FAIL(timeout) entries=- pages=-\n"),
        "{}",
        out
    );
    assert!(out.contains("[fetch] hb: ok entries=2 pages=1\n"));
    let rd = store.join("raw").join("R0001");
    assert!(!rd.join("gb-p1.json").exists());
    assert!(rd.join("hb-p1.json").is_file());
    let round_meta = read_json(&rd.join("round-meta.json"));
    let gb_src = round_meta.get("sources").unwrap().get("gb").unwrap();
    assert_eq!(gb_src.get("ok").unwrap().as_bool(), Some(false));
    assert_eq!(gb_src.get("reason").unwrap().as_str(), Some(REASON_TIMEOUT));
    assert_eq!(gb_src.get("error").unwrap().as_str(), Some("timed out"));
    assert_eq!(
        gb_src
            .get("reason_codes")
            .unwrap()
            .get_idx(0)
            .unwrap()
            .as_str(),
        Some(REASON_TIMEOUT)
    );
    assert!(gb_src.get("truncated").unwrap().is_null());
    assert_eq!(
        round_meta
            .get("sources")
            .unwrap()
            .get("hb")
            .unwrap()
            .get("ok")
            .unwrap()
            .as_bool(),
        Some(true)
    );

    // http error on one lib
    let mut fetcher = fake_fetcher(
        vec![Ok(spec(gb_rows(), None, None))],
        vec![Err(SourceFailure::new(REASON_HTTP, "HTTP 503: url"))],
        None,
    );
    let mut out = String::new();
    let code = run_fetch(
        &store,
        "both",
        2,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    assert!(out.contains("[fetch] hb: FAIL(http_status)"));
    assert!(store.join("raw").join("R0002").join("gb-p1.json").is_file());

    // both fail -> exit 1 and stderr note
    let mut fetcher = fake_fetcher(
        vec![Err(SourceFailure::new(REASON_TIMEOUT, "t"))],
        vec![Err(SourceFailure::new(REASON_TIMEOUT, "t"))],
        None,
    );
    let mut out = String::new();
    let mut err = String::new();
    let code = run_fetch(
        &store,
        "both",
        2,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 1);
    assert_eq!(err, "两库全部失败，本轮无产出。\n");
    assert!(store.join("raw").join("R0003").is_dir());
    assert!(store
        .join("raw")
        .join("R0003")
        .join("round-meta.json")
        .is_file());
}

#[test]
fn run_fetch_source_single_lib_round_meta_lists_one_source() {
    let tmp = temp_dir("fetchgb");
    let store = tmp.join("store");
    let mut fetcher = fake_fetcher(vec![Ok(spec(gb_rows(), None, None))], vec![], None);
    let mut sleep = noop_sleep();
    let mut out = String::new();
    let mut err = String::new();
    let code = run_fetch(
        &store,
        "gb",
        3,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    let round_meta = read_json(&store.join("raw").join("R0001").join("round-meta.json"));
    let sources = round_meta.get("sources").unwrap();
    assert_eq!(sources.as_object().unwrap().len(), 1);
    assert_eq!(
        round_meta
            .get("params")
            .unwrap()
            .get("source")
            .unwrap()
            .as_str(),
        Some("gb")
    );
    assert_eq!(
        sources
            .get("gb")
            .unwrap()
            .get("skipped_mapping")
            .unwrap()
            .as_i64(),
        Some(0)
    );
    assert_eq!(
        sources.get("gb").unwrap().get("pages").unwrap().as_i64(),
        Some(1)
    );
}

#[test]
fn sleep_is_called_between_pages_with_min_interval() {
    let rows = gb_rows();
    let pages = vec![
        Ok(spec(rows[0..2].to_vec(), Some(3), None)),
        Ok(spec(rows[2..3].to_vec(), Some(3), None)),
    ];
    let mut fetcher = fake_fetcher(pages, vec![], None);
    let calls = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let calls2 = calls.clone();
    let mut sleep = move |secs: f64| calls2.borrow_mut().push(secs);
    let result = gb::fetch(2, 5, &mut fetcher, &mut sleep);
    assert!(result.ok);
    assert_eq!(result.page_metas.len(), 2);
    assert_eq!(*calls.borrow(), vec![MIN_INTERVAL_S]);
}

#[test]
fn full_pipeline_with_injected_pages_two_rounds() {
    let tmp = temp_dir("pipeline");
    let store = tmp.join("store");
    let mut sleep = noop_sleep();

    // round 1: two GB rows
    let r1_rows = vec![
        jrow(vec![
            ("id", s("P1")),
            ("C_STD_CODE", s("GB/T 70001-2026")),
            ("C_C_NAME", s("流水线条目一")),
            ("STD_NATURE", s("推荐性")),
            ("ISSUE_DATE", s("2026-01-01")),
            ("ACT_DATE", s("2026-12-31")),
            ("STATE", s("即将实施")),
        ]),
        jrow(vec![
            ("id", s("P2")),
            ("C_STD_CODE", s("GB/T 70002-2026")),
            ("C_C_NAME", s("流水线条目二")),
            ("STATE", s("现行")),
        ]),
    ];
    let mut out = String::new();
    let mut err = String::new();
    let mut fetcher = fake_fetcher(vec![Ok(spec(r1_rows, None, None))], vec![], None);
    let code = run_fetch(
        &store,
        "gb",
        10,
        1,
        &mut fetcher,
        &mut sleep,
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0, "{}", err);
    assert_eq!(run_snapshot(&store, None, &mut out, &mut err), 0, "{}", err);
    // first round is the baseline: diff produces no events
    let mut diff_out = String::new();
    let code = run_diff(&store, None, None, &mut diff_out, &mut err);
    assert_eq!(code, 0, "{}", err);
    assert!(diff_out.contains("仅一轮快照（R0001）：首轮建立基线"));

    // round 2: P1 changes state, P2 disappears (first missing round), P3 is new
    let r2_rows = vec![
        jrow(vec![
            ("id", s("P3")),
            ("C_STD_CODE", s("GB/T 70003-2026")),
            ("C_C_NAME", s("流水线新增条目")),
            ("STATE", s("即将实施")),
            ("ACT_DATE", s("2026-12-20")),
        ]),
        jrow(vec![
            ("id", s("P1")),
            ("C_STD_CODE", s("GB/T 70001-2026")),
            ("C_C_NAME", s("流水线条目一")),
            ("STD_NATURE", s("推荐性")),
            ("ISSUE_DATE", s("2026-01-01")),
            ("ACT_DATE", s("2026-12-31")),
            ("STATE", s("现行")),
        ]),
    ];
    let mut fetcher = fake_fetcher(vec![Ok(spec(r2_rows.clone(), None, None))], vec![], None);
    assert_eq!(
        run_fetch(
            &store,
            "gb",
            10,
            1,
            &mut fetcher,
            &mut sleep,
            &mut out,
            &mut err
        ),
        0
    );
    assert_eq!(run_snapshot(&store, None, &mut out, &mut err), 0, "{}", err);
    let mut diff_out = String::new();
    let code = run_diff(&store, None, None, &mut diff_out, &mut err);
    assert_eq!(code, 0, "{}", err);
    assert!(
        diff_out.contains("[diff] new P3 (GB) R0001 -> R0002"),
        "{}",
        diff_out
    );
    assert!(
        diff_out.contains("[diff] field_changed P1 state: 即将实施 -> 现行 (R0001 -> R0002)"),
        "{}",
        diff_out
    );
    assert!(
        diff_out.contains("[diff] state_transition P1 (GB) 即将实施 -> 现行 (R0001 -> R0002)"),
        "{}",
        diff_out
    );
    assert!(!diff_out.contains("disappeared"), "{}", diff_out); // P2 missing only 1 round (debounce)

    // round 3: P2 still missing -> disappeared confirmed
    let mut fetcher = fake_fetcher(vec![Ok(spec(r2_rows.clone(), None, None))], vec![], None);
    assert_eq!(
        run_fetch(
            &store,
            "gb",
            10,
            1,
            &mut fetcher,
            &mut sleep,
            &mut out,
            &mut err
        ),
        0
    );
    assert_eq!(run_snapshot(&store, None, &mut out, &mut err), 0, "{}", err);
    let mut diff3 = String::new();
    assert_eq!(
        run_diff(&store, None, None, &mut diff3, &mut err),
        0,
        "{}",
        err
    );
    assert!(
        diff3.contains("[diff] disappeared P2 (GB) R0002 -> R0003"),
        "{}",
        diff3
    );

    // report from the event stream
    let out_dir = tmp.join("reports");
    let mut rep_out = String::new();
    let code = run_report(
        &store,
        "both",
        Some(&out_dir.to_string_lossy()),
        None,
        Some(standard_radar::date::Date::new(2026, 12, 31).unwrap()),
        &mut rep_out,
        &mut err,
    );
    assert_eq!(code, 0, "{}", err);
    assert!(
        rep_out.contains("[report] 分组：新增 1 / 倒计时 "),
        "{}",
        rep_out
    );
    assert!(
        rep_out.contains(" / 状态迁移 1 / 字段变更 0 / 消失 1（快照轮 R0003）"),
        "{}",
        rep_out
    );
    let md = std::fs::read_to_string(out_dir.join("standard-report.md")).unwrap();
    assert!(md.contains("流水线新增条目"));
    assert!(md.contains("即将实施 → 现行"));
    // disappeared entry is not in the latest snapshot -> falls back to event std_code + pending fields
    assert!(
        md.contains("| GB/T 70002-2026 | pending | GB | pending | pending |"),
        "{}",
        md
    );
    assert!(md.contains("基准日期：2026-12-31"));
    // countdown includes P3 (2026-12-20) and excludes P1 (现行)
    assert!(md.contains("| GB/T 70003-2026 | 流水线新增条目 | GB | 即将实施 | 2026-12-20 | -11 | **≤ 30 天，尽快复核** |"));
}

#[test]
fn snapshot_maps_generated_pages_and_skips_bad_rows() {
    let tmp = temp_dir("genraw");
    let store = tmp.join("store");
    let raw = store.join("raw").join("R0001");
    std::fs::create_dir_all(&raw).unwrap();
    let pages = [
        (
            "gb-p1.json",
            r#"{"total": 5, "pageNumber": 1, "rows": [
                {"id": "G1", "C_STD_CODE": "GB/T 90001-2026", "C_C_NAME": "生成页条目一", "STD_NATURE": "推荐性", "ISSUE_DATE": "2026-09-01", "ACT_DATE": "2027-01-01", "STATE": "即将实施", "PROJECT_ID": 123},
                {"id": "G2", "C_STD_CODE": "GB/T 90002-2026", "C_C_NAME": "生成页条目二", "STD_NATURE": "", "STATE": "现行", "UNKNOWN_FIELD": "保留", "EMPTY_FIELD": ""}
            ]}"#,
        ),
        (
            "gb-p2.json",
            r#"{"total": 5, "pageNumber": 2, "rows": [
                {"id": "G3", "C_STD_CODE": "GB/T 90003-2026", "C_C_NAME": "生成页条目三"},
                {"id": "G4", "C_STD_CODE": "GB/T 90004-2026"},
                {"id": "", "C_STD_CODE": "GB/T 90005-2026", "C_C_NAME": "空 id"}
            ]}"#,
        ),
        (
            "hb-p1.json",
            r#"{"total": 2, "pageNumber": 1, "rows": [
                {"id": 77, "C_STD_CODE": "MH/T 90010—2026", "C_C_NAME": "生成行标一", "CHARGE_DEPT": "中国民用航空局", "STD_NATURE": "推荐性", "STATE": "现行", "STD_CODE2": "MHT90010—2026", "STD_CODE5": "变体五"},
                {"id": "H2", "C_STD_CODE": "", "C_C_NAME": "空标准号"}
            ]}"#,
        ),
    ];
    for (name, body) in pages {
        std::fs::write(raw.join(name), body.as_bytes()).unwrap();
    }
    let mut out = String::new();
    let mut err = String::new();
    let code = run_snapshot(&store, None, &mut out, &mut err);
    assert_eq!(code, 0, "{}", err);
    assert_eq!(
        out,
        format!(
            "[snapshot] R0001: entries=4 skipped_mapping=3 -> {}\n",
            store.join("snapshots").join("R0001.json").display()
        )
    );
    let doc = read_json(&store.join("snapshots").join("R0001.json"));
    let entries = doc.get("entries").unwrap().as_array().unwrap();
    assert_eq!(entries.len(), 4);
    // order: gb pages first (G1, G2, G3), then hb (id 77)
    let ids: Vec<&str> = entries
        .iter()
        .map(|e| e.get("std_id").unwrap().as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["G1", "G2", "G3", "77"]);
    assert_eq!(entries[0].get("dept").unwrap().as_str(), Some("pending"));
    let extra0 = entries[0].get("extra").unwrap().as_object().unwrap();
    assert_eq!(extra0[0].0, "PROJECT_ID");
    assert_eq!(extra0[0].1.as_str(), Some("123"));
    assert!(entries[1].get("nature").unwrap().is_null());
    let extra1 = entries[1].get("extra").unwrap().as_object().unwrap();
    assert_eq!(extra1.len(), 1);
    assert_eq!(extra1[0].0, "UNKNOWN_FIELD");
    assert_eq!(
        entries[3].get("dept").unwrap().as_str(),
        Some("中国民用航空局")
    );
    let extra3 = entries[3].get("extra").unwrap().as_object().unwrap();
    let keys3: Vec<&str> = extra3.iter().map(|(k, _)| k.as_str()).collect();
    assert_eq!(keys3, vec!["STD_CODE2", "STD_CODE5"]);
    let meta = doc.get("meta").unwrap();
    assert_eq!(meta.get("skipped_mapping").unwrap().as_i64(), Some(3));
    let pf: Vec<&str> = meta
        .get("page_files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(pf, vec!["gb-p1.json", "gb-p2.json", "hb-p1.json"]);
}
