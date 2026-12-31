//! report / subscribe tests (ported from the legacy suites).

mod common;
use common::*;

use organ_core::json::JsonValue;
use standard_radar::date::Date;
use standard_radar::models::StandardEntry;
use standard_radar::report::{
    build_report_model, dedupe_events, render_html, render_markdown, DISCLAIMER, REPORT_VERSION,
};
use standard_radar::states::SOON_DAYS_DEFAULT;
use standard_radar::subscribe::{filter_entries, load_rules, match_entry, Group, Rules};
use std::collections::BTreeMap;

fn entry(sid: &str, lib: &str) -> StandardEntry {
    let mut e = StandardEntry::new(sid, lib, "GB/T 1-2026", &format!("条目{}", sid));
    e.set_nature(Some("推荐性"));
    e.set_issue_date(Some("2026-01-01"));
    e.set_act_date(Some("2027-01-01"));
    e.set_state(Some("现行"));
    if lib == "HB" {
        e.set_dept(Some("工业和信息化部"));
    }
    e
}

#[allow(clippy::too_many_arguments)]
fn event(
    ev: &str,
    sid: &str,
    source: &str,
    code: &str,
    field: Option<&str>,
    old: Option<&str>,
    new: Option<&str>,
    pr: &str,
    cr: &str,
) -> JsonValue {
    let mut pairs: Vec<(String, JsonValue)> = vec![
        ("event".into(), JsonValue::Str(ev.into())),
        ("std_id".into(), JsonValue::Str(sid.into())),
        ("source_lib".into(), JsonValue::Str(source.into())),
        ("std_code".into(), JsonValue::Str(code.into())),
        ("field".into(), old_opt(field)),
        ("old_value".into(), old_opt(old)),
        ("new_value".into(), old_opt(new)),
        ("prev_round".into(), JsonValue::Str(pr.into())),
        ("curr_round".into(), JsonValue::Str(cr.into())),
    ];
    // keep key order matching diff events_to_dicts
    JsonValue::Object(std::mem::take(&mut pairs))
}

fn old_opt(v: Option<&str>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str(s.into()),
        None => JsonValue::Null,
    }
}

fn sample_events() -> Vec<JsonValue> {
    vec![
        event(
            "new",
            "S10",
            "GB",
            "GB/T 10-2026",
            None,
            None,
            None,
            "R0001",
            "R0002",
        ),
        event(
            "field_changed",
            "S30",
            "GB",
            "GB/T 1-2026",
            Some("state"),
            Some("即将实施"),
            Some("现行"),
            "R0001",
            "R0002",
        ),
        event(
            "state_transition",
            "S30",
            "GB",
            "GB/T 1-2026",
            Some("state"),
            Some("即将实施"),
            Some("现行"),
            "R0001",
            "R0002",
        ),
        event(
            "field_changed",
            "S31",
            "GB",
            "GB/T 2-2026",
            Some("act_date"),
            Some("2026-12-01"),
            Some("2027-02-01"),
            "R0001",
            "R0002",
        ),
        event(
            "disappeared",
            "S99",
            "HB",
            "MH/T 9-2025",
            None,
            None,
            None,
            "R0001",
            "R0002",
        ),
    ]
}

fn entries_map() -> BTreeMap<String, StandardEntry> {
    let mut m = BTreeMap::new();
    let mut s10 = entry("S10", "GB");
    s10.set_std_code("GB/T 10-2026");
    s10.set_state(Some("即将实施"));
    s10.set_act_date(Some("2026-10-25"));
    let s30 = entry("S30", "GB");
    let mut s31 = entry("S31", "GB");
    s31.set_std_code("GB/T 2-2026");
    let mut s99 = entry("S99", "HB");
    s99.set_std_code("MH/T 9-2025");
    for e in [s10, s30, s31, s99] {
        m.insert(e.std_id().to_string(), e);
    }
    m
}

