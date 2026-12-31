//! 字段级 diff（diffing）：新增 / 字段变更 / 消失（去抖 N=2）/ 状态迁移视图。
//!
//! Core entry point: `diff_entries_sorted` over two std_id-sorted slices —
//! a linear three-way merge (prev slice / curr slice / tracker.missing keys)
//! with an exact memcmp fast path for unchanged entries. The BTreeMap-based
//! `diff_entries` / `diff_rounds` / `diff_rounds_span` wrappers delegate to
//! the same core (used by tests and the truth benchmark).

use crate::models::{StandardEntry, EVENT_DISAPPEARED, EVENT_FIELD_CHANGED, EVENT_NEW};
use organ_core::json::JsonValue;
use std::collections::BTreeMap;
use std::rc::Rc;

/// 消失确认去抖：连续 N 轮缺失才判 disappeared。
pub const MISSING_DEBOUNCE: usize = 2;

/// 字段级比较白名单（extra 不入比较）。
pub const DIFF_FIELDS: [&str; 7] = [
    "std_code",
    "name_cn",
    "nature",
    "state",
    "act_date",
    "issue_date",
    "dept",
];

/// Small inline-or-heap string: avoids a heap allocation for typical ids/codes
/// (<= 22 bytes) while remaining an exact UTF-8 string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineStr {
    Inline(u8, [u8; 22]),
    Heap(Box<str>),
}

impl InlineStr {
    pub fn new(s: &str) -> InlineStr {
        if s.len() <= 22 {
            let mut buf = [0u8; 22];
            buf[..s.len()].copy_from_slice(s.as_bytes());
            InlineStr::Inline(s.len() as u8, buf)
        } else {
            InlineStr::Heap(s.into())
        }
    }

    pub fn as_str(&self) -> &str {
        match self {
            InlineStr::Inline(len, buf) => {
                // SAFETY: bytes were copied from a valid &str and length is
                // exactly the byte length of that string.
                unsafe { std::str::from_utf8_unchecked(&buf[..*len as usize]) }
            }
            InlineStr::Heap(s) => s,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DiffEvent {
    pub event: &'static str,
    pub std_id: InlineStr,
    pub source_lib: InlineStr,
    pub std_code: InlineStr,
    pub prev_round: Option<Rc<str>>,
    pub curr_round: Option<Rc<str>>,
    pub field: Option<&'static str>,
    pub old_value: Option<InlineStr>,
    pub new_value: Option<InlineStr>,
}

fn opt_inline(v: &Option<InlineStr>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str(s.as_str().to_string()),
        None => JsonValue::Null,
    }
}

fn opt_rc(v: &Option<Rc<str>>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str(s.to_string()),
        None => JsonValue::Null,
    }
}

fn opt_field(v: &Option<&'static str>) -> JsonValue {
    match v {
        Some(s) => JsonValue::Str((*s).to_string()),
        None => JsonValue::Null,
    }
}

impl DiffEvent {
    /// 落盘/比对用字典（固定键序；事件流 jsonl 行的同源形态）。
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(vec![
            ("event".into(), JsonValue::Str(self.event.to_string())),
            (
                "std_id".into(),
                JsonValue::Str(self.std_id.as_str().to_string()),
            ),
            (
                "source_lib".into(),
                JsonValue::Str(self.source_lib.as_str().to_string()),
            ),
            (
                "std_code".into(),
                JsonValue::Str(self.std_code.as_str().to_string()),
            ),
            ("field".into(), opt_field(&self.field)),
            ("old_value".into(), opt_inline(&self.old_value)),
            ("new_value".into(), opt_inline(&self.new_value)),
            ("prev_round".into(), opt_rc(&self.prev_round)),
            ("curr_round".into(), opt_rc(&self.curr_round)),
        ])
    }
}

/// 消失去抖状态：std_id → 连续缺失轮数 + 最后在场条目（事件回溯）。
#[derive(Default)]
pub struct MissingTracker {
    pub missing: BTreeMap<String, usize>,
    pub last_seen: BTreeMap<String, StandardEntry>,
}

