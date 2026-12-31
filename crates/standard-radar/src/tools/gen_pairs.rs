//! 确定性生成预置快照对与真值标注（`gen-pairs` 子命令；等价 legacy tools/gen_snapshot_pairs.py）。

use super::gen_pairs_data::*;
use crate::paths::data_root;
use crate::sha256::sha256_hex;
use organ_core::json::JsonValue;
use std::collections::BTreeMap;

fn opt_str(v: Option<&'static str>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str(s.to_string()),
        None => JsonValue::Null,
    }
}

fn build_entry(spec: &EntrySpec, rnd: &str) -> JsonValue {
    let r = spec
        .rounds
        .iter()
        .find(|r| r.round == rnd)
        .expect("round spec present");
    JsonValue::Object(vec![
        ("std_id".into(), JsonValue::Str(spec.std_id.to_string())),
        ("source_lib".into(), JsonValue::Str(spec.lib.to_string())),
        ("std_code".into(), JsonValue::Str(r.std_code.to_string())),
        ("name_cn".into(), JsonValue::Str(r.name_cn.to_string())),
        ("nature".into(), opt_str(r.nature)),
        ("issue_date".into(), opt_str(r.issue_date)),
        ("act_date".into(), opt_str(r.act_date)),
        ("state".into(), JsonValue::Str(r.state.to_string())),
        ("dept".into(), opt_str(r.dept)),
        ("extra".into(), JsonValue::Object(Vec::new())),
    ])
}

fn round_order(rnd: &str) -> &'static [&'static str] {
    match rnd {
        "R1" => ROUND_ORDER_R1,
        "R2" => ROUND_ORDER_R2,
        _ => ROUND_ORDER_R3,
    }
}

fn round_meta(rnd: &str) -> (&'static str, &'static str, &'static str) {
    match rnd {
        "R1" => ROUND_META_R1,
        "R2" => ROUND_META_R2,
        _ => ROUND_META_R3,
    }
}

fn build_round_document(rnd: &str) -> JsonValue {
    let (rid, captured, kind) = round_meta(rnd);
    let entries: Vec<JsonValue> = round_order(rnd)
        .iter()
        .map(|sid| {
            let spec = ENTRIES
                .iter()
                .find(|e| e.std_id == *sid)
                .expect("entry spec present");
            build_entry(spec, rnd)
        })
        .collect();
    JsonValue::Object(vec![
        ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
        (
            "sample_note".into(),
            JsonValue::Str(SAMPLE_NOTE.to_string()),
        ),
        (
            "meta".into(),
            JsonValue::Object(vec![
                ("round_id".into(), JsonValue::Str(rid.to_string())),
                ("captured_date".into(), JsonValue::Str(captured.to_string())),
                ("kind".into(), JsonValue::Str(kind.to_string())),
            ]),
        ),
        ("entries".into(), JsonValue::Array(entries)),
    ])
}

fn entry_count_per_round(rounds: &[&str]) -> JsonValue {
    JsonValue::Object(
        rounds
            .iter()
            .map(|r| (r.to_string(), JsonValue::Int(round_order(r).len() as i64)))
            .collect(),
    )
}

fn build_pair_view() -> JsonValue {
    let rounds = ["R1", "R2"];
    JsonValue::Object(vec![
        ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
        (
            "sample_note".into(),
            JsonValue::Str(SAMPLE_NOTE.to_string()),
        ),
        ("pair_id".into(), JsonValue::Str("R1-R2".into())),
        (
            "rounds".into(),
            JsonValue::Array(
                rounds
                    .iter()
                    .map(|r| JsonValue::Str(r.to_string()))
                    .collect(),
            ),
        ),
        (
            "entry_count_per_round".into(),
            entry_count_per_round(&rounds),
        ),
    ])
}

fn build_sequence_view() -> JsonValue {
    let rounds = ["R1", "R2", "R3"];
    JsonValue::Object(vec![
        ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
        ("sample_note".into(), JsonValue::Str(SAMPLE_NOTE.to_string())),
        ("sequence_id".into(), JsonValue::Str("R1-R2-R3".into())),
        (
            "rounds".into(),
            JsonValue::Array(rounds.iter().map(|r| JsonValue::Str(r.to_string())).collect()),
        ),
        (
            "debounce_note".into(),
            JsonValue::Str("去抖用例（MISSING_DEBOUNCE=2）需三轮序列表达：S20/S21 于 R2 起缺失，R3 确认；S12 于 R3 缺失仅 1 轮不报".into()),
        ),
        ("entry_count_per_round".into(), entry_count_per_round(&rounds)),
    ])
}

