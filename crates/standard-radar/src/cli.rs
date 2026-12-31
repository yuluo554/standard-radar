//! CLI 入口（cli）：argparse 兼容的参数解析、退出码契约 0/1/2/3、全部子命令。

#[cfg(feature = "fetch")]
use crate::adapters::base::PageResponse;
use crate::adapters::base::{Fetcher, SleepFn, SourceResult, META_ASSET};
#[cfg(feature = "fetch")]
use crate::adapters::base::{MAX_PAGES_DEFAULT, PAGE_SIZE};
use crate::adapters::{gb as gb_adapter, hb as hb_adapter};
use crate::date::today_local;
use crate::diffing::{diff_rounds_sorted, diff_span_sorted, events_to_json};
use crate::models::StandardEntry;
use crate::pyfmt::py_strip;
use crate::report;
use crate::snapshot;
use crate::states::{self, SOON_DAYS_DEFAULT};
use crate::stdno;
use crate::subscribe;
use crate::tools;
use organ_core::cli::crlf_translate_str;
use organ_core::json::{self, py_repr_str, JsonValue};
use std::path::{Path, PathBuf};

pub const EXIT_OK: i32 = 0;
pub const EXIT_FAIL: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_UNIMPLEMENTED: i32 = 3;

pub const DEFAULT_STORE_DIR: &str = "stdradar_store";

const MAIN_USAGE: &str = "usage: standard-radar [-h] [--version] 命令 ...";

const MAIN_HELP: &str = "usage: standard-radar [-h] [--version] 命令 ...

标准变更雷达：GB/HB 标准快照 diff 变更检测与中文日报（本地 CLI）。

positional arguments:
  命令
    fetch     抓取 GB/HB 双库（已转正 M2）
    snapshot  本轮条目持久化为快照轮次（已转正 M3）
    diff      已存轮次全序列重放字段级 diff（已转正 M3；M6 修正）
    parse     解析标准号与版本序列（已转正 M3）
    report    生成中文日报（已转正 M4）
    run       全链路一条命令：抓取→快照→diff→日报（已转正 M5）
    selftest  环境自检

options:
  -h, --help  show this help message and exit
  --version   show program's version number and exit
";

const FETCH_USAGE: &str =
    "usage: standard-radar fetch [-h] [--store DIR] [-v] [--source {gb,hb,both}]
                            [--page-size N] [--max-pages N]";
const FETCH_HELP: &str =
    "usage: standard-radar fetch [-h] [--store DIR] [-v] [--source {gb,hb,both}]
                            [--page-size N] [--max-pages N]

options:
  -h, --help            show this help message and exit
  --store DIR           本地存储目录（默认 ./stdradar_store）
  -v, --verbose         输出更详细日志
  --source {gb,hb,both}
                        限定抓取库别
  --page-size N         每页条数（默认 500，一处定义 adapters/base.py）
  --max-pages N         翻页上限（默认 5，一处定义 adapters/base.py）
";

const SNAPSHOT_USAGE: &str =
    "usage: standard-radar snapshot [-h] [--store DIR] [-v] [--round R####]";
const SNAPSHOT_HELP: &str = "usage: standard-radar snapshot [-h] [--store DIR] [-v] [--round R####]

options:
  -h, --help     show this help message and exit
  --store DIR    本地存储目录（默认 ./stdradar_store）
  -v, --verbose  输出更详细日志
  --round R####  消费指定 fetch 留证轮次（默认最近一轮 store/raw/R####/）
";

const DIFF_USAGE: &str =
    "usage: standard-radar diff [-h] [--store DIR] [-v] [--from R####] [--to R####]";
const DIFF_HELP: &str =
    "usage: standard-radar diff [-h] [--store DIR] [-v] [--from R####] [--to R####]

options:
  -h, --help     show this help message and exit
  --store DIR    本地存储目录（默认 ./stdradar_store）
  -v, --verbose  输出更详细日志
  --from R####   基准轮次（与 --to 同给；两端视图，不去抖累积；默认全序列重放）
  --to R####     对比轮次
";

const PARSE_USAGE: &str = "usage: standard-radar parse [-h] [--store DIR] [-v] 标准号 [标准号 ...]";
const PARSE_HELP: &str = "usage: standard-radar parse [-h] [--store DIR] [-v] 标准号 [标准号 ...]

positional arguments:
  标准号

options:
  -h, --help     show this help message and exit
  --store DIR    本地存储目录（默认 ./stdradar_store）
  -v, --verbose  输出更详细日志
";

const REPORT_USAGE: &str =
    "usage: standard-radar report [-h] [--store DIR] [-v] [--format {md,html,both}]
                             [--out DIR] [--subscriptions FILE]";
const REPORT_HELP: &str =
    "usage: standard-radar report [-h] [--store DIR] [-v] [--format {md,html,both}]
                             [--out DIR] [--subscriptions FILE]

options:
  -h, --help            show this help message and exit
  --store DIR           本地存储目录（默认 ./stdradar_store）
  -v, --verbose         输出更详细日志
  --format {md,html,both}
  --out DIR             输出目录（默认 ./reports）
  --subscriptions FILE  订阅规则文件（JSON；样例 data/subscriptions.example.json）
";

const RUN_USAGE: &str = "usage: standard-radar run [-h] [--store DIR] [-v] [--source {gb,hb,both}]
                          [--page-size N] [--max-pages N]
                          [--subscriptions FILE] [--format {md,html,both}]
                          [--out DIR]";
const RUN_HELP: &str = "usage: standard-radar run [-h] [--store DIR] [-v] [--source {gb,hb,both}]
                          [--page-size N] [--max-pages N]
                          [--subscriptions FILE] [--format {md,html,both}]
                          [--out DIR]

options:
  -h, --help            show this help message and exit
  --store DIR           本地存储目录（默认 ./stdradar_store）
  -v, --verbose         输出更详细日志
  --source {gb,hb,both}
  --page-size N         每页条数（默认 500，一处定义 adapters/base.py）
  --max-pages N         翻页上限（默认 5，一处定义 adapters/base.py）
  --subscriptions FILE  订阅规则文件（JSON）
  --format {md,html,both}
  --out DIR             输出目录（默认 ./reports）
";

const SELFTEST_USAGE: &str = "usage: standard-radar selftest [-h] [--store DIR] [-v]";
const SELFTEST_HELP: &str = "usage: standard-radar selftest [-h] [--store DIR] [-v]

options:
  -h, --help     show this help message and exit
  --store DIR    本地存储目录（默认 ./stdradar_store）
  -v, --verbose  输出更详细日志
";

