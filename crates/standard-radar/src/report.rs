//! 中文日报（report）：先聚合中间报表模型，再由单一渲染源输出 Markdown 与 HTML。

use crate::date::Date;
use crate::models::{StandardEntry, EVENT_NEW, PENDING};
use crate::pyfmt::html_escape;
use crate::states::soon_bucket;
use organ_core::json::{py_str, JsonValue};
use std::collections::{BTreeMap, HashSet};

pub const DISCLAIMER: &str =
    "本报告由本地工具自动生成，变更提醒与倒计时以平台标准原文为准，不构成合规/法律意见。";
pub const REPORT_VERSION: i64 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeyPart {
    NoneVal,
    Str(String),
    Other(String),
}

fn key_part(v: Option<&JsonValue>) -> KeyPart {
    match v {
        None | Some(JsonValue::Null) => KeyPart::NoneVal,
        Some(JsonValue::Str(s)) => KeyPart::Str(s.clone()),
        Some(o) => KeyPart::Other(py_str(o)),
    }
}

/// fmt_value: None / "" → "pending"；其余 str(value)。
pub fn fmt_value(v: Option<&JsonValue>) -> String {
    match v {
        None | Some(JsonValue::Null) => PENDING.to_string(),
        Some(JsonValue::Str(s)) => {
            if s.is_empty() {
                PENDING.to_string()
            } else {
                s.clone()
            }
        }
        Some(o) => py_str(o),
    }
}

fn fmt_str(v: &str) -> String {
    if v.is_empty() {
        PENDING.to_string()
    } else {
        v.to_string()
    }
}

fn fmt_opt(v: Option<&str>) -> String {
    match v {
        None => PENDING.to_string(),
        Some(s) => fmt_str(s),
    }
}

fn event_name(ev: &JsonValue) -> Option<&str> {
    ev.get("event").and_then(|v| v.as_str())
}

fn std_id_get(ev: &JsonValue) -> Option<String> {
    match ev.get("std_id") {
        None => Some(String::new()),
        Some(JsonValue::Null) => None,
        Some(JsonValue::Str(s)) => Some(s.clone()),
        Some(o) => Some(py_str(o)),
    }
}

fn py_s_opt(v: &Option<String>) -> String {
    match v {
        Some(s) => s.clone(),
        None => "None".to_string(),
    }
}

