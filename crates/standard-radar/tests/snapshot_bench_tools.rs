//! snapshot / benchmark / tools(ledger, benchmark tool) tests.

mod common;
use common::*;

use organ_core::json;
use standard_radar::benchmark::{compute_benchmark, event_key};
use standard_radar::models::StandardEntry;
use standard_radar::snapshot::{
    append_events, entries_by_id, init_store, load_round, load_rounds, next_round_id, read_events,
    save_round, snapshot_path,
};
use standard_radar::tools::ledger::{rebuild_at, verify_at};

fn entry(sid: &str) -> StandardEntry {
    let mut e = StandardEntry::new(sid, "GB", "GB/T 1-2026", &format!("条目{}", sid));
    e.set_nature(Some("推荐性"));
    e.set_issue_date(Some("2026-01-01"));
    e.set_act_date(Some("2027-01-01"));
    e.set_state(Some("现行"));
    e
}

#[test]
fn init_store_creates_layout_and_meta_once() {
    let tmp = temp_dir("store").join("store");
    init_store(&tmp).unwrap();
    assert!(tmp.join("snapshots").is_dir());
    assert!(tmp.join("events").is_dir());
    assert!(tmp.join("raw").is_dir());
    let meta = json::parse(&std::fs::read_to_string(tmp.join("meta.json")).unwrap()).unwrap();
    let keys: Vec<String> = meta
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(keys, vec!["store_version", "schema_version", "note"]);
    assert_eq!(meta.get("store_version").unwrap().as_i64(), Some(1));
    assert_eq!(meta.get("schema_version").unwrap().as_i64(), Some(1));
    // idempotent: meta not overwritten
    std::fs::write(tmp.join("meta.json"), b"{\"custom\": true}").unwrap();
    init_store(&tmp).unwrap();
    assert_eq!(
        std::fs::read(tmp.join("meta.json")).unwrap(),
        b"{\"custom\": true}"
    );
}

#[test]
fn next_round_id_scans_snapshots_and_raw() {
    let tmp = temp_dir("next");
    init_store(&tmp).unwrap();
    assert_eq!(next_round_id(&tmp), "R0001");
    std::fs::create_dir_all(tmp.join("raw").join("R0002")).unwrap();
    assert_eq!(next_round_id(&tmp), "R0003");
    std::fs::write(tmp.join("snapshots").join("R0007.json"), b"{}").unwrap();
    assert_eq!(next_round_id(&tmp), "R0008");
    std::fs::write(tmp.join("snapshots").join("junk.json"), b"{}").unwrap();
    std::fs::write(tmp.join("snapshots").join("Rxx.json"), b"{}").unwrap();
    assert_eq!(next_round_id(&tmp), "R0008");
    assert_eq!(
        snapshot_path(&tmp, "R0008"),
        tmp.join("snapshots").join("R0008.json")
    );
}

#[test]
fn save_and_load_round_roundtrip_byte_stable() {
    let tmp = temp_dir("round");
    let entries = vec![entry("S2"), entry("S1")];
    let meta = json::parse(r#"{"source":"test","n":1}"#).unwrap();
    let path = save_round(&tmp, "R0001", &entries, Some(&meta)).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(!bytes.contains(&b'\r'));
    assert!(bytes.ends_with(b"\n"));
    let doc = json::parse(std::str::from_utf8(&bytes).unwrap()).unwrap();
    let keys: Vec<String> = doc
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            "schema_version",
            "meta",
            "round_id",
            "entry_count",
            "entries"
        ]
    );
    assert_eq!(doc.get("entry_count").unwrap().as_i64(), Some(2));
    let (loaded, loaded_meta) = load_round(&tmp, "R0001").unwrap();
    assert_eq!(loaded, entries);
    assert_eq!(loaded_meta, meta);
    // same input -> same bytes
    let tmp2 = temp_dir("round2");
    let path2 = save_round(&tmp2, "R0001", &entries, Some(&meta)).unwrap();
    assert_eq!(
        std::fs::read(&path).unwrap(),
        std::fs::read(&path2).unwrap()
    );
    // default meta when None
    let tmp3 = temp_dir("round3");
    let p3 = save_round(&tmp3, "R0001", &entries, None).unwrap();
    let d3 = json::parse(&std::fs::read_to_string(&p3).unwrap()).unwrap();
    assert_eq!(d3.get("meta").unwrap().as_object().unwrap().len(), 0);
}

