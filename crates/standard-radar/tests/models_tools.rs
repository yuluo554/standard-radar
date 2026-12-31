//! Models / formatting / sha256 / date / tool-level unit tests.

mod common;
use common::*;

use organ_core::json::{self, JsonValue};
use standard_radar::date::{local_now_parts, local_timestamp, today_local, Date};
use standard_radar::models::{StandardEntry, EVENT_NEW, PENDING};
use standard_radar::pyfmt::{dumps_default, html_escape, pad_left, pad_right};
use standard_radar::sha256::sha256_hex;

#[test]
fn sha256_known_vectors() {
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn dumps_default_matches_python_json_dumps() {
    let v = json::parse(r#"{"a":1,"b":[true,null,"中\"x"],"f":1.5,"e":{}}"#).unwrap();
    assert_eq!(
        dumps_default(&v),
        "{\"a\": 1, \"b\": [true, null, \"中\\\"x\"], \"f\": 1.5, \"e\": {}}"
    );
}

#[test]
fn padding_counts_code_points() {
    assert_eq!(pad_right("事件类型", 16), "事件类型            ");
    assert_eq!(pad_right("事件类型", 16).chars().count(), 16);
    assert_eq!(pad_left("期望", 8), "      期望");
    assert_eq!(pad_left("abc", 2), "abc");
}

#[test]
fn html_escape_quote_true() {
    assert_eq!(
        html_escape("<a href=\"x\">&'</a>"),
        "&lt;a href=&quot;x&quot;&gt;&amp;&#x27;&lt;/a&gt;"
    );
}

#[test]
fn date_roundtrip_and_validation() {
    let d = Date::new(2026, 12, 31).unwrap();
    assert_eq!(d.isoformat(), "2026-12-31");
    assert_eq!(Date::from_days(d.days()), d);
    assert_eq!(Date::new(2026, 2, 29), None);
    assert_eq!(Date::new(2024, 2, 29).unwrap().isoformat(), "2024-02-29");
    assert_eq!(Date::new(2026, 13, 1), None);
    assert_eq!(Date::new(2026, 4, 31), None);
    assert_eq!(Date::new(2026, 4, 30).unwrap().isoformat(), "2026-04-30");
    assert_eq!(Date::new(1970, 1, 1).unwrap().days(), 0);
    assert_eq!(Date::from_days(0).isoformat(), "1970-01-01");
}

#[test]
fn local_now_parts_is_sane() {
    let (y, m, d, h, mi, s, off) = local_now_parts();
    assert!(Date::new(y, m, d).is_some());
    assert!(h < 24 && mi < 60 && s < 60);
    assert!(off.abs() <= 14 * 60);
    let ts = local_timestamp();
    assert_eq!(ts.len(), 24);
    assert_eq!(&ts[4..5], "-");
    assert_eq!(&ts[10..11], "T");
    assert!(today_local().isoformat().len() == 10);
}

#[test]
fn entry_getters_setters_and_json_roundtrip() {
    let mut e = StandardEntry::new("S1", "GB", "GB/T 1-2026", "名称");
    assert_eq!(e.std_id(), "S1");
    assert_eq!(e.source_lib(), "GB");
    assert_eq!(e.std_code(), "GB/T 1-2026");
    assert_eq!(e.name_cn(), "名称");
    assert_eq!(e.nature(), None);
    assert_eq!(e.state(), None);
    assert_eq!(e.extra().len(), 0);
    e.set_nature(Some("推荐性"));
    e.set_state(Some("即将实施"));
    e.set_act_date(Some("2027-01-01"));
    e.set_issue_date(Some("2026-01-01"));
    e.set_dept(Some("标准委"));
    e.push_extra("PROJECT_ID".into(), JsonValue::Str("42".into()));
    assert!(e.has_extra("PROJECT_ID"));
    assert_eq!(e.extra_len(), 1);
    e.set_name_cn("改名");
    e.set_std_code("GB/T 2-2026");
    e.set_source_lib("HB");
    assert_eq!(e.name_cn(), "改名");
    assert_eq!(e.std_code(), "GB/T 2-2026");
    assert_eq!(e.source_lib(), "HB");
    assert_eq!(e.dept(), Some("标准委"));
    let j = e.to_json();
    let keys: Vec<String> = j
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            "std_id",
            "source_lib",
            "std_code",
            "name_cn",
            "nature",
            "issue_date",
            "act_date",
            "state",
            "dept",
            "extra"
        ]
    );
    let back = StandardEntry::from_json(&j).unwrap();
    assert_eq!(back, e);
    e.set_dept(None);
    assert_eq!(back.dept(), Some("标准委"));
}

#[test]
fn entry_long_fields_spill_out_of_inline_buffer() {
    let long_name = "标准".repeat(80);
    let mut e = StandardEntry::new("S1", "GB", "GB/T 1-2026", &long_name);
    e.set_state(Some("即将实施"));
    e.set_nature(Some("推荐性"));
    assert_eq!(e.name_cn(), long_name);
    assert_eq!(e.state(), Some("即将实施"));
    let j = e.to_json();
    let back = StandardEntry::from_json(&j).unwrap();
    assert_eq!(back.name_cn(), long_name);
    assert_eq!(back, e);
    assert!(e.same_content(&back));
}