#[test]
fn dedupe_events_keeps_first_and_distinct_round_pairs() {
    let rows = sample_events();
    let mut with_dup = rows.clone();
    with_dup.push(rows[0].clone());
    let deduped = dedupe_events(&with_dup);
    assert_eq!(deduped.len(), rows.len());
    assert_eq!(deduped[0].get("std_id").unwrap().as_str(), Some("S10"));
    // same event on another round pair is kept
    let mut other = with_dup.clone();
    other.push(event(
        "new",
        "S10",
        "GB",
        "GB/T 10-2026",
        None,
        None,
        None,
        "R0002",
        "R0003",
    ));
    assert_eq!(dedupe_events(&other).len(), rows.len() + 1);
}

#[test]
fn model_groups_and_transition_priority() {
    let model = build_report_model(
        &sample_events(),
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.today.as_deref(), Some("2026-10-15"));
    assert_eq!(model.new_items.len(), 1);
    assert_eq!(model.new_items[0].base.std_code, "GB/T 10-2026");
    assert_eq!(model.new_items[0].prev_round.as_deref(), Some("R0001"));
    assert_eq!(model.transitions.len(), 1);
    assert_eq!(model.transitions[0].old_state, "即将实施");
    assert_eq!(model.transitions[0].new_state, "现行");
    // state change only in transitions, not duplicated in field_changes
    assert_eq!(model.field_changes.len(), 1);
    assert_eq!(model.field_changes[0].field, "act_date");
    assert_eq!(model.disappeared.len(), 1);
    // S99 is still present in the "latest" entries map here -> base comes from the entry
    assert_eq!(model.disappeared[0].base.std_code, "MH/T 9-2025");
    assert_eq!(model.disappeared[0].base.name_cn, "条目S99");
    assert_eq!(model.disappeared[0].base.source_lib, "HB");
    assert_eq!(model.disappeared[0].base.state, "现行");
    assert_eq!(model.disappeared[0].base.act_date, "2027-01-01");
    let _ = REPORT_VERSION;
}

#[test]
fn field_changed_state_without_transition_falls_back_to_field_group() {
    let rows = vec![event(
        "field_changed",
        "S30",
        "GB",
        "GB/T 1-2026",
        Some("state"),
        Some("即将实施"),
        Some("现行"),
        "R0001",
        "R0002",
    )];
    let model = build_report_model(
        &rows,
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.field_changes.len(), 1);
    assert_eq!(model.field_changes[0].field, "state");
    assert!(model.transitions.is_empty());
}

#[test]
fn state_transition_on_other_round_pair_does_not_suppress_field_change() {
    let rows = vec![
        event(
            "field_changed",
            "S30",
            "GB",
            "GB/T 1-2026",
            Some("state"),
            Some("即将实施"),
            Some("现行"),
            "R0002",
            "R0003",
        ),
        event(
            "state_transition",
            "S30",
            "GB",
            "GB/T 1-2026",
            Some("state"),
            Some("即将实施"),
            Some("现行"),
            "R0001",
            "R0002",
        ),
    ];
    let model = build_report_model(
        &rows,
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.field_changes.len(), 1);
    assert_eq!(model.transitions.len(), 1);
}

#[test]
fn countdown_group_consumes_soon_bucket_for_all_entries() {
    let model = build_report_model(
        &[],
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.countdown_items.len(), 1);
    let it = &model.countdown_items[0];
    assert_eq!(it.base.std_code, "GB/T 10-2026");
    assert_eq!(it.countdown_days, 10);
    assert!(it.soon);
    assert_eq!(it.threshold, SOON_DAYS_DEFAULT);
}

#[test]
fn today_none_does_not_read_clock_or_countdown() {
    let model = build_report_model(&[], &entries_map(), None, SOON_DAYS_DEFAULT);
    assert_eq!(model.today, None);
    assert!(model.countdown_items.is_empty());
}

#[test]
fn pending_display_for_new_items() {
    let mut e = entry("S1", "GB");
    e.set_state(None);
    e.set_act_date(None);
    let mut entries = BTreeMap::new();
    entries.insert("S1".to_string(), e);
    let rows = vec![event(
        "new",
        "S1",
        "GB",
        "GB/T 1-2026",
        None,
        None,
        None,
        "R0001",
        "R0002",
    )];
    let model = build_report_model(
        &rows,
        &entries,
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.new_items[0].base.state, "pending");
    assert_eq!(model.new_items[0].base.act_date, "pending");
}