const BENCHMARK_USAGE: &str = "usage: standard-radar benchmark [-h] [--json] [--check]";
const VERIFY_LEDGER_USAGE: &str = "usage: standard-radar verify-ledger [-h] [--update]";
const GEN_PAIRS_USAGE: &str = "usage: standard-radar gen-pairs [-h] [--check]";
const CAPTURE_USAGE: &str =
    "usage: standard-radar capture [-h] [--lib {gb,hb,both}] [--pages N] [--page-size N]";

/// 命令帮助文本（legacy 7 个逐字节一致；扩展工具命令为 Rust 版新增）。
fn sub_help(cmd: &str) -> &'static str {
    match cmd {
        "fetch" => FETCH_HELP,
        "snapshot" => SNAPSHOT_HELP,
        "diff" => DIFF_HELP,
        "parse" => PARSE_HELP,
        "report" => REPORT_HELP,
        "run" => RUN_HELP,
        "selftest" => SELFTEST_HELP,
        "benchmark" => "usage: standard-radar benchmark [-h] [--json] [--check]\n",
        "verify-ledger" => "usage: standard-radar verify-ledger [-h] [--update]\n",
        "gen-pairs" => "usage: standard-radar gen-pairs [-h] [--check]\n",
        "capture" => {
            "usage: standard-radar capture [-h] [--lib {gb,hb,both}] [--pages N] [--page-size N]\n"
        }
        _ => "",
    }
}

fn sub_usage(cmd: &str) -> &'static str {
    match cmd {
        "fetch" => FETCH_USAGE,
        "snapshot" => SNAPSHOT_USAGE,
        "diff" => DIFF_USAGE,
        "parse" => PARSE_USAGE,
        "report" => REPORT_USAGE,
        "run" => RUN_USAGE,
        "selftest" => SELFTEST_USAGE,
        "benchmark" => BENCHMARK_USAGE,
        "verify-ledger" => VERIFY_LEDGER_USAGE,
        "gen-pairs" => GEN_PAIRS_USAGE,
        "capture" => CAPTURE_USAGE,
        _ => "",
    }
}

const ALL_COMMANDS: [&str; 11] = [
    "fetch",
    "snapshot",
    "diff",
    "parse",
    "report",
    "run",
    "selftest",
    "benchmark",
    "verify-ledger",
    "gen-pairs",
    "capture",
];

#[derive(Debug, Clone)]
pub struct Opts {
    pub command: String,
    pub store: Option<String>,
    pub verbose: bool,
    pub source: String,
    pub page_size: Option<i64>,
    pub max_pages: Option<i64>,
    pub round: Option<String>,
    pub from_round: Option<String>,
    pub to_round: Option<String>,
    pub format: String,
    pub out: Option<String>,
    pub subscriptions: Option<String>,
    pub stdnos: Vec<String>,
    pub json: bool,
    pub check: bool,
    pub update: bool,
    pub lib: String,
    pub pages: i64,
    pub capture_page_size: i64,
}

impl Default for Opts {
    fn default() -> Self {
        Opts {
            command: String::new(),
            store: None,
            verbose: false,
            source: "both".to_string(),
            page_size: None,
            max_pages: None,
            round: None,
            from_round: None,
            to_round: None,
            format: "md".to_string(),
            out: None,
            subscriptions: None,
            stdnos: Vec::new(),
            json: false,
            check: false,
            update: false,
            lib: "both".to_string(),
            pages: 2,
            capture_page_size: 100,
        }
    }
}

fn arg_error(cmd: &str, msg: &str, err: &mut String) -> i32 {
    if cmd.is_empty() {
        err.push_str(&format!("{}\nstandard-radar: error: {}\n", MAIN_USAGE, msg));
    } else {
        err.push_str(&format!(
            "{}\nstandard-radar {}: error: {}\n",
            sub_usage(cmd),
            cmd,
            msg
        ));
    }
    EXIT_USAGE
}

fn unrecognized(tokens: &[String], err: &mut String) -> i32 {
    err.push_str(&format!(
        "{}\nstandard-radar: error: unrecognized arguments: {}\n",
        MAIN_USAGE,
        tokens.join(" ")
    ));
    EXIT_USAGE
}

fn parse_int(value: &str) -> Option<i64> {
    let t = py_strip(value);
    if t.is_empty() {
        return None;
    }
    t.parse::<i64>().ok()
}

