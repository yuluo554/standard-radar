//! diffing / states / stdno unit tests (ported from the legacy suites).

mod common;
use common::*;

use organ_core::json::{self, JsonValue};
use standard_radar::date::Date;
use standard_radar::diffing::{
    diff_entries, diff_entries_sorted, diff_rounds, diff_rounds_sorted, diff_rounds_span,
    diff_span_sorted, events_to_json, InlineStr, MissingTracker, DIFF_FIELDS, MISSING_DEBOUNCE,
};
use standard_radar::models::{StandardEntry, EVENT_DISAPPEARED, EVENT_FIELD_CHANGED, EVENT_NEW};
use standard_radar::states::{
    countdown_days, parse_date, soon_bucket, state_transitions, StateMap, SOON_DAYS_DEFAULT,
};
use standard_radar::stdno::{latest_of, normalize, parse_all, parse_stdno, version_series};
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

fn by_id(entries: Vec<StandardEntry>) -> BTreeMap<String, StandardEntry> {
    let mut m = BTreeMap::new();
    for e in entries {
        m.insert(e.std_id().to_string(), e);
    }
    m
}

fn sorted(entries: Vec<StandardEntry>) -> Vec<StandardEntry> {
    let mut v = entries;
    v.sort_by(|a, b| a.std_id().cmp(b.std_id()));
    v
}

// ---------------- diffing (K4 / K5 / whitelist / pending) ----------------

#[test]
fn first_round_produces_no_new_events() {
    let entries = vec![entry("S01", "GB"), entry("S02", "HB")];
    let mut tracker = MissingTracker::new();
    let curr = by_id(entries);
    let events = diff_entries(&BTreeMap::new(), &curr, None, None, false, &mut tracker);
    assert!(events.is_empty());
}

#[test]
fn single_round_is_baseline_no_events() {
    assert!(
        diff_rounds(&[by_id(vec![entry("S01", "GB"), entry("S02", "HB")])], None)
            .unwrap()
            .is_empty()
    );
    let empty: Vec<BTreeMap<String, StandardEntry>> = Vec::new();
    assert!(diff_rounds(&empty, None).unwrap().is_empty());
}

#[test]
fn entry_in_second_round_reports_new() {
    let rounds = vec![
        by_id(vec![entry("S01", "GB")]),
        by_id(vec![entry("S01", "GB"), entry("S02", "HB")]),
    ];
    let ids = vec!["R0001".to_string(), "R0002".to_string()];
    let events = diff_rounds(&rounds, Some(&ids)).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, EVENT_NEW);
    assert_eq!(events[0].std_id.as_str(), "S02");
    assert_eq!(events[0].prev_round.as_deref(), Some("R0001"));
    assert_eq!(events[0].curr_round.as_deref(), Some("R0002"));
    assert_eq!(events[0].field, None);
    assert_eq!(events[0].old_value, None);
    assert_eq!(events[0].source_lib.as_str(), "HB");
    assert_eq!(events[0].std_code.as_str(), "GB/T 1-2026");
}

#[test]
fn one_round_missing_is_not_reported() {
    let prev = by_id(vec![entry("S20", "GB")]);
    let mut tracker = MissingTracker::new();
    let events = diff_entries(
        &prev,
        &BTreeMap::new(),
        Some("R1"),
        Some("R2"),
        true,
        &mut tracker,
    );
    assert!(events.is_empty());
    assert_eq!(tracker.missing.get("S20"), Some(&1));
    assert_eq!(MISSING_DEBOUNCE, 2);
}

