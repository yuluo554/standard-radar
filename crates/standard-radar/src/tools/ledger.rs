//! 数据资产台账校验（`verify-ledger` 子命令；等价 legacy tools/verify_ledger.py）。

use crate::paths::data_root;
use crate::sha256::sha256_hex;
use std::path::{Path, PathBuf};

const CSV_HEADER: [&str; 6] = ["path", "sha256", "bytes", "origin", "origin_date", "note"];

fn rel_string(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn walk_files(dir: &Path, acc: &mut Vec<PathBuf>) {
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk_files(&p, acc);
            } else if p.is_file() {
                acc.push(p);
            }
        }
    }
}

/// 冻结资产文件（相对 data/ 的 '/'-分隔路径 → 绝对路径），按 legacy 迭代序。
pub fn iter_asset_files(data: &Path) -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for sub in ["snapshots", "fixtures"] {
        let root = data.join(sub);
        if !root.is_dir() {
            continue;
        }
        let mut files: Vec<PathBuf> = Vec::new();
        walk_files(&root, &mut files);
        let mut rels: Vec<(String, PathBuf)> = files
            .into_iter()
            .map(|p| (rel_string(&data.join(sub), &p), p))
            .collect();
        rels.sort_by(|a, b| a.0.cmp(&b.0));
        for (rel, p) in rels {
            out.push((format!("{}/{}", sub, rel), p));
        }
    }
    out
}

fn parse_csv_line(line: &str) -> Vec<String> {
    let mut fields: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == ',' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(c);
        }
    }
    fields.push(cur);
    fields
}

fn load_ledger(path: &Path) -> Result<Vec<(String, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}", e))?;
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut lines = text.split('\n').peekable();
    let _header = lines.next();
    let header_fields: Vec<String> = match text.lines().next() {
        Some(h) => parse_csv_line(h.trim_end_matches('\r')),
        None => Vec::new(),
    };
    let path_idx = header_fields.iter().position(|h| h == "path").unwrap_or(0);
    let sha_idx = header_fields
        .iter()
        .position(|h| h == "sha256")
        .unwrap_or(1);
    for line in lines {
        let line = line.trim_end_matches('\r');
        if line.is_empty() {
            continue;
        }
        let fields = parse_csv_line(line);
        let rel = fields.get(path_idx).cloned().unwrap_or_default();
        let sha = fields.get(sha_idx).cloned().unwrap_or_default();
        rows.push((rel, sha));
    }
    Ok(rows)
}

fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 重建台账（指定 data 目录；供 CLI 与测试共用）。
pub fn rebuild_at(data: &Path, out: &mut String) -> i32 {
    let files = iter_asset_files(data);
    let mut lines: Vec<String> = Vec::new();
    lines.push(CSV_HEADER.join(","));
    for (rel, path) in &files {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                out.push_str(&format!("{}\n", e));
                return 1;
            }
        };
        let digest = sha256_hex(&bytes);
        let (origin, origin_date, note) = if rel.starts_with("snapshots/raw/") {
            (
                "capture_snapshots.py（活网捕获 2026-10-15；meta 见同名 *.meta.json）",
                "2026-10-15",
                "真实捕获留证（仅元数据；样本非真值基准输入）",
            )
        } else if rel.starts_with("snapshots/pairs/") || rel.starts_with("fixtures/") {
            (
                "gen_snapshot_pairs.py（确定性合成；--check 位级一致守门）",
                "2026-10-15",
                "受控真值基准输入（快照样本，非真实标准）",
            )
        } else {
            ("unknown", "", "")
        };
        let fields = [
            rel.clone(),
            digest,
            bytes.len().to_string(),
            origin.to_string(),
            origin_date.to_string(),
            note.to_string(),
        ];
        lines.push(
            fields
                .iter()
                .map(|f| csv_field(f))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    let ledger_path = data.join("assets-ledger.csv");
    let mut text = lines.join("\n");
    text.push('\n');
    if let Err(e) = std::fs::write(&ledger_path, text.as_bytes()) {
        out.push_str(&format!("{}\n", e));
        return 1;
    }
    out.push_str(&format!(
        "台账重建：{} 个资产 → data/assets-ledger.csv\n",
        files.len()
    ));
    0
}

/// 校验台账（指定 data 目录；供 CLI 与测试共用）。
pub fn verify_at(data: &Path, out: &mut String) -> i32 {
    let ledger_path = data.join("assets-ledger.csv");
    if !ledger_path.is_file() {
        out.push_str("台账不存在：assets-ledger.csv（先运行 --update 重建）\n");
        return 1;
    }
    let ledger = match load_ledger(&ledger_path) {
        Ok(l) => l,
        Err(e) => {
            out.push_str(&format!("{}\n", e));
            return 1;
        }
    };
    let mut problems: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for (rel, path) in iter_asset_files(data) {
        seen.push(rel.clone());
        let expected = match ledger.iter().find(|(r, _)| *r == rel) {
            Some((_, s)) => s.clone(),
            None => {
                problems.push(format!("未登记: {}", rel));
                continue;
            }
        };
        let actual = match std::fs::read(&path) {
            Ok(b) => sha256_hex(&b),
            Err(e) => {
                problems.push(format!("{}: {}", rel, e));
                continue;
            }
        };
        if actual != expected {
            problems.push(format!(
                "sha256 不一致: {} (台账={} 实算={})",
                rel,
                &expected[..expected.len().min(12)],
                &actual[..actual.len().min(12)]
            ));
        }
    }
    for (rel, _) in &ledger {
        if !seen.contains(rel) {
            problems.push(format!("台账登记但文件缺失: {}", rel));
        }
    }
    if !problems.is_empty() {
        for p in &problems {
            out.push_str(&format!("[fail] {}\n", p));
        }
        out.push_str(&format!(
            "台账校验失败：{} 个问题（冻结半区字节漂移或台账过期）\n",
            problems.len()
        ));
        return 1;
    }
    out.push_str(&format!(
        "台账校验通过：{} 个资产 sha256 复算一致\n",
        seen.len()
    ));
    0
}

pub fn run(args: &[String], out: &mut String, err: &mut String) -> i32 {
    let mut update = false;
    for a in args {
        match a.as_str() {
            "--update" => update = true,
            "-h" | "--help" => {
                out.push_str("usage: standard-radar verify-ledger [-h] [--update]\n");
                return 0;
            }
            other => {
                err.push_str(&format!(
                    "standard-radar verify-ledger: error: unrecognized arguments: {}\n",
                    other
                ));
                return 2;
            }
        }
    }
    let data = data_root();
    if update {
        rebuild_at(&data, out)
    } else {
        verify_at(&data, out)
    }
}