/// 事件流去重：键 = (event, std_id, field, old_value, new_value, prev_round, curr_round)。
pub fn dedupe_events(events: &[JsonValue]) -> Vec<JsonValue> {
    let mut seen: HashSet<(
        KeyPart,
        KeyPart,
        KeyPart,
        KeyPart,
        KeyPart,
        KeyPart,
        KeyPart,
    )> = HashSet::new();
    let mut out = Vec::new();
    for ev in events {
        let key = (
            key_part(ev.get("event")),
            key_part(ev.get("std_id")),
            key_part(ev.get("field")),
            key_part(ev.get("old_value")),
            key_part(ev.get("new_value")),
            key_part(ev.get("prev_round")),
            key_part(ev.get("curr_round")),
        );
        if seen.insert(key) {
            out.push(ev.clone());
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq)]
pub struct BaseItem {
    pub std_code: String,
    pub name_cn: String,
    pub source_lib: String,
    pub state: String,
    pub act_date: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewItem {
    pub base: BaseItem,
    pub group: Option<String>,
    pub prev_round: Option<String>,
    pub curr_round: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CountdownItem {
    pub base: BaseItem,
    pub countdown_days: i64,
    pub soon: bool,
    pub threshold: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TransitionItem {
    pub base: BaseItem,
    pub old_state: String,
    pub new_state: String,
    pub prev_round: Option<String>,
    pub curr_round: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FieldChangeItem {
    pub base: BaseItem,
    pub field: String,
    pub old_value: String,
    pub new_value: String,
    pub prev_round: Option<String>,
    pub curr_round: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisappearedItem {
    pub base: BaseItem,
    pub prev_round: Option<String>,
    pub curr_round: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReportModel {
    pub today: Option<String>,
    pub new_items: Vec<NewItem>,
    pub countdown_items: Vec<CountdownItem>,
    pub transitions: Vec<TransitionItem>,
    pub field_changes: Vec<FieldChangeItem>,
    pub disappeared: Vec<DisappearedItem>,
}

fn base_of(
    std_id: &Option<String>,
    ev: &JsonValue,
    entries: &BTreeMap<String, StandardEntry>,
) -> BaseItem {
    if let Some(sid) = std_id {
        if let Some(entry) = entries.get(sid) {
            return BaseItem {
                std_code: fmt_str(entry.std_code()),
                name_cn: fmt_str(entry.name_cn()),
                source_lib: fmt_str(entry.source_lib()),
                state: fmt_opt(entry.state()),
                act_date: fmt_opt(entry.act_date()),
            };
        }
    }
    BaseItem {
        std_code: fmt_value(ev.get("std_code")),
        name_cn: PENDING.to_string(),
        source_lib: fmt_value(ev.get("source_lib")),
        state: PENDING.to_string(),
        act_date: PENDING.to_string(),
    }
}

fn opt_str_of(v: Option<&JsonValue>) -> Option<String> {
    match v {
        None | Some(JsonValue::Null) => None,
        Some(JsonValue::Str(s)) => Some(s.clone()),
        Some(o) => Some(py_str(o)),
    }
}

/// 事件流 × 当前条目 → 中间报表模型（纯函数；渲染器唯一输入）。
pub fn build_report_model(
    events: &[JsonValue],
    entries: &BTreeMap<String, StandardEntry>,
    today: Option<Date>,
    soon_threshold: i64,
) -> ReportModel {
    let mut model = ReportModel::default();
    let events = dedupe_events(events);

    let mut transition_keys: HashSet<(Option<String>, KeyPart, KeyPart)> = HashSet::new();
    for ev in &events {
        if event_name(ev) == Some("state_transition") {
            transition_keys.insert((
                std_id_get(ev),
                key_part(ev.get("prev_round")),
                key_part(ev.get("curr_round")),
            ));
        }
    }

    for ev in &events {
        let kind = event_name(ev).unwrap_or("");
        let std_id = std_id_get(ev);
        match kind {
            EVENT_NEW => {
                let base = base_of(&std_id, ev, entries);
                model.new_items.push(NewItem {
                    base,
                    group: opt_str_of(ev.get("_group")),
                    prev_round: opt_str_of(ev.get("prev_round")),
                    curr_round: opt_str_of(ev.get("curr_round")),
                });
            }
            "state_transition" => {
                let base = base_of(&std_id, ev, entries);
                model.transitions.push(TransitionItem {
                    base,
                    old_state: fmt_value(ev.get("old_value")),
                    new_state: fmt_value(ev.get("new_value")),
                    prev_round: opt_str_of(ev.get("prev_round")),
                    curr_round: opt_str_of(ev.get("curr_round")),
                });
            }
            "field_changed" => {
                if ev.get("field").and_then(|v| v.as_str()) == Some("state")
                    && transition_keys.contains(&(
                        std_id.clone(),
                        key_part(ev.get("prev_round")),
                        key_part(ev.get("curr_round")),
                    ))
                {
                    continue;
                }
                let base = base_of(&std_id, ev, entries);
                model.field_changes.push(FieldChangeItem {
                    base,
                    field: fmt_value(ev.get("field")),
                    old_value: fmt_value(ev.get("old_value")),
                    new_value: fmt_value(ev.get("new_value")),
                    prev_round: opt_str_of(ev.get("prev_round")),
                    curr_round: opt_str_of(ev.get("curr_round")),
                });
            }
            "disappeared" => {
                let base = base_of(&std_id, ev, entries);
                model.disappeared.push(DisappearedItem {
                    base,
                    prev_round: opt_str_of(ev.get("prev_round")),
                    curr_round: opt_str_of(ev.get("curr_round")),
                });
            }
            _ => {}
        }
    }

    if let Some(today) = today {
        model.today = Some(today.isoformat());
        for (_std_id, entry) in entries.iter() {
            let bucket = soon_bucket(entry.state(), entry.act_date(), today, soon_threshold);
            if let Some(b) = bucket {
                model.countdown_items.push(CountdownItem {
                    base: BaseItem {
                        std_code: fmt_str(entry.std_code()),
                        name_cn: fmt_str(entry.name_cn()),
                        source_lib: fmt_str(entry.source_lib()),
                        state: fmt_str(entry.state().unwrap_or("")),
                        act_date: fmt_str(entry.act_date().unwrap_or("")),
                    },
                    countdown_days: b.countdown_days,
                    soon: b.soon,
                    threshold: soon_threshold,
                });
            }
        }
    }
    let _ = REPORT_VERSION;
    model
}

const COMMON_HEADERS: [&str; 5] = ["标准号", "名称", "来源库", "状态", "实施日"];

/// 中间报表模型 → Markdown 日报。
pub fn render_markdown(model: &ReportModel) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("# 标准变更日报".to_string());
    lines.push(String::new());
    if let Some(today) = &model.today {
        if !today.is_empty() {
            lines.push(format!("基准日期：{}", today));
            lines.push(String::new());
        }
    }
    let mut section = |title: &str, empty: bool, body: &mut dyn FnMut(&mut Vec<String>)| {
        lines.push(format!("## {}", title));
        lines.push(String::new());
        if empty {
            lines.push("（无）".to_string());
            lines.push(String::new());
            return;
        }
        body(&mut lines);
        lines.push(String::new());
    };
    section("新增标准", model.new_items.is_empty(), &mut |l| {
        l.push(format!("| {} |", COMMON_HEADERS.join(" | ")));
        l.push(format!("|{}", "---|".repeat(COMMON_HEADERS.len())));
        for it in &model.new_items {
            l.push(format!(
                "| {} | {} | {} | {} | {} |",
                it.base.std_code,
                it.base.name_cn,
                it.base.source_lib,
                it.base.state,
                it.base.act_date
            ));
        }
    });
    section(
        "即将实施倒计时",
        model.countdown_items.is_empty(),
        &mut |l| {
            l.push("| 标准号 | 名称 | 来源库 | 状态 | 实施日 | 剩余天数 | 提示 |".to_string());
            l.push("|---|---|---|---|---|---|---|".to_string());
            for it in &model.countdown_items {
                let hint = if it.soon {
                    format!("**≤ {} 天，尽快复核**", it.threshold)
                } else {
                    String::new()
                };
                l.push(format!(
                    "| {} | {} | {} | {} | {} | {} | {} |",
                    it.base.std_code,
                    it.base.name_cn,
                    it.base.source_lib,
                    it.base.state,
                    it.base.act_date,
                    it.countdown_days,
                    hint
                ));
            }
        },
    );
    section("状态迁移", model.transitions.is_empty(), &mut |l| {
        l.push("| 标准号 | 名称 | 来源库 | 状态 | 实施日 | 迁移 | 轮次 |".to_string());
        l.push("|---|---|---|---|---|---|---|".to_string());
        for it in &model.transitions {
            l.push(format!(
                "| {} | {} | {} | {} | {} | {} → {} | {} → {} |",
                it.base.std_code,
                it.base.name_cn,
                it.base.source_lib,
                it.base.state,
                it.base.act_date,
                it.old_state,
                it.new_state,
                py_s_opt(&it.prev_round),
                py_s_opt(&it.curr_round)
            ));
        }
    });
    section("字段变更", model.field_changes.is_empty(), &mut |l| {
        l.push("| 标准号 | 名称 | 来源库 | 状态 | 实施日 | 字段 | 旧值 | 新值 |".to_string());
        l.push("|---|---|---|---|---|---|---|---|".to_string());
        for it in &model.field_changes {
            l.push(format!(
                "| {} | {} | {} | {} | {} | {} | {} | {} |",
                it.base.std_code,
                it.base.name_cn,
                it.base.source_lib,
                it.base.state,
                it.base.act_date,
                it.field,
                it.old_value,
                it.new_value
            ));
        }
    });
    section(
        "消失（去抖确认）",
        model.disappeared.is_empty(),
        &mut |l| {
            l.push(format!("| {} |", COMMON_HEADERS.join(" | ")));
            l.push(format!("|{}", "---|".repeat(COMMON_HEADERS.len())));
            for it in &model.disappeared {
                l.push(format!(
                    "| {} | {} | {} | {} | {} |",
                    it.base.std_code,
                    it.base.name_cn,
                    it.base.source_lib,
                    it.base.state,
                    it.base.act_date
                ));
            }
        },
    );
    lines.push("---".to_string());
    lines.push(String::new());
    lines.push(format!("> {}", DISCLAIMER));
    lines.push(String::new());
    lines.join("\n")
}

const HTML_STYLE: &str = concat!(
    "body{font-family:'Microsoft YaHei',system-ui,sans-serif;margin:24px auto;max-width:960px;",
    "color:#222;line-height:1.5;padding:0 12px;}",
    "h1{border-bottom:2px solid #2a5db0;padding-bottom:6px;}",
    "h2{color:#2a5db0;margin-top:28px;}",
    "table{border-collapse:collapse;width:100%;margin:8px 0 16px;}",
    "th,td{border:1px solid #ccc;padding:5px 9px;text-align:left;font-size:14px;}",
    "th{background:#eef3fb;}",
    "tr:nth-child(even){background:#fafbfd;}",
    ".soon{color:#c0392b;font-weight:600;}",
    ".disclaimer{color:#666;font-size:13px;border-top:1px solid #ddd;margin-top:32px;padding-top:10px;}",
    ".empty{color:#888;}",
);

/// 中间报表模型 → HTML 日报（内联样式、零外链）。
pub fn render_html(model: &ReportModel) -> String {
    let esc = |t: &str| html_escape(t);
    let mut parts: Vec<String> = Vec::new();
    parts.push("<!DOCTYPE html>".to_string());
    parts.push("<html lang=\"zh-CN\">".to_string());
    parts.push("<head><meta charset=\"utf-8\">".to_string());
    parts.push("<title>标准变更日报</title>".to_string());
    parts.push(format!("<style>{}</style>", HTML_STYLE));
    parts.push("</head><body>".to_string());
    parts.push("<h1>标准变更日报</h1>".to_string());
    if let Some(today) = &model.today {
        if !today.is_empty() {
            parts.push(format!("<p>基准日期：{}</p>", esc(today)));
        }
    }
    let mut section = |title: &str, empty: bool, body: &mut dyn FnMut(&mut Vec<String>)| {
        parts.push(format!("<h2>{}</h2>", esc(title)));
        if empty {
            parts.push("<p class=\"empty\">（无）</p>".to_string());
            return;
        }
        body(&mut parts);
        parts.push("</table>".to_string());
    };
    section("新增标准", model.new_items.is_empty(), &mut |p| {
        p.push(format!(
            "<table><tr>{}</tr>",
            COMMON_HEADERS
                .iter()
                .map(|h| format!("<th>{}</th>", esc(h)))
                .collect::<String>()
        ));
        for it in &model.new_items {
            p.push(format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&it.base.std_code),
                esc(&it.base.name_cn),
                esc(&it.base.source_lib),
                esc(&it.base.state),
                esc(&it.base.act_date)
            ));
        }
    });
    section(
        "即将实施倒计时",
        model.countdown_items.is_empty(),
        &mut |p| {
            p.push("<table><tr><th>标准号</th><th>名称</th><th>来源库</th><th>状态</th><th>实施日</th><th>剩余天数</th><th>提示</th></tr>".to_string());
            for it in &model.countdown_items {
                let hint = if it.soon {
                    format!(
                        "<span class=\"soon\">≤ {} 天，尽快复核</span>",
                        it.threshold
                    )
                } else {
                    String::new()
                };
                p.push(format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&it.base.std_code),
                esc(&it.base.name_cn),
                esc(&it.base.source_lib),
                esc(&it.base.state),
                esc(&it.base.act_date),
                esc(&it.countdown_days.to_string()),
                hint
            ));
            }
        },
    );
    section("状态迁移", model.transitions.is_empty(), &mut |p| {
        p.push("<table><tr><th>标准号</th><th>名称</th><th>来源库</th><th>状态</th><th>实施日</th><th>迁移</th><th>轮次</th></tr>".to_string());
        for it in &model.transitions {
            p.push(format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{} → {}</td><td>{} → {}</td></tr>",
                esc(&it.base.std_code),
                esc(&it.base.name_cn),
                esc(&it.base.source_lib),
                esc(&it.base.state),
                esc(&it.base.act_date),
                esc(&it.old_state),
                esc(&it.new_state),
                esc(&py_s_opt(&it.prev_round)),
                esc(&py_s_opt(&it.curr_round))
            ));
        }
    });
    section("字段变更", model.field_changes.is_empty(), &mut |p| {
        p.push("<table><tr><th>标准号</th><th>名称</th><th>来源库</th><th>状态</th><th>实施日</th><th>字段</th><th>旧值</th><th>新值</th></tr>".to_string());
        for it in &model.field_changes {
            p.push(format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                esc(&it.base.std_code),
                esc(&it.base.name_cn),
                esc(&it.base.source_lib),
                esc(&it.base.state),
                esc(&it.base.act_date),
                esc(&it.field),
                esc(&it.old_value),
                esc(&it.new_value)
            ));
        }
    });
    section(
        "消失（去抖确认）",
        model.disappeared.is_empty(),
        &mut |p| {
            p.push(format!(
                "<table><tr>{}</tr>",
                COMMON_HEADERS
                    .iter()
                    .map(|h| format!("<th>{}</th>", esc(h)))
                    .collect::<String>()
            ));
            for it in &model.disappeared {
                p.push(format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                    esc(&it.base.std_code),
                    esc(&it.base.name_cn),
                    esc(&it.base.source_lib),
                    esc(&it.base.state),
                    esc(&it.base.act_date)
                ));
            }
        },
    );
    parts.push(format!("<p class=\"disclaimer\">{}</p>", esc(DISCLAIMER)));
    parts.push("</body></html>".to_string());
    parts.join("\n")
}
