//! 快照存储（snapshot）：轮次标识递增 R0001…，快照文件字节稳定，事件流 append-only。

use crate::models::StandardEntry;
use crate::pyfmt::dumps_default;
use organ_core::json::{self, py_repr_str, JsonValue};
use std::path::{Path, PathBuf};

pub const SCHEMA_VERSION: i64 = 1;
pub const STORE_VERSION: i64 = 1;
pub const SNAPSHOTS_DIR: &str = "snapshots";
pub const EVENTS_DIR: &str = "events";
pub const EVENTS_FILE: &str = "events.jsonl";
pub const RAW_DIR: &str = "raw";
pub const STORE_META_FILE: &str = "meta.json";

#[derive(Debug, Clone)]
pub struct SnapshotError(pub String);

impl std::fmt::Display for SnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

fn write_json(path: &Path, obj: &JsonValue) -> Result<(), SnapshotError> {
    let mut text = obj.to_python();
    text.push('\n');
    std::fs::write(path, text.as_bytes()).map_err(|e| SnapshotError(format!("{}", e)))?;
    Ok(())
}

/// 确保 store 目录结构在位（幂等）；写 store meta（已存在不覆盖）。
pub fn init_store(store: &Path) -> Result<PathBuf, SnapshotError> {
    for sub in [SNAPSHOTS_DIR, EVENTS_DIR, RAW_DIR] {
        std::fs::create_dir_all(store.join(sub))
            .map_err(|e| SnapshotError(format!("{}: {}", path_str(&store.join(sub)), e)))?;
    }
    let meta_path = store.join(STORE_META_FILE);
    if !meta_path.exists() {
        let meta = JsonValue::Object(vec![
            ("store_version".into(), JsonValue::Int(STORE_VERSION)),
            ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
            (
                "note".into(),
                JsonValue::Str(
                    "standard-radar 本地 store：snapshots/ 轮次快照 + events/ 事件流 + raw/ 抓取留证"
                        .into(),
                ),
            ),
        ]);
        write_json(&meta_path, &meta)?;
    }
    Ok(store.to_path_buf())
}

fn round_name_digits(name: &str) -> Option<i64> {
    let rest = name.strip_prefix('R')?;
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<i64>().ok()
}

/// 下一轮次号 R####（递增，非时间戳；扫描 snapshots/ 与 raw/ 取最大）。
pub fn next_round_id(store: &Path) -> String {
    let mut n: i64 = 0;
    for sub in [SNAPSHOTS_DIR, RAW_DIR] {
        let root = store.join(sub);
        if !root.is_dir() {
            continue;
        }
        if let Ok(rd) = std::fs::read_dir(&root) {
            for entry in rd.flatten() {
                let p = entry.path();
                let name = if p.is_file() {
                    p.file_stem()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                } else {
                    p.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default()
                };
                if let Some(v) = round_name_digits(&name) {
                    if v > n {
                        n = v;
                    }
                }
            }
        }
    }
    format!("R{:04}", n + 1)
}

pub fn snapshot_path(store: &Path, round_id: &str) -> PathBuf {
    store.join(SNAPSHOTS_DIR).join(format!("{}.json", round_id))
}

/// 一轮条目集 → store/snapshots/R####.json（已存在则报错——轮次不可覆盖改写）。
pub fn save_round(
    store: &Path,
    round_id: &str,
    entries: &[StandardEntry],
    meta: Option<&JsonValue>,
) -> Result<PathBuf, SnapshotError> {
    init_store(store)?;
    let path = snapshot_path(store, round_id);
    if path.exists() {
        return Err(SnapshotError(format!(
            "轮次已存在，不可覆盖：{}",
            path_str(&path)
        )));
    }
    let meta_val = meta
        .cloned()
        .unwrap_or_else(|| JsonValue::Object(Vec::new()));
    let doc = JsonValue::Object(vec![
        ("schema_version".into(), JsonValue::Int(SCHEMA_VERSION)),
        ("meta".into(), meta_val),
        ("round_id".into(), JsonValue::Str(round_id.to_string())),
        ("entry_count".into(), JsonValue::Int(entries.len() as i64)),
        (
            "entries".into(),
            JsonValue::Array(entries.iter().map(|e| e.to_json()).collect()),
        ),
    ]);
    write_json(&path, &doc)?;
    Ok(path)
}

fn json_is_one(v: Option<&JsonValue>) -> bool {
    match v {
        Some(JsonValue::Int(i)) => *i == 1,
        Some(JsonValue::Float(f)) => *f == 1.0,
        Some(JsonValue::Bool(b)) => *b,
        _ => false,
    }
}

fn decode_err_repr(bytes: &[u8], err: &std::str::Utf8Error) -> String {
    let pos = err.valid_up_to();
    let bad = bytes.get(pos).copied().unwrap_or(0);
    let reason = match err.error_len() {
        None => "unexpected end of data",
        Some(_) => "invalid start byte",
    };
    format!(
        "UnicodeDecodeError({}, b'\\x{:02x}', {}, {}, {})",
        py_repr_str("utf-8"),
        bad,
        pos,
        pos + 1,
        py_repr_str(reason)
    )
}

