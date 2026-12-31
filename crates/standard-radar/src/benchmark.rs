//! 真值基准套件（benchmark）：逐场景实算事件与期望事件按事件键对齐。

use crate::diffing::{diff_rounds, diff_rounds_span, events_to_json, DiffEvent};
use crate::models::StandardEntry;
use crate::paths::data_root;
use organ_core::json::{self, py_str, JsonValue};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

pub const SEQUENCE: [&str; 3] = ["R1", "R2", "R3"];

type EventKey = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

fn opt_key(v: Option<&JsonValue>) -> Option<String> {
    match v {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::Str(s)) => Some(s.clone()),
        Some(o) => Some(py_str(o)),
    }
}

/// 事件对齐键：(event, std_id, field, old_value, new_value)。
pub fn event_key(row: &JsonValue) -> EventKey {
    (
        opt_key(row.get("event")),
        opt_key(row.get("std_id")),
        opt_key(row.get("field")),
        opt_key(row.get("old_value")),
        opt_key(row.get("new_value")),
    )
}

fn load_round_doc(rounds_dir: &Path, rnd: &str) -> Result<JsonValue, String> {
    let path = rounds_dir.join(format!("{}.json", rnd));
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {}", path.display(), e))?;
    json::parse(&text).map_err(|e| format!("{}: {}", path.display(), e))
}

fn by_id_from_doc(doc: &JsonValue) -> Result<BTreeMap<String, StandardEntry>, String> {
    let entries = doc
        .get("entries")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "round doc missing entries".to_string())?;
    let mut out = BTreeMap::new();
    for item in entries {
        let e = StandardEntry::from_json(item)?;
        out.insert(e.std_id().to_string(), e);
    }
    Ok(out)
}