#[test]
fn save_round_refuses_to_overwrite() {
    let tmp = temp_dir("overwrite");
    save_round(&tmp, "R0001", &[entry("S1")], None).unwrap();
    let err = save_round(&tmp, "R0001", &[entry("S2")], None).unwrap_err();
    assert!(err.0.starts_with("轮次已存在，不可覆盖："), "{}", err.0);
    assert!(err.0.contains("R0001.json"));
}

#[test]
fn load_round_error_paths() {
    let tmp = temp_dir("loaderr");
    let err = load_round(&tmp, "R0001").unwrap_err();
    assert!(err.0.starts_with("快照轮次不存在："), "{}", err.0);

    std::fs::create_dir_all(tmp.join("snapshots")).unwrap();
    std::fs::write(tmp.join("snapshots").join("R0001.json"), b"{oops").unwrap();
    let err = load_round(&tmp, "R0001").unwrap_err();
    assert!(err.0.starts_with("快照文件不可解析（"), "{}", err.0);
    assert!(
        err.0
            .contains("JSONDecodeError('Expecting property name enclosed in double quotes"),
        "{}",
        err.0
    );

    std::fs::write(
        tmp.join("snapshots").join("R0002.json"),
        br#"{"schema_version": 2, "entries": []}"#,
    )
    .unwrap();
    let err = load_round(&tmp, "R0002").unwrap_err();
    assert!(
        err.0.starts_with("快照 schema 版本不符：期望 1，文件 2（"),
        "{}",
        err.0
    );

    std::fs::write(tmp.join("snapshots").join("R0003.json"), b"[1, 2]").unwrap();
    let err = load_round(&tmp, "R0003").unwrap_err();
    assert!(
        err.0.contains("快照 schema 版本不符：期望 1，文件 None（"),
        "{}",
        err.0
    );

    std::fs::write(
        tmp.join("snapshots").join("R0004.json"),
        br#"{"schema_version": 1, "entries": [{"std_code": "x"}]}"#,
    )
    .unwrap();
    let err = load_round(&tmp, "R0004").unwrap_err();
    assert!(err.0.contains("快照条目结构损坏（"), "{}", err.0);
    assert!(err.0.ends_with("KeyError('std_id')"), "{}", err.0);
}

#[test]
fn load_rounds_sorted_and_filters_names() {
    let tmp = temp_dir("rounds");
    save_round(&tmp, "R0002", &[entry("S2")], None).unwrap();
    save_round(&tmp, "R0001", &[entry("S1")], None).unwrap();
    std::fs::write(tmp.join("snapshots").join("notes.json"), b"{}").unwrap();
    std::fs::write(tmp.join("snapshots").join("Rxxxx.json"), b"{}").unwrap();
    std::fs::write(tmp.join("snapshots").join("R0003.txt"), b"{}").unwrap();
    let rounds = load_rounds(&tmp).unwrap();
    let ids: Vec<&str> = rounds.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(ids, vec!["R0001", "R0002"]);
    assert_eq!(rounds[0].1[0].std_id(), "S1");
    // empty store -> empty list (no error)
    let empty = temp_dir("empty");
    assert!(load_rounds(&empty).unwrap().is_empty());
}

#[test]
fn entries_by_id_rejects_duplicates() {
    let entries = vec![entry("S1"), entry("S1")];
    let err = entries_by_id(&entries).unwrap_err();
    assert_eq!(err.0, "std_id 重复（快照损坏）：S1");
    let map = entries_by_id(&[entry("S2"), entry("S1")]).unwrap();
    let keys: Vec<&String> = map.keys().collect();
    assert_eq!(keys, vec!["S1", "S2"]);
}