#[test]
fn two_rounds_missing_is_reported_and_counter_cleared() {
    let mut tracker = MissingTracker::new();
    let prev = by_id(vec![entry("S20", "GB")]);
    let e1 = diff_entries(
        &prev,
        &BTreeMap::new(),
        Some("R1"),
        Some("R2"),
        true,
        &mut tracker,
    );
    assert!(e1.is_empty());
    let e2 = diff_entries(
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some("R2"),
        Some("R3"),
        true,
        &mut tracker,
    );
    assert_eq!(e2.len(), 1);
    assert_eq!(e2[0].event, EVENT_DISAPPEARED);
    assert_eq!(e2[0].std_id.as_str(), "S20");
    assert_eq!(e2[0].prev_round.as_deref(), Some("R2"));
    assert_eq!(e2[0].curr_round.as_deref(), Some("R3"));
    assert_eq!(e2[0].std_code.as_str(), "GB/T 1-2026");
    assert!(tracker.missing.is_empty());
    // confirmed disappeared is not re-reported in later rounds
    let e3 = diff_entries(
        &BTreeMap::new(),
        &BTreeMap::new(),
        Some("R3"),
        Some("R4"),
        true,
        &mut tracker,
    );
    assert!(e3.is_empty());
}

#[test]
fn reappearing_entry_resets_pending_disappearance() {
    let mut tracker = MissingTracker::new();
    let prev = by_id(vec![entry("S20", "GB")]);
    diff_entries(
        &prev,
        &BTreeMap::new(),
        Some("R1"),
        Some("R2"),
        true,
        &mut tracker,
    );
    assert_eq!(tracker.missing.get("S20"), Some(&1));
    let events = diff_entries(
        &BTreeMap::new(),
        &prev,
        Some("R2"),
        Some("R3"),
        true,
        &mut tracker,
    );
    assert!(events.is_empty()); // neither disappeared nor new
    assert!(tracker.missing.is_empty());
}

#[test]
fn every_whitelisted_field_change_is_reported() {
    let base = entry("S1", "HB");
    assert_eq!(DIFF_FIELDS.len(), 7);
    for fname in DIFF_FIELDS {
        let a = base.clone();
        let mut b = base.clone();
        match fname {
            "std_code" => b.set_std_code("GB/T 1-2027"),
            "name_cn" => b.set_name_cn("新名称"),
            "nature" => b.set_nature(Some("强制性")),
            "state" => b.set_state(Some("废止")),
            "act_date" => b.set_act_date(Some("2027-06-01")),
            "issue_date" => b.set_issue_date(Some("2026-06-01")),
            "dept" => b.set_dept(Some("国家药监局")),
            _ => unreachable!(),
        }
        if fname == "std_code" {
            // std_code change is a single upgrade event (other fields absorbed)
            let mut b2 = b.clone();
            b2.set_state(Some("废止"));
            let events = diff_entries(
                &by_id(vec![a.clone()]),
                &by_id(vec![b2]),
                Some("R1"),
                Some("R2"),
                true,
                &mut MissingTracker::new(),
            );
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].event, EVENT_FIELD_CHANGED);
            assert_eq!(events[0].field, Some("std_code"));
            assert_eq!(
                events[0].old_value.as_ref().map(|s| s.as_str()),
                Some("GB/T 1-2026")
            );
            assert_eq!(
                events[0].new_value.as_ref().map(|s| s.as_str()),
                Some("GB/T 1-2027")
            );
        } else {
            let events = diff_entries(
                &by_id(vec![a]),
                &by_id(vec![b]),
                Some("R1"),
                Some("R2"),
                true,
                &mut MissingTracker::new(),
            );
            assert_eq!(events.len(), 1, "field {}", fname);
            assert_eq!(events[0].event, EVENT_FIELD_CHANGED);
            assert_eq!(events[0].field, Some(fname));
        }
    }
}