/// 解析子命令参数；返回 Ok(()) / Err(exit code)（错误文本已写入 err；--help 写 out）。
fn parse_sub(
    cmd: &str,
    args: &[String],
    opts: &mut Opts,
    out: &mut String,
    err: &mut String,
) -> Result<(), i32> {
    opts.command = cmd.to_string();
    let mut i = 0usize;
    let mut positionals: Vec<String> = Vec::new();
    let value_opts: &[(&str, &str)] = match cmd {
        "fetch" => &[
            ("--store", "store"),
            ("--source", "source"),
            ("--page-size", "page_size"),
            ("--max-pages", "max_pages"),
        ],
        "snapshot" => &[("--store", "store"), ("--round", "round")],
        "diff" => &[
            ("--store", "store"),
            ("--from", "from_round"),
            ("--to", "to_round"),
        ],
        "parse" => &[("--store", "store")],
        "report" => &[
            ("--store", "store"),
            ("--format", "format"),
            ("--out", "out"),
            ("--subscriptions", "subscriptions"),
        ],
        "run" => &[
            ("--store", "store"),
            ("--source", "source"),
            ("--page-size", "page_size"),
            ("--max-pages", "max_pages"),
            ("--subscriptions", "subscriptions"),
            ("--format", "format"),
            ("--out", "out"),
        ],
        "selftest" => &[("--store", "store")],
        "benchmark" | "verify-ledger" | "gen-pairs" => &[],
        "capture" => &[
            ("--lib", "lib"),
            ("--pages", "pages"),
            ("--page-size", "capture_page_size"),
        ],
        _ => &[],
    };
    let flag_opts: &[(&str, &str)] = match cmd {
        "benchmark" => &[("--json", "json"), ("--check", "check")],
        "verify-ledger" => &[("--update", "update")],
        "gen-pairs" => &[("--check", "check")],
        _ => &[],
    };
    while i < args.len() {
        let tok = &args[i];
        if tok == "-h" || tok == "--help" {
            out.push_str(sub_help(cmd));
            return Err(EXIT_OK);
        }
        let (name, inline): (String, Option<String>) = if tok.starts_with("--") {
            match tok.split_once('=') {
                Some((n, v)) => (n.to_string(), Some(v.to_string())),
                None => (tok.clone(), None),
            }
        } else {
            (tok.clone(), None)
        };
        if let Some((_, dest)) = value_opts.iter().find(|(n, _)| *n == name.as_str()) {
            let value = match inline {
                Some(v) => v,
                None => {
                    i += 1;
                    match args.get(i) {
                        Some(v) => v.clone(),
                        None => {
                            return Err(arg_error(
                                cmd,
                                &format!("argument {}: expected one argument", name),
                                err,
                            ))
                        }
                    }
                }
            };
            match *dest {
                "store" => opts.store = Some(value),
                "round" => opts.round = Some(value),
                "from_round" => opts.from_round = Some(value),
                "to_round" => opts.to_round = Some(value),
                "out" => opts.out = Some(value),
                "subscriptions" => opts.subscriptions = Some(value),
                "format" => {
                    if !["md", "html", "both"].contains(&value.as_str()) {
                        return Err(arg_error(
                            cmd,
                            &format!(
                                "argument --format: invalid choice: '{}' (choose from 'md', 'html', 'both')",
                                value
                            ),
                            err,
                        ));
                    }
                    opts.format = value;
                }
                "source" => {
                    if !["gb", "hb", "both"].contains(&value.as_str()) {
                        return Err(arg_error(
                            cmd,
                            &format!(
                                "argument --source: invalid choice: '{}' (choose from 'gb', 'hb', 'both')",
                                value
                            ),
                            err,
                        ));
                    }
                    opts.source = value;
                }
                "page_size" | "max_pages" | "pages" | "capture_page_size" => {
                    let n = match parse_int(&value) {
                        Some(n) => n,
                        None => {
                            return Err(arg_error(
                                cmd,
                                &format!("argument {}: invalid int value: '{}'", name, value),
                                err,
                            ))
                        }
                    };
                    match *dest {
                        "page_size" => opts.page_size = Some(n),
                        "max_pages" => opts.max_pages = Some(n),
                        "pages" => opts.pages = n,
                        "capture_page_size" => opts.capture_page_size = n,
                        _ => {}
                    }
                }
                "lib" => {
                    if !["gb", "hb", "both"].contains(&value.as_str()) {
                        return Err(arg_error(
                            cmd,
                            &format!(
                                "argument --lib: invalid choice: '{}' (choose from 'both', 'gb', 'hb')",
                                value
                            ),
                            err,
                        ));
                    }
                    opts.lib = value;
                }
                _ => {}
            }
            i += 1;
            continue;
        }
        if let Some((_, dest)) = flag_opts.iter().find(|(n, _)| *n == name.as_str()) {
            if inline.is_some() {
                return Err(arg_error(
                    cmd,
                    &format!("argument {}: ignored explicit argument", name),
                    err,
                ));
            }
            match *dest {
                "json" => opts.json = true,
                "check" => opts.check = true,
                "update" => opts.update = true,
                _ => {}
            }
            i += 1;
            continue;
        }
        if name == "-v" || name == "--verbose" {
            opts.verbose = true;
            i += 1;
            continue;
        }
        if tok.starts_with('-') && tok != "-" {
            return Err(unrecognized(std::slice::from_ref(tok), err));
        }
        positionals.push(tok.clone());
        i += 1;
    }
    if cmd == "parse" {
        if positionals.is_empty() {
            return Err(arg_error(
                cmd,
                "the following arguments are required: 标准号",
                err,
            ));
        }
        opts.stdnos = positionals;
    } else if !positionals.is_empty() {
        return Err(unrecognized(&positionals, err));
    }
    Ok(())
}

fn dispatch(argv: &[String], out: &mut String, err: &mut String) -> i32 {
    if argv.is_empty() {
        out.push_str(MAIN_HELP);
        return EXIT_USAGE;
    }
    let first = &argv[0];
    if first == "-h" || first == "--help" {
        out.push_str(MAIN_HELP);
        return EXIT_OK;
    }
    if first == "--version" {
        out.push_str(&format!("standard-radar {}\n", crate::VERSION));
        return EXIT_OK;
    }
    if first.starts_with('-') {
        return unrecognized(argv, err);
    }
    if !ALL_COMMANDS.contains(&first.as_str()) {
        let choices = ALL_COMMANDS
            .iter()
            .map(|c| format!("'{}'", c))
            .collect::<Vec<_>>()
            .join(", ");
        err.push_str(&format!(
            "{}\nstandard-radar: error: argument 命令: invalid choice: '{}' (choose from {})\n",
            MAIN_USAGE, first, choices
        ));
        return EXIT_USAGE;
    }
    let mut opts = Opts::default();
    if let Err(code) = parse_sub(first, &argv[1..], &mut opts, out, err) {
        return code;
    }
    match first.as_str() {
        "selftest" => cmd_selftest(&opts, out),
        "parse" => cmd_parse(&opts, out),
        "snapshot" => {
            let store = store_path(&opts);
            run_snapshot(&store, opts.round.as_deref(), out, err)
        }
        "diff" => {
            let store = store_path(&opts);
            run_diff(
                &store,
                opts.from_round.as_deref(),
                opts.to_round.as_deref(),
                out,
                err,
            )
        }
        "report" => {
            let store = store_path(&opts);
            run_report(
                &store,
                &opts.format,
                opts.out.as_deref(),
                opts.subscriptions.as_deref(),
                Some(today_local()),
                out,
                err,
            )
        }
        "fetch" => cmd_fetch(&opts, out, err),
        "run" => cmd_run(&opts, out, err),
        "benchmark" => tools::benchmark_tool::run(&tool_args(&opts, "benchmark"), out, err),
        "verify-ledger" => tools::ledger::run(&tool_args(&opts, "verify-ledger"), out, err),
        "gen-pairs" => tools::gen_pairs::run(&tool_args(&opts, "gen-pairs"), out, err),
        "capture" => cmd_capture(&opts, out, err),
        _ => EXIT_USAGE,
    }
}

fn tool_args(opts: &Opts, cmd: &str) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    match cmd {
        "benchmark" => {
            if opts.json {
                a.push("--json".into());
            }
            if opts.check {
                a.push("--check".into());
            }
        }
        "verify-ledger" if opts.update => a.push("--update".into()),
        "gen-pairs" if opts.check => a.push("--check".into()),
        _ => {}
    }
    a
}

pub fn store_path(opts: &Opts) -> PathBuf {
    PathBuf::from(
        opts.store
            .clone()
            .unwrap_or_else(|| DEFAULT_STORE_DIR.to_string()),
    )
}

fn p_out(out: &mut String, line: &str) {
    out.push_str(line);
    out.push('\n');
}

// ---------------------------------------------------------------------------
// selftest
// ---------------------------------------------------------------------------

fn probe_store(store: &Path) -> Result<(), String> {
    std::fs::create_dir_all(store).map_err(|e| format!("{}", e))?;
    let probe = store.join(".selftest_probe");
    std::fs::write(&probe, b"ok").map_err(|e| format!("{}", e))?;
    std::fs::remove_file(&probe).map_err(|e| format!("{}", e))?;
    Ok(())
}