/// 加载一轮快照 → (条目列表, meta)；schema 版本/JSON 不符显式报错。
pub fn load_round(
    store: &Path,
    round_id: &str,
) -> Result<(Vec<StandardEntry>, JsonValue), SnapshotError> {
    let path = snapshot_path(store, round_id);
    if !path.is_file() {
        return Err(SnapshotError(format!(
            "快照轮次不存在：{}",
            path_str(&path)
        )));
    }
    let bytes = std::fs::read(&path).map_err(|e| {
        SnapshotError(format!(
            "快照文件不可解析（{}）：OSError({})",
            path_str(&path),
            py_repr_str(&e.to_string())
        ))
    })?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(t) => t.to_string(),
        Err(e) => {
            return Err(SnapshotError(format!(
                "快照文件不可解析（{}）：{}",
                path_str(&path),
                decode_err_repr(&bytes, &e)
            )))
        }
    };
    let doc = match json::parse(&text) {
        Ok(d) => d,
        Err(e) => {
            return Err(SnapshotError(format!(
                "快照文件不可解析（{}）：JSONDecodeError({})",
                path_str(&path),
                py_repr_str(&e.to_string())
            )))
        }
    };
    let version = match &doc {
        JsonValue::Object(pairs) => pairs
            .iter()
            .find(|(k, _)| k == "schema_version")
            .map(|(_, v)| v),
        _ => None,
    };
    if doc.as_object().is_none() || !json_is_one(version) {
        let shown = match version {
            Some(v) => v.py_repr(),
            None => "None".to_string(),
        };
        return Err(SnapshotError(format!(
            "快照 schema 版本不符：期望 1，文件 {}（{}）",
            shown,
            path_str(&path)
        )));
    }
    let entries_val = doc.get("entries");
    let entries_arr = match entries_val.and_then(|v| v.as_array()) {
        Some(a) => a,
        None => {
            return Err(SnapshotError(format!(
                "快照条目结构损坏（{}）：KeyError({})",
                path_str(&path),
                py_repr_str("entries")
            )));
        }
    };
    let mut entries = Vec::with_capacity(entries_arr.len());
    for item in entries_arr {
        match StandardEntry::from_json(item) {
            Ok(e) => entries.push(e),
            Err(repr) => {
                return Err(SnapshotError(format!(
                    "快照条目结构损坏（{}）：{}",
                    path_str(&path),
                    repr
                )))
            }
        }
    }
    let meta = match doc.get("meta") {
        Some(v) if v.truthy() => v.clone(),
        _ => JsonValue::Object(Vec::new()),
    };
    Ok((entries, meta))
}

/// 加载多轮（默认全部轮次，按轮次号升序）。
pub fn load_rounds(store: &Path) -> Result<Vec<(String, Vec<StandardEntry>)>, SnapshotError> {
    let root = store.join(SNAPSHOTS_DIR);
    let mut ids: Vec<String> = Vec::new();
    if root.is_dir() {
        if let Ok(rd) = std::fs::read_dir(&root) {
            for entry in rd.flatten() {
                let p = entry.path();
                if !p.is_file() {
                    continue;
                }
                let name = match p.file_name().and_then(|s| s.to_str()) {
                    Some(n) => n.to_string(),
                    None => continue,
                };
                let stem = match name.strip_suffix(".json") {
                    Some(s) => s.to_string(),
                    None => continue,
                };
                if !stem.starts_with('R') {
                    continue;
                }
                let rest = &stem[1..];
                if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                ids.push(stem);
            }
        }
    }
    ids.sort();
    let mut out = Vec::with_capacity(ids.len());
    for rid in ids {
        let (entries, _meta) = load_round(store, &rid)?;
        out.push((rid, entries));
    }
    Ok(out)
}

/// std_id → 条目（diff 对齐键；同 id 重复 = store 损坏，显式报错）。
pub fn entries_by_id(
    entries: &[StandardEntry],
) -> Result<std::collections::BTreeMap<String, StandardEntry>, SnapshotError> {
    let mut out = std::collections::BTreeMap::new();
    for e in entries {
        if out.contains_key(e.std_id()) {
            return Err(SnapshotError(format!(
                "std_id 重复（快照损坏）：{}",
                e.std_id()
            )));
        }
        out.insert(e.std_id().to_string(), e.clone());
    }
    Ok(out)
}

/// 事件字典列表追加进 events.jsonl（append-only；返回追加条数）。
pub fn append_events(store: &Path, events: &[JsonValue]) -> Result<usize, SnapshotError> {
    init_store(store)?;
    let events_path = store.join(EVENTS_DIR).join(EVENTS_FILE);
    if events.is_empty() {
        return Ok(0);
    }
    let mut buf = String::new();
    for row in events {
        buf.push_str(&dumps_default(row));
        buf.push('\n');
    }
    use std::io::Write;
    let mut fh = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&events_path)
        .map_err(|e| SnapshotError(format!("{}", e)))?;
    fh.write_all(buf.as_bytes())
        .map_err(|e| SnapshotError(format!("{}", e)))?;
    Ok(events.len())
}

/// 读事件流（可按 std_id 过滤）。
pub fn read_events(store: &Path, std_id: Option<&str>) -> Result<Vec<JsonValue>, SnapshotError> {
    let events_path = store.join(EVENTS_DIR).join(EVENTS_FILE);
    if !events_path.is_file() {
        return Ok(Vec::new());
    }
    let bytes = std::fs::read(&events_path).map_err(|e| SnapshotError(format!("{}", e)))?;
    let text = String::from_utf8_lossy(&bytes).to_string();
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let row = json::parse(line).map_err(|e| {
            SnapshotError(format!(
                "事件流不可解析（{}）：JSONDecodeError({})",
                path_str(&events_path),
                py_repr_str(&e.to_string())
            ))
        })?;
        if let Some(filter) = std_id {
            let got = row.get("std_id").and_then(|v| v.as_str());
            if got != Some(filter) {
                continue;
            }
        }
        out.push(row);
    }
    Ok(out)
}