#[test]
fn extra_and_source_lib_changes_are_not_diffed() {
    let a = entry("S1", "GB");
    let mut b = entry("S1", "GB");
    b.push_extra("PROJECT_ID".into(), JsonValue::Str("99".into()));
    b.set_source_lib("HB");
    let events = diff_entries(
        &by_id(vec![a]),
        &by_id(vec![b]),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert!(events.is_empty());
}

#[test]
fn pending_side_changes_are_not_reported() {
    // None -> value and value -> None are both suppressed (S40-S42 negative side)
    let mut a = entry("S40", "GB");
    a.set_act_date(None);
    let mut b = entry("S40", "GB");
    b.set_act_date(Some("2027-01-01"));
    let events = diff_entries(
        &by_id(vec![a]),
        &by_id(vec![b]),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert!(events.is_empty());

    let mut a = entry("S41", "HB");
    a.set_nature(None);
    let b = entry("S41", "HB");
    let events = diff_entries(
        &by_id(vec![a]),
        &by_id(vec![b]),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert!(events.is_empty());

    // None -> None also silent
    let mut a = entry("S42", "GB");
    a.set_dept(None);
    let mut b = entry("S42", "GB");
    b.set_dept(None);
    let events = diff_entries(
        &by_id(vec![a]),
        &by_id(vec![b]),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert!(events.is_empty());
}

type EventTuple = (String, String, String, Option<String>, Option<String>);

fn load_fixture_round(rnd: &str) -> BTreeMap<String, StandardEntry> {
    let path = repo_data()
        .join("snapshots")
        .join("pairs")
        .join("rounds")
        .join(format!("{}.json", rnd));
    let doc = json::parse(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut m = BTreeMap::new();
    for item in doc.get("entries").unwrap().as_array().unwrap() {
        let e = StandardEntry::from_json(item).unwrap();
        m.insert(e.std_id().to_string(), e);
    }
    m
}

#[test]
fn fixture_sequence_matches_truth_events() {
    let rounds = vec![
        load_fixture_round("R1"),
        load_fixture_round("R2"),
        load_fixture_round("R3"),
    ];
    let ids: Vec<String> = ["R1", "R2", "R3"].iter().map(|s| s.to_string()).collect();
    let events = diff_rounds(&rounds, Some(&ids)).unwrap();
    let got: Vec<EventTuple> = events
        .iter()
        .map(|e| {
            (
                e.event.to_string(),
                e.std_id.as_str().to_string(),
                e.prev_round.as_deref().unwrap_or("").to_string(),
                e.field.map(|f| f.to_string()),
                e.old_value.as_ref().map(|v| v.as_str().to_string()),
            )
        })
        .collect();
    let r1r2 = vec![
        (EVENT_NEW, "S10", "R1", None, None),
        (EVENT_NEW, "S11", "R1", None, None),
        (EVENT_NEW, "S12", "R1", None, None),
        (
            EVENT_FIELD_CHANGED,
            "S30",
            "R1",
            Some("state".to_string()),
            Some("即将实施".to_string()),
        ),
        (
            EVENT_FIELD_CHANGED,
            "S31",
            "R1",
            Some("act_date".to_string()),
            Some("2026-12-01".to_string()),
        ),
        (
            EVENT_FIELD_CHANGED,
            "S32",
            "R1",
            Some("std_code".to_string()),
            Some("GB/T 30032-2020".to_string()),
        ),
        (
            EVENT_FIELD_CHANGED,
            "S33",
            "R1",
            Some("name_cn".to_string()),
            Some("合成样本：名称调整前条目".to_string()),
        ),
    ];
    let r2r3 = vec![
        (EVENT_DISAPPEARED, "S20", "R2", None, None),
        (EVENT_DISAPPEARED, "S21", "R2", None, None),
    ];
    let mut expected: Vec<EventTuple> = Vec::new();
    for (ev, sid, pr, field, old) in r1r2.into_iter().chain(r2r3) {
        expected.push((ev.to_string(), sid.to_string(), pr.to_string(), field, old));
    }
    assert_eq!(got, expected);
    // every r1->r2 event carries the right curr_round / new_value
    assert_eq!(events[3].curr_round.as_deref(), Some("R2"));
    assert_eq!(
        events[3].new_value.as_ref().map(|s| s.as_str()),
        Some("现行")
    );
    assert_eq!(events[7].curr_round.as_deref(), Some("R3"));
    // S12 disappears only 1 round -> never reported as disappeared
    assert!(!events
        .iter()
        .any(|e| e.std_id.as_str() == "S12" && e.event == EVENT_DISAPPEARED));
}

#[test]
fn fixture_span_r1_to_r3_matches_truth_events() {
    let first = load_fixture_round("R1");
    let last = load_fixture_round("R3");
    let events = diff_rounds_span(&first, &last, Some("R1"), Some("R3"));
    let pairs: Vec<(&str, &str)> = events
        .iter()
        .map(|e| (e.event, e.std_id.as_str()))
        .collect();
    assert_eq!(
        pairs,
        vec![
            (EVENT_NEW, "S10"),
            (EVENT_NEW, "S11"),
            (EVENT_DISAPPEARED, "S20"),
            (EVENT_DISAPPEARED, "S21"),
            (EVENT_FIELD_CHANGED, "S30"),
            (EVENT_FIELD_CHANGED, "S31"),
            (EVENT_FIELD_CHANGED, "S32"),
            (EVENT_FIELD_CHANGED, "S33"),
        ]
    );
    assert_eq!(events.len(), 8);
}

#[test]
fn span_excludes_entry_that_is_absent_on_both_ends() {
    // S12 exists only in R2 -> span R1->R3 has no event for it
    let mut r1 = load_fixture_round("R1");
    let mut r3 = load_fixture_round("R3");
    r1.remove("S12");
    r3.remove("S12");
    let events = diff_rounds_span(&r1, &r3, Some("R1"), Some("R3"));
    assert!(!events.iter().any(|e| e.std_id.as_str() == "S12"));
    assert_eq!(events.len(), 8);
}

#[test]
fn round_ids_length_mismatch_is_an_error() {
    let rounds = vec![
        by_id(vec![entry("S1", "GB")]),
        by_id(vec![entry("S1", "GB")]),
    ];
    let ids = vec!["R1".to_string()];
    assert_eq!(
        diff_rounds(&rounds, Some(&ids)).unwrap_err(),
        "round_ids 与 rounds 长度不一致"
    );
}

#[test]
fn sorted_core_matches_btreemap_api() {
    let prev = vec![entry("b", "GB"), entry("a", "HB"), entry("d", "GB")];
    let mut changed_a = entry("a", "HB");
    changed_a.set_state(Some("废止"));
    let curr = vec![changed_a, entry("b", "GB"), entry("c", "GB")];
    let mut t1 = MissingTracker::new();
    let e1 = diff_entries(
        &by_id(prev.clone()),
        &by_id(curr.clone()),
        Some("R1"),
        Some("R2"),
        true,
        &mut t1,
    );
    let mut t2 = MissingTracker::new();
    let e2 = diff_entries_sorted(
        &sorted(prev),
        &sorted(curr),
        Some("R1"),
        Some("R2"),
        true,
        &mut t2,
    );
    let j1: Vec<String> = events_to_json(&e1).iter().map(|v| v.to_python()).collect();
    let j2: Vec<String> = events_to_json(&e2).iter().map(|v| v.to_python()).collect();
    assert_eq!(j1, j2);
}

#[test]
fn sorted_rounds_and_span_match_wrappers() {
    let r1 = sorted(vec![entry("S1", "GB"), entry("S2", "HB")]);
    let r2 = sorted(vec![entry("S1", "GB"), entry("S3", "GB")]);
    let ids = vec!["A".to_string(), "B".to_string()];
    let ev_sorted = diff_rounds_sorted(&[r1.clone(), r2.clone()], Some(&ids)).unwrap();
    let ev_maps = diff_rounds(&[by_id(r1.clone()), by_id(r2.clone())], Some(&ids)).unwrap();
    assert_eq!(events_to_json(&ev_sorted), events_to_json(&ev_maps));
    let span_sorted = diff_span_sorted(&r1, &r2, Some("A"), Some("B"));
    let span_maps = diff_rounds_span(&by_id(r1), &by_id(r2), Some("A"), Some("B"));
    assert_eq!(events_to_json(&span_sorted), events_to_json(&span_maps));
}

#[test]
fn events_to_json_key_order_is_frozen() {
    let ev = diff_entries(
        &by_id(vec![entry("S1", "GB")]),
        &by_id(vec![{
            let mut e = entry("S1", "GB");
            e.set_state(Some("废止"));
            e
        }]),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert_eq!(ev.len(), 1);
    let j = ev[0].to_json();
    let keys: Vec<String> = j
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            "event",
            "std_id",
            "source_lib",
            "std_code",
            "field",
            "old_value",
            "new_value",
            "prev_round",
            "curr_round"
        ]
    );
    let txt = j.to_python();
    assert!(txt.contains("\"field\": \"state\""), "{}", txt);
    assert!(!txt.contains("\"_group\""), "{}", txt);
}

#[test]
fn inline_str_roundtrip() {
    let short = InlineStr::new("S-123");
    assert_eq!(short.as_str(), "S-123");
    let long = "x".repeat(40);
    let long_s = InlineStr::new(&long);
    assert_eq!(long_s.as_str(), long);
    assert_ne!(short, InlineStr::new("other"));
    let c = short.clone();
    assert_eq!(c.as_str(), "S-123");
}

#[test]
fn generated_large_diff_has_expected_event_counts() {
    let lcg = |mut x: u64| -> u64 {
        x = (x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407))
            & 0x7fff_ffff_ffff_ffff;
        x >> 16
    };
    let n = 1000usize;
    let mut prev = Vec::with_capacity(n);
    let mut curr = Vec::with_capacity(n);
    let mut s = 12345u64;
    let mut expected_changes = 0usize;
    for i in 0..n {
        let sid = format!("g-{:04}", i);
        let mut e1 = StandardEntry::new(
            &sid,
            "GB",
            &format!("GB/T {}-2026", 20000 + i),
            &format!("条目{}", i),
        );
        e1.set_state(Some("即将实施"));
        e1.set_act_date(Some("2027-01-01"));
        prev.push(e1.clone());
        s = lcg(s);
        let roll = s % 10;
        if roll == 0 {
            e1.set_state(Some("现行"));
            expected_changes += 1;
        } else if roll == 1 {
            e1.set_name_cn("改名");
            expected_changes += 1;
        } else if roll == 2 {
            e1.set_std_code("GB/T 9999-2027");
            expected_changes += 1;
        }
        curr.push(e1);
    }
    let events = diff_entries_sorted(
        &sorted(prev),
        &sorted(curr),
        Some("R1"),
        Some("R2"),
        true,
        &mut MissingTracker::new(),
    );
    assert_eq!(events.len(), expected_changes);
    assert!(expected_changes > 0);
    assert!(events.iter().all(|e| e.event == EVENT_FIELD_CHANGED));
}

// ---------------- states ----------------

#[test]
fn parse_date_formats_and_invalid_values() {
    assert_eq!(parse_date(Some("2026-01-02")), Date::new(2026, 1, 2));
    assert_eq!(parse_date(Some("2026/1/2")), Date::new(2026, 1, 2));
    assert_eq!(parse_date(Some("2026.12.31")), Date::new(2026, 12, 31));
    assert_eq!(parse_date(Some(" 2027-01-01 ")), Date::new(2027, 1, 1));
    assert_eq!(parse_date(None), None);
    assert_eq!(parse_date(Some("")), None);
    assert_eq!(parse_date(Some("2026-13-40")), None);
    assert_eq!(parse_date(Some("2026-02-30")), None);
    assert_eq!(parse_date(Some("2026-02-29")), None);
    assert_eq!(parse_date(Some("2024-02-29")), Date::new(2024, 2, 29));
    assert_eq!(parse_date(Some("abc")), None);
    assert_eq!(parse_date(Some("20260101")), None);
    assert_eq!(parse_date(Some("2026-1-2-3")), None);
    assert_eq!(parse_date(Some("2026-001-01")), None);
    assert_eq!(parse_date(Some("2026-12-001")), None);
}

#[test]
fn countdown_days_math() {
    let today = Date::new(2026, 12, 31).unwrap();
    assert_eq!(countdown_days(Some("2027-01-01"), today), Some(1));
    assert_eq!(countdown_days(Some("2026-12-31"), today), Some(0));
    assert_eq!(countdown_days(Some("2026-12-30"), today), Some(-1));
    assert_eq!(countdown_days(Some("2026-13-40"), today), None);
    assert_eq!(countdown_days(None, today), None);
}

#[test]
fn soon_bucket_conditions_and_threshold() {
    let today = Date::new(2026, 1, 1).unwrap();
    assert_eq!(SOON_DAYS_DEFAULT, 30);
    let b = soon_bucket(Some("即将实施"), Some("2026-01-31"), today, 30).unwrap();
    assert_eq!(b.countdown_days, 30);
    assert!(b.soon);
    assert_eq!(b.state, "即将实施");
    assert_eq!(b.act_date.as_deref(), Some("2026-01-31"));
    let b = soon_bucket(Some("即将实施"), Some("2026-02-01"), today, 30).unwrap();
    assert_eq!(b.countdown_days, 31);
    assert!(!b.soon);
    // negative countdown is still "soon" (days <= threshold)
    let b = soon_bucket(Some("即将实施"), Some("2025-12-31"), today, 30).unwrap();
    assert_eq!(b.countdown_days, -1);
    assert!(b.soon);
    assert!(soon_bucket(Some("现行"), Some("2026-01-31"), today, 30).is_none());
    assert!(soon_bucket(Some("即将实施"), None, today, 30).is_none());
    assert!(soon_bucket(Some("即将实施"), Some("bad"), today, 30).is_none());
    assert!(soon_bucket(None, Some("2026-01-31"), today, 30).is_none());
    let custom = soon_bucket(Some("即将实施"), Some("2026-02-05"), today, 40).unwrap();
    assert!(custom.soon);
}

#[test]
fn state_transitions_detect_changes_and_order() {
    let mut prev: StateMap = BTreeMap::new();
    prev.insert(
        "S2".into(),
        (Some("即将实施".into()), "GB".into(), "GB/T 2-2026".into()),
    );
    prev.insert(
        "S1".into(),
        (Some("现行".into()), "HB".into(), "HB 1—2026".into()),
    );
    prev.insert(
        "S3".into(),
        (Some("".into()), "GB".into(), "GB/T 3-2026".into()),
    );
    prev.insert("S4".into(), (None, "GB".into(), "GB/T 4-2026".into()));
    let mut curr: StateMap = BTreeMap::new();
    curr.insert(
        "S2".into(),
        (Some("现行".into()), "GB".into(), "GB/T 2-2026".into()),
    );
    curr.insert(
        "S1".into(),
        (Some("现行".into()), "HB".into(), "HB 1—2026".into()),
    );
    curr.insert(
        "S3".into(),
        (Some("现行".into()), "GB".into(), "GB/T 3-2026".into()),
    );
    curr.insert(
        "S4".into(),
        (Some("现行".into()), "GB".into(), "GB/T 4-2026".into()),
    );
    let ev = state_transitions(&[
        (Some("R1".to_string()), prev),
        (Some("R2".to_string()), curr),
    ]);
    assert_eq!(ev.len(), 1);
    assert_eq!(ev[0].std_id, "S2");
    assert_eq!(ev[0].source_lib, "GB");
    assert_eq!(ev[0].std_code, "GB/T 2-2026");
    assert_eq!(ev[0].old_state, "即将实施");
    assert_eq!(ev[0].new_state, "现行");
    assert_eq!(ev[0].prev_round.as_deref(), Some("R1"));
    assert_eq!(ev[0].curr_round.as_deref(), Some("R2"));
    let j = ev[0].to_json();
    let keys: Vec<String> = j
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, _)| k.clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            "event",
            "std_id",
            "source_lib",
            "std_code",
            "field",
            "old_value",
            "new_value",
            "prev_round",
            "curr_round"
        ]
    );
    assert_eq!(j.get("event").unwrap().as_str(), Some("state_transition"));
    assert_eq!(j.get("field").unwrap().as_str(), Some("state"));
    // fewer than two rounds -> empty
    assert!(state_transitions(&[]).is_empty());
}