pub fn run_selftest(store: &Path, out: &mut String) -> i32 {
    let mut results: Vec<(&str, String)> = Vec::new();
    results.push((
        "ok",
        format!(
            "rust 单二进制（standard-radar {}，无解释器依赖）",
            crate::VERSION
        ),
    ));
    results.push(("info", "输出编码: stdout=utf-8, stderr=utf-8".to_string()));
    match probe_store(store) {
        Ok(()) => results.push(("ok", format!("store 目录可写: {}", store.display()))),
        Err(e) => results.push((
            "FAIL",
            format!("store 目录不可写: {} ({})", store.display(), e),
        )),
    }
    let data_readme = crate::paths::data_root().join("README.md");
    if data_readme.is_file() {
        results.push(("info", "仓库数据目录可见: data/README.md".to_string()));
    } else {
        results.push((
            "info",
            "未在包旁检测到 data/（非源码检出环境，正常）".to_string(),
        ));
    }
    p_out(out, &format!("standard-radar {} selftest", crate::VERSION));
    for (level, message) in &results {
        p_out(out, &format!("[{}] {}", level, message));
    }
    let fails = results.iter().filter(|(level, _)| *level == "FAIL").count();
    if fails > 0 {
        p_out(out, &format!("自检未通过：{} 项 FAIL", fails));
        return EXIT_FAIL;
    }
    p_out(out, "自检通过");
    EXIT_OK
}

fn cmd_selftest(opts: &Opts, out: &mut String) -> i32 {
    run_selftest(&store_path(opts), out)
}

// ---------------------------------------------------------------------------
// fetch
// ---------------------------------------------------------------------------

/// 取 store/raw/ 下下一个轮次目录 R####（递增，非时间戳）。
fn next_round_dir(store: &Path) -> (PathBuf, String) {
    let raw_root = store.join("raw");
    let _ = std::fs::create_dir_all(&raw_root);
    let mut n: i64 = 1;
    if let Ok(rd) = std::fs::read_dir(&raw_root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if let Some(rest) = name.strip_prefix('R') {
                if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(v) = rest.parse::<i64>() {
                        if v + 1 > n {
                            n = v + 1;
                        }
                    }
                }
            }
        }
    }
    let round_id = format!("R{:04}", n);
    (raw_root.join(&round_id), round_id)
}

fn write_pretty_json(path: &Path, obj: &JsonValue) -> Result<(), std::io::Error> {
    let mut text = obj.to_python();
    text.push('\n');
    std::fs::write(path, text.as_bytes())
}

/// fetch 核心（可注入 fetcher；供 CLI 与测试共用）。
#[allow(clippy::too_many_arguments)]
pub fn run_fetch(
    store: &Path,
    source: &str,
    page_size: i64,
    max_pages: i64,
    fetcher: &mut Fetcher<'_>,
    sleep_fn: &mut SleepFn<'_>,
    out: &mut String,
    err: &mut String,
) -> i32 {
    let libs: Vec<&str> = if source == "both" {
        vec!["gb", "hb"]
    } else {
        vec![source]
    };
    let (round_dir, round_id) = next_round_dir(store);
    let _ = std::fs::create_dir_all(&round_dir);
    let mut results: Vec<SourceResult> = Vec::new();
    for lib in &libs {
        let result = if *lib == "gb" {
            gb_adapter::fetch(page_size, max_pages, fetcher, sleep_fn)
        } else {
            hb_adapter::fetch(page_size, max_pages, fetcher, sleep_fn)
        };
        results.push(result);
    }
    let captured_at = crate::date::local_timestamp();
    let mut sources: Vec<(String, JsonValue)> = Vec::new();
    let mut any_ok = false;
    for result in &results {
        if result.ok {
            any_ok = true;
        }
        if result.ok {
            for page in &result.page_metas {
                let page_number = page
                    .meta
                    .get("page_number")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                let stem = format!("{}-p{}", result.lib, page_number);
                let _ = std::fs::write(round_dir.join(format!("{}.json", stem)), &page.raw);
                let mut meta = page.meta.clone();
                meta.set("asset", JsonValue::Str(META_ASSET.to_string()));
                meta.set("source_lib", JsonValue::Str(result.lib.to_uppercase()));
                meta.set("round_id", JsonValue::Str(round_id.clone()));
                meta.set("captured_at", JsonValue::Str(captured_at.clone()));
                meta.set(
                    "raw_file",
                    JsonValue::Str(format!("store/raw/{}/{}.json", round_id, stem)),
                );
                let _ = write_pretty_json(&round_dir.join(format!("{}.meta.json", stem)), &meta);
            }
        }
        sources.push((result.lib.clone(), result.to_json()));
        let (status, entries_s, pages_s) = if result.ok {
            (
                "ok".to_string(),
                result.entries.len().to_string(),
                result.page_metas.len().to_string(),
            )
        } else {
            (
                format!("FAIL({})", result.reason.clone().unwrap_or_default()),
                "-".to_string(),
                "-".to_string(),
            )
        };
        p_out(
            out,
            &format!(
                "[fetch] {}: {} entries={} pages={}",
                result.lib, status, entries_s, pages_s
            ),
        );
    }
    let round_meta = JsonValue::Object(vec![
        ("asset".into(), JsonValue::Str(META_ASSET.to_string())),
        ("round_id".into(), JsonValue::Str(round_id.clone())),
        (
            "params".into(),
            JsonValue::Object(vec![
                ("page_size".into(), JsonValue::Int(page_size)),
                ("max_pages".into(), JsonValue::Int(max_pages)),
                ("source".into(), JsonValue::Str(source.to_string())),
            ]),
        ),
        ("captured_at".into(), JsonValue::Str(captured_at.clone())),
        ("sources".into(), JsonValue::Object(sources)),
    ]);
    let _ = write_pretty_json(&round_dir.join("round-meta.json"), &round_meta);
    p_out(
        out,
        &format!(
            "[fetch] 留证目录: {} (round {})",
            round_dir.display(),
            round_id
        ),
    );
    if !any_ok {
        p_out(err, "两库全部失败，本轮无产出。");
        return EXIT_FAIL;
    }
    EXIT_OK
}

#[cfg(feature = "fetch")]
fn resolved_page_size(opts: &Opts) -> i64 {
    match opts.page_size {
        Some(n) if n != 0 => n,
        _ => PAGE_SIZE,
    }
}

#[cfg(feature = "fetch")]
fn resolved_max_pages(opts: &Opts) -> i64 {
    match opts.max_pages {
        Some(n) if n != 0 => n,
        _ => MAX_PAGES_DEFAULT,
    }
}