fn build_fixture_document() -> JsonValue {
    let scenarios: Vec<JsonValue> = FIXTURES
        .iter()
        .map(|sc| {
            let expected: Vec<JsonValue> = sc
                .expected_events
                .iter()
                .map(|ev| {
                    let mut obj = JsonValue::Object(vec![
                        ("event".into(), JsonValue::Str(ev.event.to_string())),
                        ("std_id".into(), JsonValue::Str(ev.std_id.to_string())),
                    ]);
                    if let Some(f) = ev.field {
                        obj.set("field", JsonValue::Str(f.to_string()));
                    }
                    if let Some(v) = ev.old_value {
                        obj.set("old_value", JsonValue::Str(v.to_string()));
                    }
                    if let Some(v) = ev.new_value {
                        obj.set("new_value", JsonValue::Str(v.to_string()));
                    }
                    obj
                })
                .collect();
            JsonValue::Object(vec![
                ("scenario".into(), JsonValue::Str(sc.scenario.to_string())),
                (
                    "description".into(),
                    JsonValue::Str(sc.description.to_string()),
                ),
                (
                    "rounds".into(),
                    JsonValue::Array(
                        sc.rounds
                            .iter()
                            .map(|r| JsonValue::Str(r.to_string()))
                            .collect(),
                    ),
                ),
                ("expected_events".into(), JsonValue::Array(expected)),
                ("notes".into(), JsonValue::Str(sc.notes.to_string())),
            ])
        })
        .collect();
    JsonValue::Object(vec![
        ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
        (
            "sample_note".into(),
            JsonValue::Str(SAMPLE_NOTE.to_string()),
        ),
        ("truth_id".into(), JsonValue::Str("truth-radar-v1".into())),
        (
            "rounds_dir".into(),
            JsonValue::Str("data/snapshots/pairs/rounds".into()),
        ),
        (
            "input_refs".into(),
            JsonValue::Array(vec![
                JsonValue::Str("rounds/R1.json".into()),
                JsonValue::Str("rounds/R2.json".into()),
                JsonValue::Str("rounds/R3.json".into()),
            ]),
        ),
        (
            "event_types".into(),
            JsonValue::Array(vec![
                JsonValue::Str("new".into()),
                JsonValue::Str("field_changed".into()),
                JsonValue::Str("disappeared".into()),
            ]),
        ),
        ("debounce".into(), JsonValue::Int(2)),
        ("first_round_baseline".into(), JsonValue::Bool(true)),
        ("scenarios".into(), JsonValue::Array(scenarios)),
    ])
}

fn render(obj: &JsonValue) -> Vec<u8> {
    let mut text = obj.to_python();
    text.push('\n');
    text.into_bytes()
}

/// 全部产物 → {相对路径: 字节}（生成器唯一事实源）。
pub fn collect_outputs() -> BTreeMap<String, Vec<u8>> {
    let mut outputs: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    for rnd in ["R1", "R2", "R3"] {
        outputs.insert(
            format!("data/snapshots/pairs/rounds/{}.json", rnd),
            render(&build_round_document(rnd)),
        );
    }
    outputs.insert(
        "data/snapshots/pairs/pair/R1-R2.json".into(),
        render(&build_pair_view()),
    );
    outputs.insert(
        "data/snapshots/pairs/pair/R1-R2-R3.json".into(),
        render(&build_sequence_view()),
    );
    outputs.insert(
        "data/fixtures/truth-radar-v1.json".into(),
        render(&build_fixture_document()),
    );
    outputs
}

pub fn run(args: &[String], out: &mut String, err: &mut String) -> i32 {
    let mut check = false;
    for a in args {
        match a.as_str() {
            "--check" => check = true,
            "-h" | "--help" => {
                out.push_str("usage: standard-radar gen-pairs [-h] [--check]\n");
                return 0;
            }
            other => {
                err.push_str(&format!(
                    "standard-radar gen-pairs: error: unrecognized arguments: {}\n",
                    other
                ));
                return 2;
            }
        }
    }
    let root = data_root()
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    run_with_root(&root, check, out, err)
}

/// 生成/校验核心（指定仓库根；供 CLI 与测试共用）。
pub fn run_with_root(
    root: &std::path::Path,
    check: bool,
    out: &mut String,
    err: &mut String,
) -> i32 {
    let outputs = collect_outputs();
    if check {
        let mut missing: Vec<String> = Vec::new();
        let mut mismatches: Vec<String> = Vec::new();
        for (rel, expected) in outputs.iter() {
            let path = root.join(rel);
            if !path.is_file() {
                missing.push(rel.clone());
                continue;
            }
            let actual = std::fs::read(&path).unwrap_or_default();
            if actual != *expected {
                let a = sha256_hex(&actual);
                let b = sha256_hex(expected);
                mismatches.push(format!(
                    "{} (disk sha256={}, regen sha256={})",
                    rel,
                    &a[..12],
                    &b[..12]
                ));
            }
        }
        if !missing.is_empty() || !mismatches.is_empty() {
            for rel in &missing {
                out.push_str(&format!("[missing] {}\n", rel));
            }
            for m in &mismatches {
                out.push_str(&format!("[mismatch] {}\n", m));
            }
            out.push_str(
                "--check 失败：落盘文件与确定性再生成不一致（禁止手改冻结件；请用生成器重建）\n",
            );
            return 1;
        }
        out.push_str(&format!("--check 通过：{} 个文件位级一致\n", outputs.len()));
        return 0;
    }
    for (rel, bytes) in outputs.iter() {
        let path = root.join(rel);
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Err(e) = std::fs::write(&path, bytes) {
            err.push_str(&format!("{}\n", e));
            return 1;
        }
        let digest = sha256_hex(bytes);
        out.push_str(&format!(
            "[write] {} ({} bytes, sha256={})\n",
            rel,
            bytes.len(),
            &digest[..12]
        ));
    }
    out.push_str(&format!("生成完成：{} 个文件\n", outputs.len()));
    0
}