impl MissingTracker {
    pub fn new() -> MissingTracker {
        MissingTracker::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn event(
    kind: &'static str,
    entry: &StandardEntry,
    field: Option<&'static str>,
    old: Option<&str>,
    new: Option<&str>,
    prev_round: Option<&Rc<str>>,
    curr_round: Option<&Rc<str>>,
) -> DiffEvent {
    DiffEvent {
        event: kind,
        std_id: InlineStr::new(entry.std_id()),
        source_lib: InlineStr::new(entry.source_lib()),
        std_code: InlineStr::new(entry.std_code()),
        field,
        old_value: old.map(InlineStr::new),
        new_value: new.map(InlineStr::new),
        prev_round: prev_round.cloned(),
        curr_round: curr_round.cloned(),
    }
}

/// 七字段比较（白名单顺序与 DIFF_FIELDS 一致）。
#[inline]
fn diff_values(e: &StandardEntry) -> [Option<&str>; 7] {
    [
        Some(e.std_code()),
        Some(e.name_cn()),
        e.nature(),
        e.state(),
        e.act_date(),
        e.issue_date(),
        e.dept(),
    ]
}

#[inline]
fn compare_pair(
    events: &mut Vec<DiffEvent>,
    old_e: &StandardEntry,
    new_e: &StandardEntry,
    prev_round: Option<&Rc<str>>,
    curr_round: Option<&Rc<str>>,
) {
    if old_e.same_content(new_e) {
        return; // fast path: all packed fields identical
    }
    if old_e.std_code() != new_e.std_code() {
        events.push(event(
            EVENT_FIELD_CHANGED,
            new_e,
            Some("std_code"),
            Some(old_e.std_code()),
            Some(new_e.std_code()),
            prev_round,
            curr_round,
        ));
        return;
    }
    let old_vals = diff_values(old_e);
    let new_vals = diff_values(new_e);
    for (idx, (old_v, new_v)) in old_vals.iter().zip(new_vals.iter()).enumerate() {
        if old_v == new_v {
            continue;
        }
        if old_v.is_none() || new_v.is_none() {
            continue; // 一侧 pending/缺失 → 不判变更（不误报纪律）
        }
        events.push(event(
            EVENT_FIELD_CHANGED,
            new_e,
            Some(DIFF_FIELDS[idx]),
            *old_v,
            *new_v,
            prev_round,
            curr_round,
        ));
    }
}

/// 相邻两轮条目集对比（prev / curr 均按 std_id 升序）→ 事件列表。
///
/// Keys are walked via a linear three-way merge over the two slices and
/// tracker.missing (a BTreeMap in sorted key order). No per-key lookups.
pub fn diff_entries_sorted(
    prev: &[StandardEntry],
    curr: &[StandardEntry],
    prev_round: Option<&str>,
    curr_round: Option<&str>,
    with_new: bool,
    tracker: &mut MissingTracker,
) -> Vec<DiffEvent> {
    let mkeys: Vec<String> = tracker.missing.keys().cloned().collect();
    let pr: Option<Rc<str>> = prev_round.map(Rc::from);
    let cr: Option<Rc<str>> = curr_round.map(Rc::from);
    let (mut i, mut j, mut k) = (0usize, 0usize, 0usize);
    let mut events: Vec<DiffEvent> = Vec::with_capacity(prev.len() / 8 + 16);
    loop {
        let a = prev.get(i).map(|e| e.std_id());
        let b = curr.get(j).map(|e| e.std_id());
        let c = mkeys.get(k).map(|s| s.as_str());
        let sid = match (a, b, c) {
            (None, None, None) => break,
            (Some(x), None, None) => x,
            (None, Some(y), None) => y,
            (None, None, Some(z)) => z,
            (Some(x), None, Some(z)) => {
                if x <= z {
                    x
                } else {
                    z
                }
            }
            (Some(x), Some(y), None) => {
                if x <= y {
                    x
                } else {
                    y
                }
            }
            (None, Some(y), Some(z)) => {
                if y <= z {
                    y
                } else {
                    z
                }
            }
            (Some(x), Some(y), Some(z)) => {
                let m = if x <= y { x } else { y };
                if m <= z {
                    m
                } else {
                    z
                }
            }
        };
        let old_entry: Option<&StandardEntry> = if a == Some(sid) {
            let e = &prev[i];
            i += 1;
            Some(e)
        } else {
            None
        };
        let new_entry: Option<&StandardEntry> = if b == Some(sid) {
            let e = &curr[j];
            j += 1;
            Some(e)
        } else {
            None
        };
        if c == Some(sid) {
            k += 1;
        }
        let pending = tracker.missing.get(sid).copied();
        if let Some(new_e) = new_entry {
            if pending.is_some() {
                // 恢复出现 → 撤销待确认缺失
                tracker.missing.remove(sid);
                tracker.last_seen.remove(sid);
                continue;
            }
            match old_entry {
                None => {
                    if with_new {
                        events.push(event(
                            EVENT_NEW,
                            new_e,
                            None,
                            None,
                            None,
                            pr.as_ref(),
                            cr.as_ref(),
                        ));
                    }
                }
                Some(old_e) => compare_pair(&mut events, old_e, new_e, pr.as_ref(), cr.as_ref()),
            }
            continue;
        }
        // new_entry is None：本轮未见
        let count = if let Some(old_e) = old_entry {
            let count = match pending {
                Some(p) => p + 1,
                None => 1,
            };
            tracker.last_seen.insert(sid.to_string(), old_e.clone());
            count
        } else if let Some(p) = pending {
            p + 1
        } else {
            continue;
        };
        if count >= MISSING_DEBOUNCE {
            tracker.missing.remove(sid);
            let entry = tracker.last_seen.remove(sid).or_else(|| old_entry.cloned());
            if let Some(e) = entry {
                events.push(event(
                    EVENT_DISAPPEARED,
                    &e,
                    None,
                    None,
                    None,
                    pr.as_ref(),
                    cr.as_ref(),
                ));
            }
        } else {
            tracker.missing.insert(sid.to_string(), count);
        }
    }
    events
}

/// 轮次序列（≥2；每轮按 std_id 升序）逐相邻对比 → 全事件流（去抖跨轮续接；首轮单独 = 零事件）。
pub fn diff_rounds_sorted(
    rounds: &[Vec<StandardEntry>],
    round_ids: Option<&[String]>,
) -> Result<Vec<DiffEvent>, String> {
    if rounds.len() < 2 {
        return Ok(Vec::new());
    }
    if let Some(ids) = round_ids {
        if ids.len() != rounds.len() {
            return Err("round_ids 与 rounds 长度不一致".to_string());
        }
    }
    let mut tracker = MissingTracker::new();
    let mut events: Vec<DiffEvent> = Vec::new();
    for idx in 1..rounds.len() {
        let prev_id = round_ids.map(|ids| ids[idx - 1].as_str());
        let curr_id = round_ids.map(|ids| ids[idx].as_str());
        events.extend(diff_entries_sorted(
            &rounds[idx - 1],
            &rounds[idx],
            prev_id,
            curr_id,
            true,
            &mut tracker,
        ));
    }
    Ok(events)
}

/// 显式跨轮 span 两端视图（不做去抖累积；两端按 std_id 升序）。
pub fn diff_span_sorted(
    first: &[StandardEntry],
    last: &[StandardEntry],
    first_round: Option<&str>,
    last_round: Option<&str>,
) -> Vec<DiffEvent> {
    let mut events: Vec<DiffEvent> = Vec::with_capacity(first.len() / 8 + 16);
    let fr: Option<Rc<str>> = first_round.map(Rc::from);
    let lr: Option<Rc<str>> = last_round.map(Rc::from);
    let (mut i, mut j) = (0usize, 0usize);
    loop {
        let a = first.get(i).map(|e| e.std_id());
        let b = last.get(j).map(|e| e.std_id());
        let sid = match (a, b) {
            (None, None) => break,
            (Some(x), None) => x,
            (None, Some(y)) => y,
            (Some(x), Some(y)) => {
                if x <= y {
                    x
                } else {
                    y
                }
            }
        };
        let old_entry: Option<&StandardEntry> = if a == Some(sid) {
            let e = &first[i];
            i += 1;
            Some(e)
        } else {
            None
        };
        let new_entry: Option<&StandardEntry> = if b == Some(sid) {
            let e = &last[j];
            j += 1;
            Some(e)
        } else {
            None
        };
        match (old_entry, new_entry) {
            (None, Some(new_e)) => events.push(event(
                EVENT_NEW,
                new_e,
                None,
                None,
                None,
                fr.as_ref(),
                lr.as_ref(),
            )),
            (Some(old_e), None) => events.push(event(
                EVENT_DISAPPEARED,
                old_e,
                None,
                None,
                None,
                fr.as_ref(),
                lr.as_ref(),
            )),
            (Some(old_e), Some(new_e)) => {
                compare_pair(&mut events, old_e, new_e, fr.as_ref(), lr.as_ref())
            }
            (None, None) => {}
        }
    }
    events
}

/// BTreeMap 形态的相邻两轮对比（值按 key 序即 std_id 序；委托同一核心）。
pub fn diff_entries(
    prev: &BTreeMap<String, StandardEntry>,
    curr: &BTreeMap<String, StandardEntry>,
    prev_round: Option<&str>,
    curr_round: Option<&str>,
    with_new: bool,
    tracker: &mut MissingTracker,
) -> Vec<DiffEvent> {
    let pv: Vec<StandardEntry> = prev.values().cloned().collect();
    let cv: Vec<StandardEntry> = curr.values().cloned().collect();
    diff_entries_sorted(&pv, &cv, prev_round, curr_round, with_new, tracker)
}

/// 轮次序列（BTreeMap 形态；委托同一核心）。
pub fn diff_rounds(
    rounds: &[BTreeMap<String, StandardEntry>],
    round_ids: Option<&[String]>,
) -> Result<Vec<DiffEvent>, String> {
    let mapped: Vec<Vec<StandardEntry>> = rounds
        .iter()
        .map(|m| m.values().cloned().collect())
        .collect();
    diff_rounds_sorted(&mapped, round_ids)
}

/// 显式跨轮 span 两端视图（BTreeMap 形态；委托同一核心）。
pub fn diff_rounds_span(
    first: &BTreeMap<String, StandardEntry>,
    last: &BTreeMap<String, StandardEntry>,
    first_round: Option<&str>,
    last_round: Option<&str>,
) -> Vec<DiffEvent> {
    let fv: Vec<StandardEntry> = first.values().cloned().collect();
    let lv: Vec<StandardEntry> = last.values().cloned().collect();
    diff_span_sorted(&fv, &lv, first_round, last_round)
}

/// 事件列表 → 落盘/比对用 JSON 对象列表（固定键序）。
pub fn events_to_json(events: &[DiffEvent]) -> Vec<JsonValue> {
    events.iter().map(|e| e.to_json()).collect()
}