#[cfg(not(feature = "fetch"))]
const FETCH_DISABLED_MSG: &str = "未启用 fetch feature：本二进制为纯离线构建（需网络抓取请用 cargo build --release --features fetch 重新构建）。";

fn cmd_fetch(opts: &Opts, out: &mut String, err: &mut String) -> i32 {
    #[cfg(feature = "fetch")]
    {
        let mut fetcher = |url: &str| crate::net::urlopen_page(url);
        let mut sleep_fn = |secs: f64| std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        run_fetch(
            &store_path(opts),
            &opts.source,
            resolved_page_size(opts),
            resolved_max_pages(opts),
            &mut fetcher,
            &mut sleep_fn,
            out,
            err,
        )
    }
    #[cfg(not(feature = "fetch"))]
    {
        let _ = (opts, out);
        p_out(err, FETCH_DISABLED_MSG);
        EXIT_UNIMPLEMENTED
    }
}

// ---------------------------------------------------------------------------
// snapshot
// ---------------------------------------------------------------------------

fn simple_exc_repr_from_json(err: &json::JsonError) -> String {
    format!("JSONDecodeError({})", py_repr_str(&err.to_string()))
}

/// snapshot 核心：消费 fetch 留证 → store/snapshots/<round>.json。
pub fn run_snapshot(
    store: &Path,
    round_arg: Option<&str>,
    out: &mut String,
    err: &mut String,
) -> i32 {
    let raw_root = store.join("raw");
    let (round_id, round_dir): (String, PathBuf) = if let Some(r) = round_arg {
        (r.to_string(), raw_root.join(r))
    } else {
        let mut rounds: Vec<String> = Vec::new();
        if raw_root.is_dir() {
            if let Ok(rd) = std::fs::read_dir(&raw_root) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_dir() {
                        continue;
                    }
                    let name = p
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if let Some(rest) = name.strip_prefix('R') {
                        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                            rounds.push(name);
                        }
                    }
                }
            }
        }
        rounds.sort();
        if rounds.is_empty() {
            p_out(err, "store/raw/ 下没有 fetch 轮次留证；先运行 fetch。");
            return EXIT_FAIL;
        }
        let rid = rounds.last().cloned().unwrap_or_default();
        (rid.clone(), raw_root.join(&rid))
    };
    if !round_dir.is_dir() {
        p_out(
            err,
            &format!("fetch 留证轮次不存在：{}", round_dir.display()),
        );
        return EXIT_FAIL;
    }
    let mut page_files: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&round_dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if !p.is_file() {
                continue;
            }
            let name = p
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            if !name.ends_with(".json") || name.ends_with(".meta.json") {
                continue;
            }
            let stem = &name[..name.len() - 5];
            let Some(pos) = stem.find("-p") else { continue };
            let rest = &stem[pos + 2..];
            if rest.is_empty() {
                continue;
            }
            page_files.push((name, p));
        }
    }
    page_files.sort_by(|a, b| a.0.cmp(&b.0));
    let key_of = |name: &str| -> (String, i64) {
        let stem = name.strip_suffix(".json").unwrap_or(name);
        let (lib, rest) = match stem.find("-p") {
            Some(pos) => (&stem[..pos], &stem[pos + 2..]),
            None => (stem, ""),
        };
        let num = rest
            .split('.')
            .next()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(0);
        (lib.to_string(), num)
    };
    page_files.sort_by_key(|a| key_of(&a.0));
    if page_files.is_empty() {
        p_out(
            err,
            &format!("留证轮次 {} 无页文件（该轮可能两库全失败）。", round_id),
        );
        return EXIT_FAIL;
    }
    let mut entries: Vec<StandardEntry> = Vec::new();
    let mut skipped: i64 = 0;
    let mut page_names: Vec<String> = Vec::new();
    for (name, path) in &page_files {
        let lib = name.split("-p").next().unwrap_or("").to_string();
        if lib != "gb" && lib != "hb" {
            p_out(err, &format!("未知库别留证文件（跳过）：{}", name));
            continue;
        }
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => {
                p_out(
                    err,
                    &format!(
                        "留证页不可解析（{}）：OSError({})",
                        name,
                        py_repr_str(&e.to_string())
                    ),
                );
                return EXIT_FAIL;
            }
        };
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) => {
                p_out(
                    err,
                    &format!(
                        "留证页不可解析（{}）：UnicodeDecodeError({})",
                        name,
                        py_repr_str(&format!("utf-8: {}", e))
                    ),
                );
                return EXIT_FAIL;
            }
        };
        let data = match json::parse(&text) {
            Ok(d) => d,
            Err(e) => {
                p_out(
                    err,
                    &format!(
                        "留证页不可解析（{}）：{}",
                        name,
                        simple_exc_repr_from_json(&e)
                    ),
                );
                return EXIT_FAIL;
            }
        };
        let rows = match data.get("rows").and_then(|v| v.as_array()) {
            Some(a) => a,
            None => {
                p_out(
                    err,
                    &format!(
                        "留证页不可解析（{}）：KeyError({})",
                        name,
                        py_repr_str("rows")
                    ),
                );
                return EXIT_FAIL;
            }
        };
        for row in rows {
            let mapped = if lib == "gb" {
                gb_adapter::map_entry(row)
            } else {
                hb_adapter::map_entry(row)
            };
            match mapped {
                Some(e) => entries.push(e),
                None => skipped += 1,
            }
        }
        page_names.push(name.clone());
    }
    let meta = JsonValue::Object(vec![
        ("source".into(), JsonValue::Str("fetch-evidence".into())),
        ("raw_round".into(), JsonValue::Str(round_id.clone())),
        (
            "page_files".into(),
            JsonValue::Array(page_names.into_iter().map(JsonValue::Str).collect()),
        ),
        ("skipped_mapping".into(), JsonValue::Int(skipped)),
    ]);
    match snapshot::save_round(store, &round_id, &entries, Some(&meta)) {
        Ok(path) => {
            p_out(
                out,
                &format!(
                    "[snapshot] {}: entries={} skipped_mapping={} -> {}",
                    round_id,
                    entries.len(),
                    skipped,
                    path.display()
                ),
            );
            EXIT_OK
        }
        Err(e) => {
            p_out(err, &e.0);
            EXIT_FAIL
        }
    }
}

// ---------------------------------------------------------------------------
// diff
// ---------------------------------------------------------------------------

/// 按 std_id 排序（diff 核心要求有序切片）；同 id 重复 = store 损坏，显式报错。
fn sorted_round_entries(
    entries: &[StandardEntry],
) -> Result<Vec<StandardEntry>, snapshot::SnapshotError> {
    let mut sorted: Vec<StandardEntry> = entries.to_vec();
    sorted.sort_by(|a, b| a.std_id().cmp(b.std_id()));
    for pair in sorted.windows(2) {
        if pair[0].std_id() == pair[1].std_id() {
            return Err(snapshot::SnapshotError(format!(
                "std_id 重复（快照损坏）：{}",
                pair[0].std_id()
            )));
        }
    }
    Ok(sorted)
}