fn scenario_rounds(scenario: &JsonValue) -> Vec<String> {
    scenario
        .get("rounds")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn actual_events(
    scenario: &JsonValue,
    rounds_dir: &Path,
    cache: &mut BTreeMap<String, BTreeMap<String, StandardEntry>>,
) -> Result<Vec<JsonValue>, String> {
    let scenario_name = scenario
        .get("scenario")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let rounds = scenario_rounds(scenario);
    let mut load = |rnd: &str| -> Result<BTreeMap<String, StandardEntry>, String> {
        if let Some(hit) = cache.get(rnd) {
            return Ok(hit.clone());
        }
        let doc = load_round_doc(rounds_dir, rnd)?;
        let map = by_id_from_doc(&doc)?;
        cache.insert(rnd.to_string(), map.clone());
        Ok(map)
    };
    if scenario_name.ends_with("-span") {
        let first = load(&rounds[0])?;
        let last = load(&rounds[1])?;
        let events: Vec<DiffEvent> = diff_rounds_span(
            &first,
            &last,
            Some(rounds[0].as_str()),
            Some(rounds[1].as_str()),
        );
        return Ok(events_to_json(&events));
    }
    let mut seq_maps: Vec<BTreeMap<String, StandardEntry>> = Vec::new();
    for rnd in SEQUENCE {
        seq_maps.push(load(rnd)?);
    }
    let seq_ids: Vec<String> = SEQUENCE.iter().map(|s| s.to_string()).collect();
    let all_events = diff_rounds(&seq_maps, Some(&seq_ids))?;
    let wanted_prev = rounds.first().cloned().unwrap_or_default();
    let wanted_curr = rounds.last().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for ev in events_to_json(&all_events) {
        let pr = ev.get("prev_round").and_then(|v| v.as_str()).unwrap_or("");
        let cr = ev.get("curr_round").and_then(|v| v.as_str()).unwrap_or("");
        if cr == wanted_curr && pr == wanted_prev {
            out.push(ev);
        }
    }
    Ok(out)
}

/// 真值基准 → 指标（分事件类型 + 汇总；纯计算，无网络无时钟）。
pub fn compute_benchmark(
    truth_path: Option<&Path>,
    rounds_dir: Option<&Path>,
) -> Result<JsonValue, String> {
    let root = data_root();
    let truth_path: PathBuf = match truth_path {
        Some(p) => p.to_path_buf(),
        None => root.join("fixtures").join("truth-radar-v1.json"),
    };
    let rounds_dir: PathBuf = match rounds_dir {
        Some(p) => p.to_path_buf(),
        None => root.join("snapshots").join("pairs").join("rounds"),
    };
    let text = std::fs::read_to_string(&truth_path)
        .map_err(|e| format!("{}: {}", truth_path.display(), e))?;
    let doc = json::parse(&text).map_err(|e| format!("{}: {}", truth_path.display(), e))?;

    let mut scenario_rows: Vec<JsonValue> = Vec::new();
    let mut by_type: BTreeMap<String, (i64, i64, i64)> = BTreeMap::new();
    let mut total_expected: i64 = 0;
    let mut total_matched: i64 = 0;
    let mut total_fp: i64 = 0;
    let mut cache: BTreeMap<String, BTreeMap<String, StandardEntry>> = BTreeMap::new();

    let scenarios = doc
        .get("scenarios")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "truth doc missing scenarios".to_string())?;
    for scenario in scenarios {
        let expected_events: Vec<JsonValue> = scenario
            .get("expected_events")
            .and_then(|v| v.as_array())
            .map(|a| a.to_vec())
            .unwrap_or_default();
        let actual = actual_events(scenario, &rounds_dir, &mut cache)?;
        let exp_keys: Vec<EventKey> = expected_events.iter().map(event_key).collect();
        let act_keys: Vec<EventKey> = actual.iter().map(event_key).collect();
        let act_set: HashSet<&EventKey> = act_keys.iter().collect();
        let exp_set: HashSet<&EventKey> = exp_keys.iter().collect();
        let matched: i64 = exp_keys.iter().filter(|k| act_set.contains(*k)).count() as i64;
        let missing = exp_keys.len() as i64 - matched;
        let extra_keys: Vec<&EventKey> =
            act_keys.iter().filter(|k| !exp_set.contains(*k)).collect();
        let extra = extra_keys.len() as i64;
        let scenario_name = scenario
            .get("scenario")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        scenario_rows.push(JsonValue::Object(vec![
            ("scenario".into(), JsonValue::Str(scenario_name)),
            (
                "expected".into(),
                JsonValue::Int(expected_events.len() as i64),
            ),
            ("matched".into(), JsonValue::Int(matched)),
            ("missing".into(), JsonValue::Int(missing)),
            ("extra".into(), JsonValue::Int(extra)),
        ]));
        for exp in &expected_events {
            let etype = opt_key(exp.get("event")).unwrap_or_default();
            let bucket = by_type.entry(etype).or_insert((0, 0, 0));
            bucket.0 += 1;
            if act_set.contains(&event_key(exp)) {
                bucket.1 += 1;
            }
        }
        for (a, k) in actual.iter().zip(act_keys.iter()) {
            if exp_set.contains(k) {
                continue;
            }
            let etype = opt_key(a.get("event")).unwrap_or_default();
            let bucket = by_type.entry(etype).or_insert((0, 0, 0));
            bucket.2 += 1;
        }
        total_expected += expected_events.len() as i64;
        total_matched += matched;
        total_fp += extra;
    }

    let mut by_type_json: Vec<(String, JsonValue)> = Vec::new();
    for (etype, (expected, matched, fp)) in by_type.iter() {
        let rate = if *expected > 0 {
            *matched as f64 / *expected as f64
        } else {
            1.0
        };
        by_type_json.push((
            etype.clone(),
            JsonValue::Object(vec![
                ("expected".into(), JsonValue::Int(*expected)),
                ("matched".into(), JsonValue::Int(*matched)),
                ("false_positives".into(), JsonValue::Int(*fp)),
                ("detection_rate".into(), JsonValue::Float(rate)),
            ]),
        ));
    }
    let total_rate = if total_expected > 0 {
        total_matched as f64 / total_expected as f64
    } else {
        1.0
    };
    let truth_id = doc
        .get("truth_id")
        .cloned()
        .unwrap_or(JsonValue::Str(String::new()));
    Ok(JsonValue::Object(vec![
        ("truth_id".into(), truth_id),
        ("scenarios".into(), JsonValue::Array(scenario_rows)),
        ("by_event_type".into(), JsonValue::Object(by_type_json)),
        (
            "total".into(),
            JsonValue::Object(vec![
                ("expected".into(), JsonValue::Int(total_expected)),
                ("matched".into(), JsonValue::Int(total_matched)),
                ("false_positives".into(), JsonValue::Int(total_fp)),
                ("detection_rate".into(), JsonValue::Float(total_rate)),
            ]),
        ),
    ]))
}