// ---------------- stdno ----------------

#[test]
fn parse_stdno_basic_and_variants() {
    let p = parse_stdno("GB/T 48222-2026");
    assert!(p.ok);
    assert_eq!(p.code.as_deref(), Some("GB/T"));
    assert_eq!(p.ordinal.as_deref(), Some("48222"));
    assert_eq!(p.year, Some(2026));
    assert_eq!(p.norm_key.as_deref(), Some("GBT48222-2026"));
    assert_eq!(p.label(), "GB/T 48222-2026");

    let a = parse_stdno("MH/T1090—2026");
    let b = parse_stdno("MH/T 1090-2026");
    let c = parse_stdno("MHT1090—2026");
    assert!(a.ok && b.ok);
    assert_eq!(a.norm_key, b.norm_key);
    assert_eq!(b.code.as_deref(), Some("MH/T"));
    assert_eq!(b.ordinal.as_deref(), Some("1090"));
    assert_eq!(c.code.as_deref(), Some("MHT"));

    let h = parse_stdno("  HB 30021—2021  ");
    assert!(h.ok);
    assert_eq!(h.code.as_deref(), Some("HB"));
    assert_eq!(h.raw, "  HB 30021—2021  ");

    let dec = parse_stdno("GB/T 1.5-2026");
    assert!(dec.ok);
    assert_eq!(dec.ordinal.as_deref(), Some("1.5"));

    let nbsp = parse_stdno("GB/T\u{a0}48222-2026");
    assert!(nbsp.ok);
    assert_eq!(nbsp.ordinal.as_deref(), Some("48222"));
}