fn states_map(entries: &[StandardEntry]) -> states::StateMap {
    let mut m = states::StateMap::new();
    for e in entries {
        m.insert(
            e.std_id().to_string(),
            (
                e.state().map(|s| s.to_string()),
                e.source_lib().to_string(),
                e.std_code().to_string(),
            ),
        );
    }
    m
}

fn py_val_str(v: Option<&JsonValue>) -> String {
    match v {
        Some(JsonValue::Null) | None => "None".to_string(),
        Some(JsonValue::Str(s)) => s.clone(),
        Some(o) => organ_core::json::py_str(o),
    }
}

pub fn run_diff(
    store: &Path,
    from_round: Option<&str>,
    to_round: Option<&str>,
    out: &mut String,
    err: &mut String,
) -> i32 {
    if from_round.is_some() != to_round.is_some() {
        p_out(err, "--from 与 --to 必须同时给出。");
        return EXIT_USAGE;
    }
    let all_rounds = match snapshot::load_rounds(store) {
        Ok(r) => r,
        Err(e) => {
            p_out(err, &e.0);
            return EXIT_FAIL;
        }
    };
    if all_rounds.is_empty() {
        p_out(err, "store/snapshots/ 下没有快照轮次；先运行 snapshot。");
        return EXIT_FAIL;
    }
    let ids: Vec<String> = all_rounds.iter().map(|(rid, _)| rid.clone()).collect();
    let events: Vec<crate::diffing::DiffEvent>;
    let transitions: Vec<states::TransitionEvent>;
    let scope: String;
    if let (Some(prev_id), Some(curr_id)) = (from_round, to_round) {
        if !ids.iter().any(|x| x == prev_id) {
            p_out(err, &format!("指定轮次不存在：{}", prev_id));
            return EXIT_FAIL;
        }
        if !ids.iter().any(|x| x == curr_id) {
            p_out(err, &format!("指定轮次不存在：{}", curr_id));
            return EXIT_FAIL;
        }
        let prev_entries = all_rounds
            .iter()
            .find(|(r, _)| r == prev_id)
            .map(|(_, e)| e)
            .unwrap();
        let curr_entries = all_rounds
            .iter()
            .find(|(r, _)| r == curr_id)
            .map(|(_, e)| e)
            .unwrap();
        let prev_sorted = match sorted_round_entries(prev_entries) {
            Ok(v) => v,
            Err(e) => {
                p_out(err, &e.0);
                return EXIT_FAIL;
            }
        };
        let curr_sorted = match sorted_round_entries(curr_entries) {
            Ok(v) => v,
            Err(e) => {
                p_out(err, &e.0);
                return EXIT_FAIL;
            }
        };
        events = diff_span_sorted(&prev_sorted, &curr_sorted, Some(prev_id), Some(curr_id));
        transitions = states::state_transitions(&[
            (Some(prev_id.to_string()), states_map(prev_entries)),
            (Some(curr_id.to_string()), states_map(curr_entries)),
        ]);
        scope = format!("{} -> {}（两端视图）", prev_id, curr_id);
    } else {
        if all_rounds.len() < 2 {
            p_out(
                out,
                &format!(
                    "[diff] 仅一轮快照（{}）：首轮建立基线，不产生事件（K4）。",
                    ids[0]
                ),
            );
            return EXIT_OK;
        }
        let mut sorted_rounds: Vec<Vec<StandardEntry>> = Vec::new();
        for (_, entries) in &all_rounds {
            match sorted_round_entries(entries) {
                Ok(v) => sorted_rounds.push(v),
                Err(e) => {
                    p_out(err, &e.0);
                    return EXIT_FAIL;
                }
            }
        }
        events = match diff_rounds_sorted(&sorted_rounds, Some(&ids)) {
            Ok(e) => e,
            Err(e) => {
                p_out(err, &e);
                return EXIT_FAIL;
            }
        };
        let state_rounds: Vec<(Option<String>, states::StateMap)> = all_rounds
            .iter()
            .map(|(rid, entries)| (Some(rid.clone()), states_map(entries)))
            .collect();
        transitions = states::state_transitions(&state_rounds);
        scope = format!("全序列重放 {}..{}", ids[0], ids[ids.len() - 1]);
    }
    let mut rows: Vec<JsonValue> = events_to_json(&events);
    for t in &transitions {
        rows.push(t.to_json());
    }
    let appended = match snapshot::append_events(store, &rows) {
        Ok(n) => n,
        Err(e) => {
            p_out(err, &e.0);
            return EXIT_FAIL;
        }
    };
    for row in &rows {
        let kind = py_val_str(row.get("event"));
        if kind == "field_changed" {
            p_out(
                out,
                &format!(
                    "[diff] {} {} {}: {} -> {} ({} -> {})",
                    kind,
                    py_val_str(row.get("std_id")),
                    py_val_str(row.get("field")),
                    py_val_str(row.get("old_value")),
                    py_val_str(row.get("new_value")),
                    py_val_str(row.get("prev_round")),
                    py_val_str(row.get("curr_round"))
                ),
            );
        } else if kind == "state_transition" {
            p_out(
                out,
                &format!(
                    "[diff] {} {} ({}) {} -> {} ({} -> {})",
                    kind,
                    py_val_str(row.get("std_id")),
                    py_val_str(row.get("source_lib")),
                    py_val_str(row.get("old_value")),
                    py_val_str(row.get("new_value")),
                    py_val_str(row.get("prev_round")),
                    py_val_str(row.get("curr_round"))
                ),
            );
        } else {
            p_out(
                out,
                &format!(
                    "[diff] {} {} ({}) {} -> {}",
                    kind,
                    py_val_str(row.get("std_id")),
                    py_val_str(row.get("source_lib")),
                    py_val_str(row.get("prev_round")),
                    py_val_str(row.get("curr_round"))
                ),
            );
        }
    }
    p_out(
        out,
        &format!("[diff] {}：事件 {} 条（已追加事件流）。", scope, appended),
    );
    EXIT_OK
}

// ---------------------------------------------------------------------------
// parse
// ---------------------------------------------------------------------------

