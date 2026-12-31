//! CLI contract, end-to-end pipeline (snapshot -> diff -> report) and error paths.

mod common;
use common::*;

use organ_core::json;
use standard_radar::cli::{self, EXIT_OK};
use standard_radar::report::DISCLAIMER;

fn seed_pairs_store(base: &std::path::Path) -> std::path::PathBuf {
    let store = base.join("store");
    let snaps = store.join("snapshots");
    std::fs::create_dir_all(&snaps).unwrap();
    for rnd in ["R1", "R2", "R3"] {
        std::fs::copy(
            repo_data()
                .join("snapshots")
                .join("pairs")
                .join("rounds")
                .join(format!("{}.json", rnd)),
            snaps.join(format!("{}.json", rnd)),
        )
        .unwrap();
    }
    store
}

fn seed_raw_store(base: &std::path::Path) -> std::path::PathBuf {
    let store = base.join("store");
    let raw = store.join("raw").join("R0001");
    std::fs::create_dir_all(&raw).unwrap();
    for lib in ["gb", "hb"] {
        for page in ["p1", "p2"] {
            std::fs::copy(
                repo_data()
                    .join("snapshots")
                    .join("raw")
                    .join(lib)
                    .join(format!("{}-{}.json", lib, page)),
                raw.join(format!("{}-{}.json", lib, page)),
            )
            .unwrap();
        }
    }
    store
}

// ---------------- CLI contract ----------------

