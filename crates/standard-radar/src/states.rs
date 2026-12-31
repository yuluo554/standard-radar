//! 状态迁移检测与"即将实施"倒计时（states）。

use crate::date::Date;
use crate::pyfmt::py_strip;
use organ_core::json::JsonValue;
use std::collections::BTreeMap;

/// "即将实施"预警阈值（天）。
pub const SOON_DAYS_DEFAULT: i64 = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct TransitionEvent {
    pub std_id: String,
    pub source_lib: String,
    pub std_code: String,
    pub old_state: String,
    pub new_state: String,
    pub prev_round: Option<String>,
    pub curr_round: Option<String>,
}

impl TransitionEvent {
    pub fn to_json(&self) -> JsonValue {
        let opt = |v: &Option<String>| match v {
            Some(s) => JsonValue::Str(s.clone()),
            None => JsonValue::Null,
        };
        JsonValue::Object(vec![
            ("event".into(), JsonValue::Str("state_transition".into())),
            ("std_id".into(), JsonValue::Str(self.std_id.clone())),
            ("source_lib".into(), JsonValue::Str(self.source_lib.clone())),
            ("std_code".into(), JsonValue::Str(self.std_code.clone())),
            ("field".into(), JsonValue::Str("state".into())),
            ("old_value".into(), JsonValue::Str(self.old_state.clone())),
            ("new_value".into(), JsonValue::Str(self.new_state.clone())),
            ("prev_round".into(), opt(&self.prev_round)),
            ("curr_round".into(), opt(&self.curr_round)),
        ])
    }
}

/// std_id → (state, source_lib, std_code)
pub type StateMap = BTreeMap<String, (Option<String>, String, String)>;

/// 历史状态序列 → 迁移事件列表（纯函数）。
pub fn state_transitions(states_by_round: &[(Option<String>, StateMap)]) -> Vec<TransitionEvent> {
    let mut events: Vec<TransitionEvent> = Vec::new();
    for i in 1..states_by_round.len() {
        let (prev_round, prev_map) = &states_by_round[i - 1];
        let (curr_round, curr_map) = &states_by_round[i];
        for (sid, (prev_state, prev_lib, prev_code)) in prev_map.iter() {
            let curr = match curr_map.get(sid) {
                Some(c) => c,
                None => continue,
            };
            let curr_state = &curr.0;
            let prev_nonempty = prev_state
                .as_deref()
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            let curr_nonempty = curr_state
                .as_deref()
                .map(|s| !s.is_empty())
                .unwrap_or(false);
            if !prev_nonempty || !curr_nonempty {
                continue;
            }
            let p = prev_state.clone().unwrap_or_default();
            let c = curr_state.clone().unwrap_or_default();
            if p == c {
                continue;
            }
            events.push(TransitionEvent {
                std_id: sid.clone(),
                source_lib: prev_lib.clone(),
                std_code: prev_code.clone(),
                old_state: p,
                new_state: c,
                prev_round: prev_round.clone(),
                curr_round: curr_round.clone(),
            });
        }
    }
    events
}

/// 实施日原文 → Date；解析失败/缺失 → None。
/// 接受 YYYY-MM-DD / YYYY/MM/DD / YYYY.MM.DD。
pub fn parse_date(text: Option<&str>) -> Option<Date> {
    let text = text?;
    if text.is_empty() {
        return None;
    }
    let t = py_strip(text);
    let b: Vec<char> = t.chars().collect();
    if b.len() < 8 {
        return None;
    }
    let digits = |chars: &[char]| chars.iter().all(|c| c.is_ascii_digit());
    if !digits(&b[0..4]) {
        return None;
    }
    if !matches!(b[4], '-' | '/' | '.') {
        return None;
    }
    let mut idx = 5usize;
    let mstart = idx;
    while idx < b.len() && b[idx].is_ascii_digit() && idx - mstart < 2 {
        idx += 1;
    }
    if idx == mstart || idx >= b.len() {
        return None;
    }
    let month: u32 = b[mstart..idx].iter().collect::<String>().parse().ok()?;
    if !matches!(b[idx], '-' | '/' | '.') {
        return None;
    }
    idx += 1;
    let dstart = idx;
    while idx < b.len() && b[idx].is_ascii_digit() && idx - dstart < 2 {
        idx += 1;
    }
    if idx == dstart || idx != b.len() {
        return None;
    }
    let day: u32 = b[dstart..idx].iter().collect::<String>().parse().ok()?;
    let year: i32 = b[0..4].iter().collect::<String>().parse().ok()?;
    Date::new(year, month, day)
}

/// act_date 原文 + today → 剩余天数；缺失/解析失败 → None。
pub fn countdown_days(act_date: Option<&str>, today: Date) -> Option<i64> {
    let parsed = parse_date(act_date)?;
    Some(parsed.days() - today.days())
}

#[derive(Debug, Clone, PartialEq)]
pub struct SoonBucket {
    pub state: String,
    pub act_date: Option<String>,
    pub countdown_days: i64,
    pub soon: bool,
}

/// "即将实施"倒计时分组判定（state 原文 == "即将实施" 且 act_date 可解析）。
pub fn soon_bucket(
    entry_state: Option<&str>,
    act_date: Option<&str>,
    today: Date,
    threshold: i64,
) -> Option<SoonBucket> {
    if entry_state != Some("即将实施") {
        return None;
    }
    let days = countdown_days(act_date, today)?;
    Some(SoonBucket {
        state: entry_state.unwrap_or_default().to_string(),
        act_date: act_date.map(|s| s.to_string()),
        countdown_days: days,
        soon: days <= threshold,
    })
}