#[test]
fn events_append_only_and_read_filter() {
    let tmp = temp_dir("store").join("store");
    assert_eq!(append_events(&tmp, &[]).unwrap(), 0);
    assert!(!tmp.join("events").join("events.jsonl").exists());
    let row1 = json::parse(r#"{"event":"new","std_id":"S1","source_lib":"GB","std_code":"GB/T 1-2026","field":null,"old_value":null,"new_value":null,"prev_round":"R1","curr_round":"R2"}"#).unwrap();
    let row2 = json::parse(r#"{"event":"disappeared","std_id":"S2","source_lib":"HB","std_code":"HB 2-2026","field":null,"old_value":null,"new_value":null,"prev_round":"R1","curr_round":"R2"}"#).unwrap();
    assert_eq!(append_events(&tmp, std::slice::from_ref(&row1)).unwrap(), 1);
    let line = std::fs::read_to_string(tmp.join("events").join("events.jsonl")).unwrap();
    assert_eq!(line, "{\"event\": \"new\", \"std_id\": \"S1\", \"source_lib\": \"GB\", \"std_code\": \"GB/T 1-2026\", \"field\": null, \"old_value\": null, \"new_value\": null, \"prev_round\": \"R1\", \"curr_round\": \"R2\"}\n");
    assert_eq!(
        append_events(&tmp, &[row1.clone(), row2.clone()]).unwrap(),
        2
    );
    let all = read_events(&tmp, None).unwrap();
    assert_eq!(all.len(), 3);
    let only_s2 = read_events(&tmp, Some("S2")).unwrap();
    assert_eq!(only_s2.len(), 1);
    assert_eq!(
        only_s2[0].get("event").unwrap().as_str(),
        Some("disappeared")
    );
    // missing events file -> empty list
    let empty = temp_dir("noevents");
    assert!(read_events(&empty, None).unwrap().is_empty());
    // blank lines and CRLF are tolerated
    std::fs::create_dir_all(tmp.join("events")).unwrap();
    let f = tmp.join("events").join("events.jsonl");
    let mut text = std::fs::read_to_string(&f).unwrap();
    text.push_str("\r\n   \r\n");
    std::fs::write(&f, text).unwrap();
    assert_eq!(read_events(&tmp, None).unwrap().len(), 3);
}

// ---------------- benchmark ----------------

#[test]
fn benchmark_matches_truth_metrics() {
    let result = compute_benchmark(None, None).unwrap();
    assert_eq!(
        result.get("truth_id").unwrap().as_str(),
        Some("truth-radar-v1")
    );
    let t = result.get("total").unwrap();
    assert_eq!(t.get("expected").unwrap().as_i64(), Some(17));
    assert_eq!(t.get("matched").unwrap().as_i64(), Some(17));
    assert_eq!(t.get("false_positives").unwrap().as_i64(), Some(0));
    assert_eq!(t.get("detection_rate").unwrap().as_f64(), Some(1.0));
    let by = result.get("by_event_type").unwrap();
    let types: Vec<&str> = by
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.as_str())
        .collect();
    assert_eq!(types, vec!["disappeared", "field_changed", "new"]);
    assert_eq!(
        by.get("new").unwrap().get("expected").unwrap().as_i64(),
        Some(5)
    );
    assert_eq!(
        by.get("field_changed")
            .unwrap()
            .get("expected")
            .unwrap()
            .as_i64(),
        Some(8)
    );
    assert_eq!(
        by.get("disappeared")
            .unwrap()
            .get("expected")
            .unwrap()
            .as_i64(),
        Some(4)
    );
    for (_k, b) in by.as_object().unwrap() {
        assert_eq!(b.get("detection_rate").unwrap().as_f64(), Some(1.0));
        assert_eq!(b.get("false_positives").unwrap().as_i64(), Some(0));
    }
    let scenarios = result.get("scenarios").unwrap().as_array().unwrap();
    let rows: Vec<(String, i64, i64, i64, i64)> = scenarios
        .iter()
        .map(|s| {
            (
                s.get("scenario").unwrap().as_str().unwrap().to_string(),
                s.get("expected").unwrap().as_i64().unwrap(),
                s.get("matched").unwrap().as_i64().unwrap(),
                s.get("missing").unwrap().as_i64().unwrap(),
                s.get("extra").unwrap().as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        vec![
            ("baseline-no-events".into(), 0, 0, 0, 0),
            ("r1-to-r2".into(), 7, 7, 0, 0),
            ("r2-to-r3".into(), 2, 2, 0, 0),
            ("r1-to-r3-span".into(), 8, 8, 0, 0),
        ]
    );
    assert_eq!(rows.iter().map(|r| r.1).sum::<i64>(), 17);
    // serialized float looks like Python 1.0
    let json_text = result.to_python();
    assert!(
        json_text.contains("\"detection_rate\": 1.0"),
        "{}",
        json_text
    );
    let total_keys: Vec<String> = t
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        total_keys,
        vec!["expected", "matched", "false_positives", "detection_rate"]
    );
    let top_keys: Vec<String> = result
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        top_keys,
        vec!["truth_id", "scenarios", "by_event_type", "total"]
    );
}

#[test]
fn benchmark_missing_files_is_error() {
    assert!(compute_benchmark(Some(std::path::Path::new("no-such-truth.json")), None).is_err());
}

#[test]
fn event_key_treats_absent_and_null_alike() {
    let a = json::parse(r#"{"event":"new","std_id":"S1"}"#).unwrap();
    let b = json::parse(
        r#"{"event":"new","std_id":"S1","field":null,"old_value":null,"new_value":null}"#,
    )
    .unwrap();
    assert_eq!(event_key(&a), event_key(&b));
    let c = json::parse(r#"{"event":"new","std_id":"S2"}"#).unwrap();
    assert_ne!(event_key(&a), event_key(&c));
}

#[test]
fn benchmark_tool_json_matches_compute_and_check_passes() {
    let mut out = String::new();
    let mut err = String::new();
    let code = standard_radar::tools::benchmark_tool::run(&["--json".into()], &mut out, &mut err);
    assert_eq!(code, 0);
    let expected = compute_benchmark(None, None).unwrap();
    assert_eq!(out, format!("{}\n", expected.to_python()));
    out.clear();
    let code = standard_radar::tools::benchmark_tool::run(&["--check".into()], &mut out, &mut err);
    assert_eq!(code, 0);
    assert!(out.contains("真值基准（truth-radar-v1）"));
    assert!(
        out.contains("  new                     5        5       100.0%        0"),
        "{}",
        out
    );
    assert!(
        out.contains("  汇总                     17       17       100.0%        0"),
        "{}",
        out
    );
    assert!(
        out.ends_with("基准守门通过：检出率 100%、误报 0。\n"),
        "{}",
        out
    );
    out.clear();
    let code = standard_radar::tools::benchmark_tool::run(
        &["--json".into(), "--check".into()],
        &mut out,
        &mut err,
    );
    assert_eq!(code, 0);
    assert!(out.ends_with("基准守门通过：检出率 100%、误报 0。\n"));
    out.clear();
    let code = standard_radar::tools::benchmark_tool::run(&["--bogus".into()], &mut out, &mut err);
    assert_eq!(code, 2);
    assert!(err.contains("unrecognized arguments: --bogus"));
}

// ---------------- ledger ----------------

#[test]
fn ledger_verify_on_repo_data_passes() {
    let mut out = String::new();
    let code = verify_at(&repo_data(), &mut out);
    assert_eq!(code, 0, "{}", out);
    assert_eq!(out, "台账校验通过：14 个资产 sha256 复算一致\n");
}

#[test]
fn ledger_detects_tamper_and_missing_and_rebuild_reproduces() {
    let tmp = temp_dir("ledger");
    let data = tmp.join("data");
    copy_tree(&repo_data(), &data);
    let mut out = String::new();
    assert_eq!(verify_at(&data, &mut out), 0, "{}", out);
    assert!(out.contains("台账校验通过：14 个资产"));

    // tamper one byte
    let target = data.join("fixtures").join("truth-radar-v1.json");
    let mut bytes = std::fs::read(&target).unwrap();
    bytes.push(b' ');
    std::fs::write(&target, &bytes).unwrap();
    out.clear();
    assert_eq!(verify_at(&data, &mut out), 1);
    assert!(
        out.contains("[fail] sha256 不一致: fixtures/truth-radar-v1.json ("),
        "{}",
        out
    );
    assert!(
        out.ends_with("台账校验失败：1 个问题（冻结半区字节漂移或台账过期）\n"),
        "{}",
        out
    );

    // rebuild fixes the ledger and reproduces repo ledger byte-for-byte
    out.clear();
    assert_eq!(rebuild_at(&data, &mut out), 0);
    assert_eq!(out, "台账重建：14 个资产 → data/assets-ledger.csv\n");
    let rebuilt = std::fs::read(data.join("assets-ledger.csv")).unwrap();
    let repo_ledger = std::fs::read(repo_data().join("assets-ledger.csv")).unwrap();
    assert_ne!(rebuilt, repo_ledger); // the tampered file has a different sha/size now
                                      // restore the tampered file -> rebuild -> identical to repo ledger
    let mut original = bytes.clone();
    original.pop();
    std::fs::write(&target, &original).unwrap();
    out.clear();
    assert_eq!(rebuild_at(&data, &mut out), 0);
    assert_eq!(
        std::fs::read(data.join("assets-ledger.csv")).unwrap(),
        repo_ledger
    );
    out.clear();
    assert_eq!(verify_at(&data, &mut out), 0, "{}", out);

    // missing file registered in ledger
    std::fs::remove_file(&target).unwrap();
    out.clear();
    assert_eq!(verify_at(&data, &mut out), 1);
    assert!(
        out.contains("[fail] 台账登记但文件缺失: fixtures/truth-radar-v1.json"),
        "{}",
        out
    );

    // missing ledger file
    std::fs::remove_file(data.join("assets-ledger.csv")).unwrap();
    out.clear();
    assert_eq!(verify_at(&data, &mut out), 1);
    assert_eq!(
        out,
        "台账不存在：assets-ledger.csv（先运行 --update 重建）\n"
    );
}