#[test]
fn version_flag() {
    let o = run_cli(&["--version"]);
    assert_eq!(o.code, EXIT_OK);
    assert_eq!(
        stdout_str(&o),
        format!("standard-radar {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(stderr_str(&o).is_empty());
}

#[test]
fn no_args_prints_help_and_exits_2() {
    let o = run_cli(&[]);
    assert_eq!(o.code, 2);
    let out = stdout_str(&o);
    assert!(out.starts_with("usage: standard-radar [-h] [--version] 命令 ...\n"));
    assert!(out.contains("fetch     抓取 GB/HB 双库（已转正 M2）"));
    assert!(out.contains("--version   show program's version number and exit"));
    assert!(stderr_str(&o).is_empty());
}

#[test]
fn help_flag_exits_0_same_text() {
    let a = run_cli(&["--help"]);
    let b = run_cli(&[]);
    assert_eq!(a.code, 0);
    assert_eq!(stdout_str(&a), stdout_str(&b));
    let h = run_cli(&["-h"]);
    assert_eq!(h.code, 0);
}

#[test]
fn subcommand_help_texts() {
    for (cmd, first_line) in [
        ("fetch", "usage: standard-radar fetch [-h] [--store DIR] [-v] [--source {gb,hb,both}]\n                            [--page-size N] [--max-pages N]\n"),
        ("snapshot", "usage: standard-radar snapshot [-h] [--store DIR] [-v] [--round R####]\n"),
        ("diff", "usage: standard-radar diff [-h] [--store DIR] [-v] [--from R####] [--to R####]\n"),
        ("parse", "usage: standard-radar parse [-h] [--store DIR] [-v] 标准号 [标准号 ...]\n"),
        ("report", "usage: standard-radar report [-h] [--store DIR] [-v] [--format {md,html,both}]\n                             [--out DIR] [--subscriptions FILE]\n"),
        ("run", "usage: standard-radar run [-h] [--store DIR] [-v] [--source {gb,hb,both}]\n                          [--page-size N] [--max-pages N]\n                          [--subscriptions FILE] [--format {md,html,both}]\n                          [--out DIR]\n"),
        ("selftest", "usage: standard-radar selftest [-h] [--store DIR] [-v]\n"),
        ("benchmark", "usage: standard-radar benchmark [-h] [--json] [--check]\n"),
        ("verify-ledger", "usage: standard-radar verify-ledger [-h] [--update]\n"),
        ("gen-pairs", "usage: standard-radar gen-pairs [-h] [--check]\n"),
        ("capture", "usage: standard-radar capture [-h] [--lib {gb,hb,both}] [--pages N] [--page-size N]\n"),
    ] {
        let o = run_cli(&[cmd, "--help"]);
        assert_eq!(o.code, 0, "{} --help", cmd);
        assert!(stdout_str(&o).starts_with(first_line), "{} help mismatch: {:?}", cmd, stdout_str(&o));
        assert!(stderr_str(&o).is_empty());
    }
}

#[test]
fn unknown_command_exits_2() {
    let o = run_cli(&["nosuch"]);
    assert_eq!(o.code, 2);
    let err = stderr_str(&o);
    assert!(err.starts_with("usage: standard-radar [-h] [--version] 命令 ...\n"));
    assert!(err
        .contains("standard-radar: error: argument 命令: invalid choice: 'nosuch' (choose from "));
    assert!(err.contains("'fetch', 'snapshot', 'diff', 'parse', 'report', 'run', 'selftest'"));
    assert!(stdout_str(&o).is_empty());
}

#[test]
fn usage_errors_match_argparse_shape() {
    let cases: Vec<(Vec<&str>, &str)> = vec![
        (vec!["parse"], "standard-radar parse: error: the following arguments are required: 标准号\n"),
        (vec!["report", "--format", "xml"], "standard-radar report: error: argument --format: invalid choice: 'xml' (choose from 'md', 'html', 'both')\n"),
        (vec!["fetch", "--source", "xx"], "standard-radar fetch: error: argument --source: invalid choice: 'xx' (choose from 'gb', 'hb', 'both')\n"),
        (vec!["fetch", "--page-size", "abc"], "standard-radar fetch: error: argument --page-size: invalid int value: 'abc'\n"),
        (vec!["diff", "--store"], "standard-radar diff: error: argument --store: expected one argument\n"),
        (vec!["selftest", "--bogus"], "standard-radar: error: unrecognized arguments: --bogus\n"),
        (vec!["capture", "--lib", "zz"], "standard-radar capture: error: argument --lib: invalid choice: 'zz' (choose from 'both', 'gb', 'hb')\n"),
    ];
    for (args, expected_tail) in cases {
        let o = run_cli(&args);
        assert_eq!(o.code, 2, "{:?}", args);
        let err = stderr_str(&o);
        assert!(
            err.ends_with(expected_tail),
            "args {:?} stderr: {:?}",
            args,
            err
        );
        assert!(stdout_str(&o).is_empty());
    }
}

#[test]
fn parse_command_output() {
    let o = run_cli(&[
        "parse",
        "GB/T 48222-2026",
        "MH/T1090—2026",
        "HB 30021—2021",
        "bad",
        "GB/T 48222-2025",
    ]);
    assert_eq!(o.code, 0);
    let out = stdout_str(&o);
    assert!(out.contains("[parse] GB/T 48222-2026 -> code=GB/T ordinal=48222 year=2026\n"));
    assert!(out.contains("[parse] MH/T1090—2026 -> code=MH/T ordinal=1090 year=2026\n"));
    assert!(out.contains("[parse] HB 30021—2021 -> code=HB ordinal=30021 year=2021\n"));
    assert!(out.contains("[parse] bad -> pending（解析失败，原样保留）\n"));
    assert!(out.contains("[parse] 版本序列 GBT48222：旧→新 GB/T 48222-2025 | GB/T 48222-2026\n"));
    assert!(out.contains("[parse] 版本序列 MHT1090：旧→新 MH/T1090—2026\n"));
}

#[test]
fn options_accept_equals_form_and_verbose() {
    let tmp = temp_dir("cli-opts");
    let store = tmp.join("s");
    let o = run_cli(&[
        "selftest",
        &format!("--store={}", store.to_string_lossy()),
        "-v",
    ]);
    assert_eq!(o.code, 0);
    assert!(stdout_str(&o).contains("自检通过"));
}

#[test]
fn selftest_ok_and_fail() {
    let tmp = temp_dir("selftest");
    let store = tmp.join("store");
    let o = run_cli(&["selftest", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 0);
    let out = stdout_str(&o);
    assert!(out.starts_with(&format!(
        "standard-radar {} selftest\n",
        env!("CARGO_PKG_VERSION")
    )));
    assert!(out.contains("[ok] "));
    assert!(out.contains("[info] 输出编码: stdout=utf-8, stderr=utf-8\n"));
    assert!(out.contains("[ok] store 目录可写: "));
    assert!(out.contains("[info] 仓库数据目录可见: data/README.md\n"));
    assert!(out.ends_with("自检通过\n"));
    assert!(!store.join(".selftest_probe").exists());

    // store path blocked by an existing file -> FAIL item + exit 1
    let blocker = tmp.join("blocker");
    std::fs::write(&blocker, b"x").unwrap();
    let o = run_cli(&["selftest", "--store", &blocker.to_string_lossy()]);
    assert_eq!(o.code, 1);
    let out = stdout_str(&o);
    assert!(out.contains("[FAIL] store 目录不可写: "));
    assert!(out.contains("自检未通过：1 项 FAIL\n"));
}

#[cfg(not(feature = "fetch"))]
#[test]
fn fetch_and_run_need_fetch_feature_in_offline_build() {
    let tmp = temp_dir("nofetch");
    let store = tmp.join("store");
    let o = run_cli(&["fetch", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 3);
    assert!(stderr_str(&o).contains("未启用 fetch feature"));
    let o = run_cli(&["run", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 3);
    let err = stderr_str(&o);
    assert!(err.contains("未启用 fetch feature"));
    assert!(err.contains("[run] fetch 失败，中止（不产出日报）。"));
    let o = run_cli(&["capture"]);
    assert_eq!(o.code, 3);
}

// ---------------- pipeline ----------------

#[test]
fn snapshot_from_real_capture_pages() {
    let tmp = temp_dir("snap");
    let store = seed_raw_store(&tmp);
    let o = run_cli(&["snapshot", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    let out = stdout_str(&o);
    assert!(out.starts_with("[snapshot] R0001: entries="), "{}", out);
    assert!(out.contains(" skipped_mapping=0 -> "), "{}", out);
    assert!(out.contains("R0001.json"), "{}", out);
    let path = store.join("snapshots").join("R0001.json");
    let doc = json::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let mut expected_rows = 0usize;
    for lib in ["gb", "hb"] {
        for page in ["p1", "p2"] {
            let raw = json::parse(
                &std::fs::read_to_string(
                    repo_data()
                        .join("snapshots")
                        .join("raw")
                        .join(lib)
                        .join(format!("{}-{}.json", lib, page)),
                )
                .unwrap(),
            )
            .unwrap();
            expected_rows += raw.get("rows").unwrap().as_array().unwrap().len();
        }
    }
    assert_eq!(
        doc.get("entry_count").unwrap().as_i64(),
        Some(expected_rows as i64)
    );
    let entries = doc.get("entries").unwrap().as_array().unwrap();
    assert_eq!(entries.len(), expected_rows);
    let meta = doc.get("meta").unwrap();
    assert_eq!(meta.get("source").unwrap().as_str(), Some("fetch-evidence"));
    assert_eq!(meta.get("raw_round").unwrap().as_str(), Some("R0001"));
    assert_eq!(meta.get("skipped_mapping").unwrap().as_i64(), Some(0));
    let page_files: Vec<&str> = meta
        .get("page_files")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        page_files,
        vec!["gb-p1.json", "gb-p2.json", "hb-p1.json", "hb-p2.json"]
    );
    // GB dept is pending, HB dept is populated; extra values are strings
    let first_gb = entries
        .iter()
        .find(|e| e.get("source_lib").unwrap().as_str() == Some("GB"))
        .unwrap();
    assert_eq!(first_gb.get("dept").unwrap().as_str(), Some("pending"));
    let first_hb = entries
        .iter()
        .find(|e| e.get("source_lib").unwrap().as_str() == Some("HB"))
        .unwrap();
    assert!(first_hb.get("dept").unwrap().as_str().unwrap() != "pending");

    // second snapshot of the same round is refused
    let o = run_cli(&[
        "snapshot",
        "--store",
        &store.to_string_lossy(),
        "--round",
        "R0001",
    ]);
    assert_eq!(o.code, 1);
    assert!(stderr_str(&o).starts_with("轮次已存在，不可覆盖："));
    // missing round dir
    let o = run_cli(&[
        "snapshot",
        "--store",
        &store.to_string_lossy(),
        "--round",
        "R9999",
    ]);
    assert_eq!(o.code, 1);
    assert!(stderr_str(&o).starts_with("fetch 留证轮次不存在："));
    // no raw at all
    let empty = tmp.join("empty");
    let o = run_cli(&["snapshot", "--store", &empty.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert_eq!(
        stderr_str(&o),
        "store/raw/ 下没有 fetch 轮次留证；先运行 fetch。\n"
    );
}

#[test]
fn snapshot_error_paths_for_bad_pages() {
    let tmp = temp_dir("snapbad");
    let store = tmp.join("store");
    let raw = store.join("raw").join("R0002");
    std::fs::create_dir_all(&raw).unwrap();
    std::fs::write(raw.join("gb-p1.json"), b"{oops").unwrap();
    let o = run_cli(&["snapshot", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 1);
    let err = stderr_str(&o);
    assert!(
        err.starts_with("留证页不可解析（gb-p1.json）：JSONDecodeError('Expecting property name"),
        "{}",
        err
    );

    // page without rows key
    std::fs::write(raw.join("gb-p1.json"), br#"{"total": 0}"#).unwrap();
    let o = run_cli(&["snapshot", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert!(
        stderr_str(&o).contains("KeyError('rows')"),
        "{}",
        stderr_str(&o)
    );

    // unknown lib file is skipped with a warning; valid page still yields a snapshot
    std::fs::write(raw.join("gb-p1.json"), br#"{"rows": []}"#).unwrap();
    std::fs::write(raw.join("foo-p1.json"), br#"{"rows": []}"#).unwrap();
    let o = run_cli(&[
        "snapshot",
        "--store",
        &store.to_string_lossy(),
        "--round",
        "R0002",
    ]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    assert!(stderr_str(&o).contains("未知库别留证文件（跳过）：foo-p1.json\n"));
    assert!(stdout_str(&o).contains("[snapshot] R0002: entries=0 skipped_mapping=0"));

    // empty round dir -> "无页文件"
    let raw3 = store.join("raw").join("R0003");
    std::fs::create_dir_all(&raw3).unwrap();
    let o = run_cli(&[
        "snapshot",
        "--store",
        &store.to_string_lossy(),
        "--round",
        "R0003",
    ]);
    assert_eq!(o.code, 1);
    assert!(stderr_str(&o).contains("留证轮次 R0003 无页文件（该轮可能两库全失败）。"));
}

#[test]
fn diff_full_replay_and_span_and_baseline() {
    let tmp = temp_dir("diff");
    let store = seed_pairs_store(&tmp);
    let o = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    let out = stdout_str(&o);
    assert!(out.contains("[diff] new S10 (GB) R1 -> R2\n"), "{}", out);
    assert!(out.contains("[diff] new S11 (HB) R1 -> R2\n"));
    assert!(out.contains("[diff] new S12 (GB) R1 -> R2\n"));
    assert!(
        out.contains("[diff] field_changed S30 state: 即将实施 -> 现行 (R1 -> R2)\n"),
        "{}",
        out
    );
    assert!(out.contains("[diff] state_transition S30 (GB) 即将实施 -> 现行 (R1 -> R2)\n"));
    assert!(
        out.contains("[diff] field_changed S31 act_date: 2026-12-01 -> 2027-02-01 (R1 -> R2)\n")
    );
    assert!(out.contains(
        "[diff] field_changed S32 std_code: GB/T 30032-2020 -> GB/T 30032-2025 (R1 -> R2)\n"
    ));
    assert!(out.contains("[diff] field_changed S33 name_cn: 合成样本：名称调整前条目 -> 合成样本：名称调整后条目 (R1 -> R2)\n"));
    assert!(out.contains("[diff] disappeared S20 (GB) R2 -> R3\n"));
    assert!(out.contains("[diff] disappeared S21 (HB) R2 -> R3\n"));
    assert!(
        out.contains("[diff] state_transition S32 (GB) 现行 -> 即将实施 (R1 -> R2)\n"),
        "{}",
        out
    );
    assert!(
        out.ends_with("[diff] 全序列重放 R1..R3：事件 11 条（已追加事件流）。\n"),
        "{}",
        out
    );
    let events_text = std::fs::read_to_string(store.join("events").join("events.jsonl")).unwrap();
    assert_eq!(events_text.lines().count(), 11);

    // second run appends the same rows again (append-only, idempotent stdout)
    let o2 = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    assert_eq!(o2.code, 0);
    assert_eq!(stdout_str(&o2), out);
    let events_text = std::fs::read_to_string(store.join("events").join("events.jsonl")).unwrap();
    assert_eq!(events_text.lines().count(), 22);

    // span R1 -> R3
    let o = run_cli(&[
        "diff",
        "--store",
        &store.to_string_lossy(),
        "--from",
        "R1",
        "--to",
        "R3",
    ]);
    assert_eq!(o.code, 0);
    let out = stdout_str(&o);
    assert!(
        out.ends_with("[diff] R1 -> R3（两端视图）：事件 10 条（已追加事件流）。\n"),
        "{}",
        out
    );
    assert!(out.contains("[diff] disappeared S20 (GB) R1 -> R3\n"));
    assert!(out.contains("[diff] state_transition S30 (GB) 即将实施 -> 现行 (R1 -> R3)\n"));
    assert!(!out.contains("S12"));

    // only-one-round baseline message (fresh store)
    let one = tmp.join("one");
    std::fs::create_dir_all(one.join("snapshots")).unwrap();
    std::fs::copy(
        repo_data()
            .join("snapshots")
            .join("pairs")
            .join("rounds")
            .join("R1.json"),
        one.join("snapshots").join("R1.json"),
    )
    .unwrap();
    let o = run_cli(&["diff", "--store", &one.to_string_lossy()]);
    assert_eq!(o.code, 0);
    assert_eq!(
        stdout_str(&o),
        "[diff] 仅一轮快照（R1）：首轮建立基线，不产生事件（K4）。\n"
    );
    assert!(!one.join("events").join("events.jsonl").exists());
}

#[test]
fn diff_error_paths() {
    let tmp = temp_dir("differr");
    let store = seed_pairs_store(&tmp);
    let o = run_cli(&["diff", "--store", &store.to_string_lossy(), "--from", "R1"]);
    assert_eq!(o.code, 2);
    assert_eq!(stderr_str(&o), "--from 与 --to 必须同时给出。\n");
    let o = run_cli(&[
        "diff",
        "--store",
        &store.to_string_lossy(),
        "--from",
        "R1",
        "--to",
        "R9",
    ]);
    assert_eq!(o.code, 1);
    assert_eq!(stderr_str(&o), "指定轮次不存在：R9\n");
    let o = run_cli(&[
        "diff",
        "--store",
        &store.to_string_lossy(),
        "--from",
        "R0",
        "--to",
        "R2",
    ]);
    assert_eq!(o.code, 1);
    assert_eq!(stderr_str(&o), "指定轮次不存在：R0\n");
    let empty = tmp.join("empty");
    let o = run_cli(&["diff", "--store", &empty.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert_eq!(
        stderr_str(&o),
        "store/snapshots/ 下没有快照轮次；先运行 snapshot。\n"
    );

    let bad = tmp.join("bad");
    std::fs::create_dir_all(bad.join("snapshots")).unwrap();
    std::fs::write(bad.join("snapshots").join("R0001.json"), b"{oops").unwrap();
    let o = run_cli(&["diff", "--store", &bad.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert!(
        stderr_str(&o).starts_with("快照文件不可解析（"),
        "{}",
        stderr_str(&o)
    );

    std::fs::write(
        bad.join("snapshots").join("R0001.json"),
        br#"{"schema_version": 2, "entries": []}"#,
    )
    .unwrap();
    let o = run_cli(&["diff", "--store", &bad.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert!(stderr_str(&o).contains("快照 schema 版本不符：期望 1，文件 2（"));

    // duplicate std_id in a snapshot
    std::fs::write(
        bad.join("snapshots").join("R0001.json"),
        br#"{"schema_version": 1, "entries": [
            {"std_id":"S1","source_lib":"GB","std_code":"X","name_cn":"N"},
            {"std_id":"S1","source_lib":"GB","std_code":"X","name_cn":"N"}
        ]}"#,
    )
    .unwrap();
    // single round is treated as the first-round baseline before entry validation
    let o = run_cli(&["diff", "--store", &bad.to_string_lossy()]);
    assert_eq!(o.code, 0);
    assert!(stdout_str(&o).contains("首轮建立基线"));
    // with a second round the duplicate std_id is reported
    std::fs::write(
        bad.join("snapshots").join("R0002.json"),
        br#"{"schema_version": 1, "entries": [
            {"std_id":"S1","source_lib":"GB","std_code":"X","name_cn":"N"},
            {"std_id":"S1","source_lib":"GB","std_code":"X","name_cn":"N"}
        ]}"#,
    )
    .unwrap();
    let o = run_cli(&["diff", "--store", &bad.to_string_lossy()]);
    assert_eq!(o.code, 1);
    assert_eq!(stderr_str(&o), "std_id 重复（快照损坏）：S1\n");
}

#[test]
fn report_writes_md_and_html_with_expected_content() {
    let tmp = temp_dir("report");
    let store = seed_pairs_store(&tmp);
    let o = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    assert_eq!(o.code, 0);
    let out_dir = tmp.join("reports");
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--format",
        "both",
        "--out",
        &out_dir.to_string_lossy(),
    ]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    let out = stdout_str(&o);
    assert!(out.contains("[report] md -> "));
    assert!(out.contains(".md\n"));
    assert!(out.contains("[report] html -> "));
    assert!(out.contains("[report] 分组：新增 3 / 倒计时 "), "{}", out);
    assert!(
        out.contains(" / 状态迁移 2 / 字段变更 3 / 消失 2（快照轮 R3）\n"),
        "{}",
        out
    );

    let md_path = out_dir.join("standard-report.md");
    let html_path = out_dir.join("standard-report.html");
    let md_bytes = std::fs::read(&md_path).unwrap();
    let html_bytes = std::fs::read(&html_path).unwrap();
    if cfg!(windows) {
        assert!(md_bytes.windows(2).any(|w| w == b"\r\n"));
    } else {
        assert!(!md_bytes.contains(&b'\r'));
    }
    let md = String::from_utf8(md_bytes).unwrap();
    let html = String::from_utf8(html_bytes).unwrap();
    assert!(
        md.starts_with("# 标准变更日报\r\n\r\n基准日期：")
            || md.starts_with("# 标准变更日报\n\n基准日期：")
    );
    assert!(md.contains("## 新增标准"));
    assert!(md.contains(
        "| GB/T 30010-2026 | 合成样本：人工智能数据标注规范 | GB | 即将实施 | 2027-05-01 |"
    ));
    assert!(md.contains("## 即将实施倒计时"));
    assert!(md.contains("## 状态迁移"));
    assert!(md.contains("| GB/T 30030-2025 | 合成样本：状态迁移观察条目 | GB | 现行 | 2026-03-01 | 即将实施 → 现行 | R1 → R2 |"));
    assert!(md.contains("## 字段变更"));
    assert!(md.contains("## 消失（去抖确认）"));
    assert!(md.contains("| GB/T 30020-2022 | pending | GB | pending | pending |"));
    assert!(md.contains(DISCLAIMER));
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(!html.contains("https://") && !html.contains("http://"));
    assert!(!html.contains("<script") && !html.contains("<link"));
    assert!(html.contains("<style>"));
    assert!(html.contains(DISCLAIMER));
    assert!(html.contains("<td>GB/T 30010-2026</td>"));
}

#[test]
fn report_subscription_filtering_and_rule_errors() {
    let tmp = temp_dir("reportsub");
    let store = seed_pairs_store(&tmp);
    let _ = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    let rules = tmp.join("rules.json");
    std::fs::write(
        &rules,
        r#"{"version": 1, "groups": [{"name": "AI", "keywords": ["人工智能"]}, {"name": "航空", "keywords": ["MH/T"], "exclude": ["无人机"]}]}"#,
    )
    .unwrap();
    let out_dir = tmp.join("out");
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--format",
        "md",
        "--out",
        &out_dir.to_string_lossy(),
        "--subscriptions",
        &rules.to_string_lossy(),
    ]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    assert!(
        stdout_str(&o).contains("[report] 订阅过滤：2 组规则，事件 "),
        "{}",
        stdout_str(&o)
    );
    let md = std::fs::read_to_string(out_dir.join("standard-report.md")).unwrap();
    assert!(md.contains("合成样本：人工智能数据标注规范"));
    // event groups are filtered: S11 (MH/T, excluded by 无人机) has no retained event
    let new_section = md.split("## 即将实施倒计时").next().unwrap();
    assert!(
        !new_section.contains("合成样本：无人机物流运行要求"),
        "{}",
        new_section
    );
    // ...but the countdown group always reflects the latest snapshot (all 即将实施 entries)
    let countdown_section = md
        .split("## 即将实施倒计时")
        .nth(1)
        .unwrap()
        .split("## 状态迁移")
        .next()
        .unwrap();
    assert!(
        countdown_section.contains("合成样本：无人机物流运行要求"),
        "{}",
        countdown_section
    );
    assert!(countdown_section.contains("合成样本：人工智能数据标注规范"));
    // 航空 group: S21 is "HB 30021—2021" with no MH/T keyword -> no event retained; absent from new section
    assert!(!new_section.contains("S21"));

    // missing rules file -> no filter, no filter line
    let out_dir2 = tmp.join("out2");
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--format",
        "md",
        "--out",
        &out_dir2.to_string_lossy(),
        "--subscriptions",
        &tmp.join("nope.json").to_string_lossy(),
    ]);
    assert_eq!(o.code, 0);
    assert!(!stdout_str(&o).contains("订阅过滤"));

    // broken JSON -> exit 1 with legacy message prefix
    let bad = tmp.join("bad.json");
    std::fs::write(&bad, "{oops").unwrap();
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--subscriptions",
        &bad.to_string_lossy(),
    ]);
    assert_eq!(o.code, 1);
    assert!(
        stderr_str(&o).starts_with("订阅规则文件不可解析（"),
        "{}",
        stderr_str(&o)
    );
    // wrong version
    let badv = tmp.join("badv.json");
    std::fs::write(&badv, r#"{"version": 2, "groups": []}"#).unwrap();
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--subscriptions",
        &badv.to_string_lossy(),
    ]);
    assert_eq!(o.code, 1);
    assert_eq!(stderr_str(&o), "订阅规则文件 version 必须为 1：2\n");
}

#[test]
fn report_error_paths() {
    let tmp = temp_dir("reporterr");
    let empty = tmp.join("empty");
    let o = run_cli(&[
        "report",
        "--store",
        &empty.to_string_lossy(),
        "--out",
        &tmp.join("out").to_string_lossy(),
    ]);
    assert_eq!(o.code, 1);
    assert_eq!(
        stderr_str(&o),
        "store/snapshots/ 下没有快照轮次；先运行 snapshot。\n"
    );
    // diff --store on a store whose events.jsonl is corrupt -> report exits 1
    let store = seed_pairs_store(&tmp);
    std::fs::create_dir_all(store.join("events")).unwrap();
    std::fs::write(store.join("events").join("events.jsonl"), b"{bad\n").unwrap();
    let o = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--out",
        &tmp.join("out2").to_string_lossy(),
    ]);
    assert_eq!(o.code, 1);
    assert!(
        stderr_str(&o).starts_with("事件流不可解析（"),
        "{}",
        stderr_str(&o)
    );
}

#[test]
fn report_repeated_diff_is_idempotent() {
    let tmp = temp_dir("idem");
    let store = seed_pairs_store(&tmp);
    let out1 = tmp.join("r1");
    let out2 = tmp.join("r2");
    let _ = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    let _ = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--out",
        &out1.to_string_lossy(),
    ]);
    let _ = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    let _ = run_cli(&[
        "report",
        "--store",
        &store.to_string_lossy(),
        "--out",
        &out2.to_string_lossy(),
    ]);
    assert_eq!(
        std::fs::read(out1.join("standard-report.md")).unwrap(),
        std::fs::read(out2.join("standard-report.md")).unwrap()
    );
}

#[test]
fn report_positional_and_option_ordering_is_lenient() {
    let tmp = temp_dir("order");
    let store = seed_pairs_store(&tmp);
    let _ = run_cli(&["diff", "--store", &store.to_string_lossy()]);
    let out_dir = tmp.join("out");
    let o = run_cli(&[
        "report",
        "--format",
        "md",
        "--out",
        &out_dir.to_string_lossy(),
        "--store",
        &store.to_string_lossy(),
    ]);
    assert_eq!(o.code, 0, "{}", stderr_str(&o));
    assert!(out_dir.join("standard-report.md").is_file());
}

#[test]
fn helper_exports_exist() {
    assert_eq!(cli::EXIT_FAIL, 1);
    assert_eq!(cli::EXIT_OK, 0);
    assert_eq!(cli::EXIT_USAGE, 2);
    assert_eq!(cli::EXIT_UNIMPLEMENTED, 3);
    assert_eq!(cli::DEFAULT_STORE_DIR, "stdradar_store");
}