fn cmd_parse(opts: &Opts, out: &mut String) -> i32 {
    let parsed = stdno::parse_all(&opts.stdnos);
    for p in &parsed {
        if p.ok {
            p_out(
                out,
                &format!(
                    "[parse] {} -> code={} ordinal={} year={}",
                    p.raw,
                    p.code.clone().unwrap_or_default(),
                    p.ordinal.clone().unwrap_or_default(),
                    p.year.unwrap_or(0)
                ),
            );
        } else {
            p_out(
                out,
                &format!("[parse] {} -> pending（解析失败，原样保留）", p.raw),
            );
        }
    }
    let series = stdno::version_series(&opts.stdnos);
    for (family_key, raws) in &series {
        p_out(
            out,
            &format!(
                "[parse] 版本序列 {}：旧→新 {}",
                family_key,
                raws.join(" | ")
            ),
        );
    }
    EXIT_OK
}

// ---------------------------------------------------------------------------
// report
// ---------------------------------------------------------------------------

fn write_report_file(path: &Path, text: &str) -> Result<(), std::io::Error> {
    let translated = crlf_translate_str(text);
    std::fs::write(path, translated.as_bytes())
}

fn value_str_or_empty(v: Option<&JsonValue>) -> String {
    match v {
        None | Some(JsonValue::Null) => String::new(),
        Some(JsonValue::Str(s)) => s.clone(),
        Some(o) => organ_core::json::py_str(o),
    }
}

pub fn run_report(
    store: &Path,
    format: &str,
    out_dir: Option<&str>,
    subscriptions: Option<&str>,
    today: Option<crate::date::Date>,
    out: &mut String,
    err: &mut String,
) -> i32 {
    let all_rounds = match snapshot::load_rounds(store) {
        Ok(r) => r,
        Err(e) => {
            p_out(err, &e.0);
            return EXIT_FAIL;
        }
    };
    if all_rounds.is_empty() {
        p_out(err, "store/snapshots/ 下没有快照轮次；先运行 snapshot。");
        return EXIT_FAIL;
    }
    let (latest_id, latest_entries) = all_rounds.last().unwrap();
    let latest_id = latest_id.clone();
    let entries_by_id = match snapshot::entries_by_id(latest_entries) {
        Ok(m) => m,
        Err(e) => {
            p_out(err, &e.0);
            return EXIT_FAIL;
        }
    };
    let mut events = match snapshot::read_events(store, None) {
        Ok(e) => e,
        Err(e) => {
            p_out(err, &e.0);
            return EXIT_FAIL;
        }
    };
    if let Some(sub_path) = subscriptions {
        match subscribe::load_rules(sub_path) {
            Err(e) => {
                p_out(err, &e.0);
                return EXIT_FAIL;
            }
            Ok(Some(rules)) => {
                let mut filtered: Vec<JsonValue> = Vec::new();
                for ev in &events {
                    let std_id = ev.get("std_id").and_then(|v| v.as_str()).unwrap_or("");
                    match entries_by_id.get(std_id) {
                        Some(entry) => {
                            if subscribe::match_entry(entry, Some(&rules)).is_some() {
                                filtered.push(ev.clone());
                            }
                        }
                        None => {
                            let code = value_str_or_empty(ev.get("std_code"));
                            let hit = rules
                                .groups
                                .iter()
                                .any(|g| g.keywords.iter().any(|k| code.contains(k.as_str())));
                            if hit {
                                filtered.push(ev.clone());
                            }
                        }
                    }
                }
                events = filtered;
                p_out(
                    out,
                    &format!(
                        "[report] 订阅过滤：{} 组规则，事件 {} 条命中。",
                        rules.groups.len(),
                        events.len()
                    ),
                );
            }
            Ok(None) => {}
        }
    }
    let model = report::build_report_model(&events, &entries_by_id, today, SOON_DAYS_DEFAULT);
    let out_path = PathBuf::from(out_dir.unwrap_or("reports"));
    if let Err(e) = std::fs::create_dir_all(&out_path) {
        p_out(err, &format!("{}", e));
        return EXIT_FAIL;
    }
    let formats: Vec<&str> = if format == "both" {
        vec!["md", "html"]
    } else {
        vec![format]
    };
    for fmt in &formats {
        let text = if *fmt == "md" {
            report::render_markdown(&model)
        } else {
            report::render_html(&model)
        };
        let path = out_path.join(format!("standard-report.{}", fmt));
        if let Err(e) = write_report_file(&path, &text) {
            p_out(err, &format!("{}", e));
            return EXIT_FAIL;
        }
        p_out(out, &format!("[report] {} -> {}", fmt, path.display()));
    }
    p_out(
        out,
        &format!(
            "[report] 分组：新增 {} / 倒计时 {} / 状态迁移 {} / 字段变更 {} / 消失 {}（快照轮 {}）",
            model.new_items.len(),
            model.countdown_items.len(),
            model.transitions.len(),
            model.field_changes.len(),
            model.disappeared.len(),
            latest_id
        ),
    );
    EXIT_OK
}

// ---------------------------------------------------------------------------
// run (fetch → snapshot → diff → report)
// ---------------------------------------------------------------------------

fn cmd_run(opts: &Opts, out: &mut String, err: &mut String) -> i32 {
    let code = cmd_fetch(opts, out, err);
    if code != EXIT_OK {
        p_out(err, "[run] fetch 失败，中止（不产出日报）。");
        return code;
    }
    let code = run_snapshot(&store_path(opts), None, out, err);
    if code != EXIT_OK {
        p_out(err, "[run] snapshot 失败，中止（不产出日报）。");
        return code;
    }
    let code = run_diff(&store_path(opts), None, None, out, err);
    if code != EXIT_OK {
        p_out(err, "[run] diff 失败，中止（不产出日报）。");
        return code;
    }
    let code = run_report(
        &store_path(opts),
        &opts.format,
        opts.out.as_deref(),
        opts.subscriptions.as_deref(),
        Some(today_local()),
        out,
        err,
    );
    if code != EXIT_OK {
        p_out(err, "[run] report 失败。");
    }
    code
}

// ---------------------------------------------------------------------------
// capture (manual forensic capture; needs network)
// ---------------------------------------------------------------------------