#[test]
fn empty_model_renders_stable() {
    let model = build_report_model(
        &[],
        &BTreeMap::new(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    let md = render_markdown(&model);
    let html = render_html(&model);
    assert_eq!(md.matches("（无）").count(), 5);
    assert!(html.matches("<p class=\"empty\">（无）</p>").count() == 5);
    assert!(md.contains(DISCLAIMER));
    assert!(html.contains(DISCLAIMER));
    assert!(md.ends_with(&format!("> {}\n", DISCLAIMER)));
    assert!(html.ends_with("</body></html>"));
}

#[test]
fn markdown_and_html_share_sections_and_titles() {
    let model = build_report_model(
        &sample_events(),
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    let md = render_markdown(&model);
    let html = render_html(&model);
    for title in [
        "新增标准",
        "即将实施倒计时",
        "状态迁移",
        "字段变更",
        "消失（去抖确认）",
    ] {
        assert!(
            md.contains(&format!("## {}", title)),
            "md missing {}",
            title
        );
        assert!(
            html.contains(&format!("<h2>{}</h2>", title)),
            "html missing {}",
            title
        );
    }
    assert!(md.starts_with("# 标准变更日报\n\n基准日期：2026-10-15\n\n## 新增标准\n"));
    assert!(md.contains("| 标准号 | 名称 | 来源库 | 状态 | 实施日 |"));
    assert!(md.contains("| 标准号 | 名称 | 来源库 | 状态 | 实施日 | 剩余天数 | 提示 |"));
    assert!(md.contains("| 标准号 | 名称 | 来源库 | 状态 | 实施日 | 字段 | 旧值 | 新值 |"));
    assert!(md.contains("**≤ 30 天，尽快复核**"));
    assert!(!md.contains("| S30 |"));
    assert!(md.contains("即将实施 → 现行"));
    assert!(md.contains("---\n\n> "));
    assert!(html.starts_with("<!DOCTYPE html>\n<html lang=\"zh-CN\">"));
    assert!(html.contains("<span class=\"soon\">≤ 30 天，尽快复核</span>"));
    assert!(html.contains("<p class=\"disclaimer\">"));
}

#[test]
fn html_is_self_contained_no_external_links() {
    let model = build_report_model(
        &sample_events(),
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    let html = render_html(&model);
    assert!(!html.contains("http://") && !html.contains("https://"));
    assert!(!html.contains("<script") && !html.contains("<link"));
    assert!(html.contains("<style>"));
}

#[test]
fn html_escapes_content() {
    let mut e = entry("S1", "GB");
    e.set_name_cn("<script>alert(1)</script>");
    let mut entries = BTreeMap::new();
    entries.insert("S1".to_string(), e);
    let rows = vec![event(
        "new",
        "S1",
        "GB",
        "GB/T 1-2026",
        None,
        None,
        None,
        "R0001",
        "R0002",
    )];
    let model = build_report_model(
        &rows,
        &entries,
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    let html = render_html(&model);
    assert!(!html.contains("<script>alert"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
}

#[test]
fn renderers_are_deterministic() {
    let model = build_report_model(
        &sample_events(),
        &entries_map(),
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(render_markdown(&model), render_markdown(&model));
    assert_eq!(render_html(&model), render_html(&model));
}

#[test]
fn countdown_soon_hint_absent_when_far_away() {
    let mut e = entry("S1", "GB");
    e.set_state(Some("即将实施"));
    e.set_act_date(Some("2027-12-31"));
    let mut entries = BTreeMap::new();
    entries.insert("S1".to_string(), e);
    let model = build_report_model(
        &[],
        &entries,
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    assert_eq!(model.countdown_items.len(), 1);
    assert!(!model.countdown_items[0].soon);
    let md = render_markdown(&model);
    assert!(!md.contains("尽快复核"));
    assert!(md.contains("| 442 |  |"), "{}", md);
}

#[test]
fn countdown_items_are_ordered_by_std_id() {
    let mut entries = BTreeMap::new();
    for (sid, days) in [
        ("S9", "2026-10-20"),
        ("S1", "2026-10-25"),
        ("S5", "2026-10-18"),
    ] {
        let mut e = entry(sid, "GB");
        e.set_state(Some("即将实施"));
        e.set_act_date(Some(days));
        entries.insert(sid.to_string(), e);
    }
    let model = build_report_model(
        &[],
        &entries,
        Some(Date::new(2026, 10, 15).unwrap()),
        SOON_DAYS_DEFAULT,
    );
    let order: Vec<&str> = model
        .countdown_items
        .iter()
        .map(|i| i.base.std_code.as_str())
        .collect();
    assert_eq!(order, vec!["GB/T 1-2026", "GB/T 1-2026", "GB/T 1-2026"]);
    // entries iterated in std_id order: S1(10d), S5(3d), S9(5d)
    let codes: Vec<String> = model
        .countdown_items
        .iter()
        .map(|i| format!("{}:{}", i.base.name_cn, i.countdown_days))
        .collect();
    assert_eq!(codes, vec!["条目S1:10", "条目S5:3", "条目S9:5"]);
}

// ---------------- subscribe ----------------

const RULES_JSON: &str = r#"{
  "version": 1,
  "groups": [
    {"name": "人工智能", "keywords": ["人工智能"], "exclude": ["考试"]},
    {"name": "航空", "keywords": ["民用航空", "MH/T"]}
  ]
}"#;

fn write_rules(tmp: &std::path::Path, name: &str, text: &str) -> String {
    let p = tmp.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_string_lossy().to_string()
}

#[test]
fn load_rules_missing_file_returns_none() {
    let tmp = temp_dir("rules");
    assert!(load_rules(&tmp.join("nope.json").to_string_lossy())
        .unwrap()
        .is_none());
}

#[test]
fn load_rules_and_match_semantics() {
    let tmp = temp_dir("rules");
    let p = write_rules(&tmp, "rules.json", RULES_JSON);
    let rules = load_rules(&p).unwrap().unwrap();
    assert_eq!(rules.groups.len(), 2);
    assert_eq!(rules.groups[0].name, "人工智能");
    assert_eq!(rules.groups[0].exclude, vec!["考试".to_string()]);
    assert_eq!(rules.groups[1].exclude.len(), 0);

    let mut hit = entry("S1", "GB");
    hit.set_name_cn("人工智能术语标准");
    assert_eq!(
        match_entry(&hit, Some(&rules)),
        Some("人工智能".to_string())
    );

    let mut blocked = entry("S2", "GB");
    blocked.set_name_cn("人工智能考试大纲");
    assert_eq!(match_entry(&blocked, Some(&rules)), None);

    let mut by_code = entry("S3", "HB");
    by_code.set_std_code("MH/T 1090—2026");
    by_code.set_name_cn("某技术要求");
    assert_eq!(
        match_entry(&by_code, Some(&rules)),
        Some("航空".to_string())
    );

    let mut none_hit = entry("S4", "GB");
    none_hit.set_name_cn("纺织纤维");
    assert_eq!(match_entry(&none_hit, Some(&rules)), None);

    // hit by name containing 民用航空
    let mut by_name = entry("S5", "HB");
    by_name.set_name_cn("民用航空器维修");
    assert_eq!(
        match_entry(&by_name, Some(&rules)),
        Some("航空".to_string())
    );
}

#[test]
fn match_entry_is_stable_across_repeats() {
    let tmp = temp_dir("rules");
    let p = write_rules(&tmp, "rules.json", RULES_JSON);
    let rules = load_rules(&p).unwrap().unwrap();
    let mut a = entry("S1", "GB");
    a.set_name_cn("人工智能术语标准");
    let mut b = entry("S2", "GB");
    b.set_name_cn("人工智能考试大纲");
    let first: Vec<Option<String>> = [a.clone(), b.clone()]
        .iter()
        .map(|e| match_entry(e, Some(&rules)))
        .collect();
    for _ in 0..5 {
        let again: Vec<Option<String>> = [a.clone(), b.clone()]
            .iter()
            .map(|e| match_entry(e, Some(&rules)))
            .collect();
        assert_eq!(again, first);
    }
}

#[test]
fn empty_rules_means_all() {
    let e = entry("S1", "GB");
    assert_eq!(match_entry(&e, None), Some("全部".to_string()));
    let empty = Rules { groups: Vec::new() };
    assert_eq!(match_entry(&e, Some(&empty)), Some("全部".to_string()));
}

#[test]
fn bad_rules_raise_rule_error_with_legacy_messages() {
    let tmp = temp_dir("rules");
    let cases = [
        (
            "v2.json",
            r#"{"version": 2, "groups": []}"#,
            "订阅规则文件 version 必须为 1：2",
        ),
        (
            "groups_str.json",
            r#"{"version": 1, "groups": "not-a-list"}"#,
            "订阅规则 groups 必须为列表：'str'",
        ),
        (
            "kw_empty.json",
            r#"{"version": 1, "groups": [{"keywords": []}]}"#,
            "订阅规则第 1 组 keywords 必须为非空字符串列表",
        ),
        (
            "kw_not_str.json",
            r#"{"version": 1, "groups": [{"keywords": [1]}]}"#,
            "订阅规则第 1 组 keywords 必须为非空字符串列表",
        ),
        (
            "ex_bad.json",
            r#"{"version": 1, "groups": [{"keywords": ["ok"], "exclude": "bad"}]}"#,
            "订阅规则第 1 组 exclude 必须为字符串列表",
        ),
        (
            "grp_bad.json",
            r#"{"version": 1, "groups": [1]}"#,
            "订阅规则第 1 组必须为对象",
        ),
    ];
    for (name, text, expected) in cases {
        let p = write_rules(&tmp, name, text);
        let err = load_rules(&p).unwrap_err();
        assert_eq!(err.0, expected, "case {}", name);
    }
    let broken = write_rules(&tmp, "broken.json", "{not json");
    let err = load_rules(&broken).unwrap_err();
    assert!(err.0.starts_with("订阅规则文件不可解析（"), "{}", err.0);
    assert!(
        err.0
            .contains("JSONDecodeError('Expecting property name enclosed in double quotes"),
        "{}",
        err.0
    );
}

#[test]
fn rules_name_defaults_and_missing_version_null() {
    let tmp = temp_dir("rules");
    let p = write_rules(
        &tmp,
        "noname.json",
        r#"{"version": 1, "groups": [{"keywords": ["甲"]}]}"#,
    );
    let rules = load_rules(&p).unwrap().unwrap();
    assert_eq!(rules.groups[0].name, "订阅组1");
    let p = write_rules(&tmp, "nullver.json", r#"{"version": null, "groups": []}"#);
    let err = load_rules(&p).unwrap_err();
    assert_eq!(err.0, "订阅规则文件 version 必须为 1：None");
}

#[test]
fn example_rules_file_loads() {
    let p = repo_data().join("subscriptions.example.json");
    let rules = load_rules(&p.to_string_lossy()).unwrap().unwrap();
    assert_eq!(rules.groups.len(), 2);
    assert_eq!(rules.groups[0].name, "示例方向A");
    assert_eq!(
        rules.groups[0].keywords,
        vec!["示例词甲".to_string(), "示例词乙".to_string()]
    );
    assert_eq!(rules.groups[0].exclude, vec!["示例排除词".to_string()]);
}

#[test]
fn filter_entries_first_group_wins() {
    let rules = Rules {
        groups: vec![
            Group {
                name: "A".into(),
                keywords: vec!["人工智能".into()],
                exclude: vec![],
            },
            Group {
                name: "B".into(),
                keywords: vec!["人工智能".into()],
                exclude: vec![],
            },
        ],
    };
    let mut a = entry("S1", "GB");
    a.set_name_cn("人工智能术语");
    let b = entry("S2", "GB");
    let filtered = filter_entries(&[a, b], Some(&rules));
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].0.std_id(), "S1");
    assert_eq!(filtered[0].1, "A");
}