#[test]
fn parse_stdno_pending_forms_preserve_raw() {
    for raw in [
        "not-a-std",
        "GB/T-2026",
        "GB/T 12345-26",
        "GB/T 12345-20266",
        "GB/T 12345—abcd",
        "",
        "GB/T 12a-2026",
        "GB/T 12345/2026",
    ] {
        let p = parse_stdno(raw);
        assert!(!p.ok, "raw={:?}", raw);
        assert_eq!(p.raw, raw);
        assert_eq!(p.label(), "pending");
        assert_eq!(p.code, None);
    }
}

#[test]
fn normalize_rules() {
    assert_eq!(normalize("GB/T 48222—2026"), "GBT48222-2026");
    // full-width letters are NOT NFKC-folded by legacy normalize (str.upper only)
    assert_eq!(normalize("ＭＨ/T 1090-2026"), "ＭＨT1090-2026");
    assert_eq!(normalize("ＡＢ\u{2010}C"), "ＡＢ-C");
    assert_eq!(normalize("GB/T 48222\u{ff0d}2026"), "GBT48222-2026");
}

#[test]
fn version_series_groups_by_family_and_orders_by_year() {
    let raws: Vec<String> = [
        "GB/T 48222-2026",
        "MH/T1090—2026",
        "GB/T 48222-2025",
        "GB/T 48222—2024",
        "bad",
        "MH/T 1090-2026",
        "GB/T 48222-2024",
        "GB 7-2020",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let series = version_series(&raws);
    assert_eq!(series.len(), 3);
    let keys: Vec<&String> = series.keys().collect();
    assert_eq!(keys, vec!["GB7", "GBT48222", "MHT1090"]);
    assert_eq!(series.get("GB7").unwrap(), &vec!["GB 7-2020".to_string()]);
    // duplicate year 2024 keeps the first in (year, raw) order: "GB/T 48222-2024" < "GB/T 48222—2024"
    assert_eq!(
        series.get("GBT48222").unwrap(),
        &vec![
            "GB/T 48222-2024".to_string(),
            "GB/T 48222-2025".to_string(),
            "GB/T 48222-2026".to_string()
        ]
    );
    // same year 2026: "MH/T 1090-2026" sorts before "MH/T1090—2026"
    assert_eq!(series.get("MHT1090").unwrap().len(), 1);
    assert_eq!(series.get("MHT1090").unwrap()[0], "MH/T 1090-2026");
}

#[test]
fn parse_all_and_latest_of() {
    let raws: Vec<String> = ["GB/T 1-2024", "bad", "GB/T 1-2026", "GB/T 1-2025"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let parsed = parse_all(&raws);
    assert_eq!(parsed.len(), 4);
    assert!(!parsed[1].ok);
    assert_eq!(parsed[2].year, Some(2026));
    assert_eq!(latest_of(&raws).as_deref(), Some("GB/T 1-2026"));
    assert_eq!(latest_of(&["bad".to_string()]), None);
    assert_eq!(latest_of(&[]), None);
}