#[cfg(feature = "fetch")]
fn cmd_capture(opts: &Opts, out: &mut String, err: &mut String) -> i32 {
    let data = crate::paths::data_root();
    let raw_dir = data.join("snapshots").join("raw");
    let libs: Vec<&str> = if opts.lib == "both" {
        vec!["gb", "hb"]
    } else {
        vec![opts.lib.as_str()]
    };
    for lib in libs {
        let url = if lib == "gb" {
            crate::adapters::base::GB_LIST_URL
        } else {
            crate::adapters::base::HB_LIST_URL
        };
        let out_dir = raw_dir.join(lib);
        let _ = std::fs::create_dir_all(&out_dir);
        for page_number in 1..=opts.pages {
            let full_url = format!(
                "{}?pageSize={}&pageNumber={}",
                url, opts.capture_page_size, page_number
            );
            let mut resp: Option<PageResponse> = None;
            let mut last_err = String::new();
            for attempt in 0..=crate::adapters::base::RETRIES {
                if attempt > 0 {
                    let backoff = crate::adapters::base::MIN_INTERVAL_S * (1u32 << attempt) as f64;
                    std::thread::sleep(std::time::Duration::from_secs_f64(backoff));
                }
                match crate::net::urlopen_page(&full_url) {
                    Ok(r) => {
                        resp = Some(r);
                        break;
                    }
                    Err(f) => last_err = f.message,
                }
            }
            let resp = match resp {
                Some(r) => r,
                None => {
                    p_out(
                        err,
                        &format!(
                            "{} p{} 连续 {} 次失败：{}",
                            lib,
                            page_number,
                            crate::adapters::base::RETRIES + 1,
                            last_err
                        ),
                    );
                    return EXIT_FAIL;
                }
            };
            let data = resp.data.clone().unwrap_or(JsonValue::Null);
            let rows = match data.get("rows").and_then(|v| v.as_array()) {
                Some(a) => a,
                None => {
                    p_out(
                        err,
                        &format!("{} p{} 响应无 rows 列表（结构变化？）", lib, page_number),
                    );
                    return EXIT_FAIL;
                }
            };
            let total = data.get("total").cloned().unwrap_or(JsonValue::Null);
            let total_int = match total {
                JsonValue::Int(v) => Some(v),
                _ => None,
            };
            let echo = data.get("pageNumber").cloned().unwrap_or(JsonValue::Null);
            let page_number_ok = match echo {
                JsonValue::Int(v) => v == page_number,
                JsonValue::Float(f) => f == page_number as f64,
                _ => false,
            };
            let mut expected_rows = opts.capture_page_size;
            if let Some(t) = total_int {
                let remaining = std::cmp::max(t - (page_number - 1) * opts.capture_page_size, 0);
                expected_rows = std::cmp::min(opts.capture_page_size, remaining);
            }
            let digest = crate::sha256::sha256_hex(&resp.raw);
            let stem = format!("{}-p{}", lib, page_number);
            let _ = std::fs::write(out_dir.join(format!("{}.json", stem)), &resp.raw);
            let truncated = match total_int {
                Some(t) => t > page_number * opts.capture_page_size,
                None => false,
            };
            let total_s = match &total {
                JsonValue::Null => "None".to_string(),
                o => organ_core::json::py_str(o),
            };
            let truncated_reason = if truncated {
                JsonValue::Str(format!(
                    "sample-capture: 仅取证前 {} 页，非全量（total={}）",
                    opts.pages, total_s
                ))
            } else {
                JsonValue::Null
            };
            let rows_len = rows.len() as i64;
            let meta = JsonValue::Object(vec![
                ("asset".into(), JsonValue::Str(META_ASSET.into())),
                (
                    "sample_note".into(),
                    JsonValue::Str(
                        "快照样本：平台列表接口真实捕获页（仅元数据留证；非真值基准输入）".into(),
                    ),
                ),
                ("source_lib".into(), JsonValue::Str(lib.to_uppercase())),
                ("url".into(), JsonValue::Str(full_url.clone())),
                (
                    "params".into(),
                    JsonValue::Object(vec![
                        ("pageSize".into(), JsonValue::Int(opts.capture_page_size)),
                        ("pageNumber".into(), JsonValue::Int(page_number)),
                    ]),
                ),
                ("http_status".into(), JsonValue::Int(resp.status)),
                ("duration_s".into(), JsonValue::Float(resp.duration_s)),
                (
                    "captured_at".into(),
                    JsonValue::Str(crate::date::local_timestamp()),
                ),
                ("bytes".into(), JsonValue::Int(resp.raw.len() as i64)),
                ("sha256".into(), JsonValue::Str(digest.clone())),
                (
                    "raw_file".into(),
                    JsonValue::Str(format!("data/snapshots/raw/{}/{}.json", lib, stem)),
                ),
                (
                    "count_reconciliation".into(),
                    JsonValue::Object(vec![
                        ("api_total".into(), total.clone()),
                        ("fetched_rows".into(), JsonValue::Int(rows_len)),
                        (
                            "expected_rows_this_page".into(),
                            JsonValue::Int(expected_rows),
                        ),
                        (
                            "rows_match_expectation".into(),
                            JsonValue::Bool(rows_len == expected_rows),
                        ),
                        (
                            "total_consistent_across_pages".into(),
                            JsonValue::Bool(true),
                        ),
                    ]),
                ),
                ("truncated".into(), JsonValue::Bool(truncated)),
                ("truncated_reason".into(), truncated_reason),
                (
                    "param_echo".into(),
                    JsonValue::Object(vec![
                        ("pageNumber_requested".into(), JsonValue::Int(page_number)),
                        ("pageNumber_echoed".into(), echo.clone()),
                        ("pageNumber_ok".into(), JsonValue::Bool(page_number_ok)),
                        ("pageSize_echoed".into(), JsonValue::Null),
                    ]),
                ),
            ]);
            if !page_number_ok {
                p_out(
                    err,
                    &format!(
                        "{} p{} 参数回读不一致：请求 pageNumber={}，响应回显 {}（证据失效，不落盘）",
                        lib,
                        page_number,
                        page_number,
                        echo.py_repr()
                    ),
                );
                return EXIT_FAIL;
            }
            let _ = write_pretty_json(&out_dir.join(format!("{}.meta.json", stem)), &meta);
            p_out(
                out,
                &format!(
                    "[ok] {} p{}: {} rows / total={} / {} bytes / {:.2}s / {}",
                    lib,
                    page_number,
                    rows_len,
                    total_s,
                    resp.raw.len(),
                    resp.duration_s,
                    &digest[..12]
                ),
            );
            std::thread::sleep(std::time::Duration::from_secs_f64(
                crate::adapters::base::MIN_INTERVAL_S,
            ));
        }
    }
    p_out(out, &format!("捕获完成 → {}", raw_dir.display()));
    EXIT_OK
}

#[cfg(not(feature = "fetch"))]
fn cmd_capture(_opts: &Opts, _out: &mut String, err: &mut String) -> i32 {
    p_out(err, FETCH_DISABLED_MSG);
    EXIT_UNIMPLEMENTED
}

/// CLI 入口（原始缓冲；main 负责 CRLF 翻译后写标准输出/错误）。
pub fn execute(argv: &[String]) -> crate::Outcome {
    let mut out = String::new();
    let mut err = String::new();
    let code = dispatch(argv, &mut out, &mut err);
    crate::Outcome {
        code,
        stdout: out.into_bytes(),
        stderr: err.into_bytes(),
    }
}