#[test]
fn entry_none_vs_empty_string_are_distinct() {
    let mut a = StandardEntry::new("S1", "GB", "X", "N");
    let mut b = StandardEntry::new("S1", "GB", "X", "N");
    a.set_state(None);
    b.set_state(Some(""));
    assert_ne!(a.state(), b.state());
    assert!(!a.same_content(&b));
    let mut c = StandardEntry::new("S1", "GB", "X", "N");
    c.set_state(None);
    assert!(a.same_content(&c));
}

#[test]
fn entry_from_json_errors_match_python_repr_shape() {
    let missing =
        StandardEntry::from_json(&json::parse(r#"{"std_code":"x"}"#).unwrap()).unwrap_err();
    assert_eq!(missing, "KeyError('std_id')");
    let not_obj = StandardEntry::from_json(&json::parse("[1]").unwrap()).unwrap_err();
    assert_eq!(not_obj, "TypeError(\"'list' object is not subscriptable\")");
    let num_std_id = StandardEntry::from_json(
        &json::parse(r#"{"std_id":123,"source_lib":"GB","std_code":"X","name_cn":"N"}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(num_std_id.std_id(), "123");
    let extra_null = StandardEntry::from_json(
        &json::parse(
            r#"{"std_id":"s","source_lib":"GB","std_code":"X","name_cn":"N","extra":null}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(extra_null.extra().len(), 0);
}

#[test]
fn entry_constants() {
    assert_eq!(PENDING, "pending");
    assert_eq!(EVENT_NEW, "new");
}

#[test]
fn gen_pairs_check_passes_on_repo_data() {
    let mut out = String::new();
    let mut err = String::new();
    let root = repo_data().parent().unwrap().to_path_buf();
    let code = standard_radar::tools::gen_pairs::run_with_root(&root, true, &mut out, &mut err);
    assert_eq!(code, 0, "out={} err={}", out, err);
    assert_eq!(out, "--check 通过：6 个文件位级一致\n");
}

#[test]
fn gen_pairs_write_reproduces_frozen_bytes_in_temp_tree() {
    let tmp = temp_dir("genpairs");
    let data = repo_data();
    // copy only the 6 generated files' directory tree (data/snapshots/pairs, data/fixtures)
    copy_tree(
        &data.join("snapshots").join("pairs"),
        &tmp.join("data").join("snapshots").join("pairs"),
    );
    copy_tree(&data.join("fixtures"), &tmp.join("data").join("fixtures"));
    // overwrite one file with garbage -> --check must report a mismatch and exit 1
    std::fs::write(
        tmp.join("data")
            .join("fixtures")
            .join("truth-radar-v1.json"),
        b"{}",
    )
    .unwrap();
    let mut out = String::new();
    let mut err = String::new();
    let code = standard_radar::tools::gen_pairs::run_with_root(&tmp, true, &mut out, &mut err);
    assert_eq!(code, 1);
    assert!(
        out.contains("[mismatch] data/fixtures/truth-radar-v1.json"),
        "{}",
        out
    );
    assert!(out.contains("--check 失败"), "{}", out);
    // remove one file -> --check must report missing
    std::fs::remove_file(
        tmp.join("data")
            .join("snapshots")
            .join("pairs")
            .join("pair")
            .join("R1-R2.json"),
    )
    .unwrap();
    out.clear();
    let code = standard_radar::tools::gen_pairs::run_with_root(&tmp, true, &mut out, &mut err);
    assert_eq!(code, 1);
    assert!(
        out.contains("[missing] data/snapshots/pairs/pair/R1-R2.json"),
        "{}",
        out
    );
    // regenerate: exit 0 and every file byte-equal to the repo data
    out.clear();
    let code = standard_radar::tools::gen_pairs::run_with_root(&tmp, false, &mut out, &mut err);
    assert_eq!(code, 0, "{} {}", out, err);
    assert!(out.contains("生成完成：6 个文件"), "{}", out);
    for rel in [
        "data/fixtures/truth-radar-v1.json",
        "data/snapshots/pairs/pair/R1-R2.json",
        "data/snapshots/pairs/pair/R1-R2-R3.json",
        "data/snapshots/pairs/rounds/R1.json",
        "data/snapshots/pairs/rounds/R2.json",
        "data/snapshots/pairs/rounds/R3.json",
    ] {
        let regen = std::fs::read(tmp.join(rel)).unwrap();
        let frozen = std::fs::read(repo_data().parent().unwrap().join(rel)).unwrap();
        assert_eq!(regen, frozen, "regen mismatch for {}", rel);
    }
    out.clear();
    let code = standard_radar::tools::gen_pairs::run_with_root(&tmp, true, &mut out, &mut err);
    assert_eq!(code, 0, "{}", out);
}
