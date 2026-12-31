# standard-radar · 标准变更雷达（Rust 重写版）

> 本地定时抓取全国标准信息公共服务平台（std.samr.gov.cn）的 GB 国标 / HB 行标，把"新发布 / 即将实施 / 即将被代替"变成一份每日中文提醒——**快照 diff 检测变更，不是每次全量翻页**。

面向企业合规、研发、质量、采购、投标人员：标准决定产品准入 / 投标资格 / 检测依据，人工翻官网极易漏。

**状态**：✅ **v1.1.0 Rust 重写版** —— 全量功能由单个 Rust 二进制 `standard-radar` 实现（零第三方依赖的离线核心 + 可选 `fetch` feature）。
旧版 Python 实现原样保留在 [`legacy`](../../tree/legacy) 分支（含 174 条 pytest 用例，已顺手修掉 Python 3.14 argparse `%` bug），历史 tag `v1.0.0` / `v1.0.1` 仍在。
行为等价的差分证据、基准与迁移说明见 [docs/RUST-REWRITE.md](docs/RUST-REWRITE.md)。

## 特性（全量保留，单二进制实现）

- **GB / HB 双源抓取**（可选 `--features fetch`）：免鉴权 JSON 接口；单库故障隔离，不影响另一库产出；
- **快照 diff 变更检测**（招牌）：新增 / 字段变更 / 消失三类事件，字段级比较（非整条哈希），消失去抖防网络抖动误报；
- **标准号版本归并**：`GB/T 48222-2026`、`MH/T 1090—2026` 等写法归一，同前缀版本序列；
- **状态迁移与倒计时**：`即将实施 → 现行 → …` 迁移事件；"即将实施"按实施日倒计时预警；
- **关键词订阅 + 中文日报**：规则文件本地可版本管理（样例 `data/subscriptions.example.json`，真实 `subscriptions.json` 不入库）；Markdown / HTML 双格式（同一渲染源），HTML 零外链断网可开；页脚固定免责声明；
- **一条命令全链路**（`run` = 抓取 → 快照 → diff → 日报，需 `--features fetch`）；
- **同仓工具**：真值基准 `benchmark`、数据台账校验 `verify-ledger`、冻结快照/真值确定性生成 `gen-pairs`、活网取证 `capture`（需 `--features fetch`）。

## 构建与安装

需要 Rust ≥ 1.75（实测 rustc 1.95.0，Windows x86_64）。

```bash
# 纯离线核心（默认 feature：零第三方 crate，cargo build 离线可过）
cargo build --release
# 产物：target/release/standard-radar(.exe)

# 需要网络抓取（fetch / run / capture）时启用可选 feature（ureq + rustls）
cargo build --release --features fetch
```

## 快速开始

```bash
standard-radar selftest                 # 环境自检（store 可写 / 数据目录可见）
standard-radar parse GB/T 48222-2026 MH/T1090—2026   # 标准号解析与版本序列

# 分步通路（与旧版 Python CLI 参数/输出逐字节一致）
standard-radar snapshot --store ./stdradar_store      # fetch 留证 → 快照
standard-radar diff --store ./stdradar_store          # 已存轮次全序列重放 diff → events.jsonl
standard-radar diff --store ./stdradar_store --from R1 --to R3   # 两端视图
standard-radar report --store ./stdradar_store --format both --out ./reports
standard-radar report --subscriptions ./subscriptions.json     # 关键词订阅过滤

# 全链路（需 --features fetch 构建）
standard-radar run --format both --out ./reports --subscriptions ./subscriptions.json
standard-radar fetch --source gb --page-size 20 --max-pages 3

# 同仓工具（旧 tools/*.py 的 Rust 等价入口）
standard-radar benchmark            # 真值基准（人读表格）
standard-radar benchmark --json     # 机读 JSON
standard-radar benchmark --check    # 守门：检出率 100% 且误报 0，否则 exit 1
standard-radar verify-ledger        # 数据资产 sha256 台账校验（--update 重建）
standard-radar gen-pairs --check    # 确定性生成器位级一致守门（不带 --check 则重写产物）
standard-radar capture --lib both --pages 2   # 活网取证到 data/snapshots/raw（需 fetch feature）
```

首次运行只有一轮快照：diff 按首轮基线处理（不产事件，exit 0）；从第二轮起产出 new / field_changed / disappeared 事件并进日报。重复运行 `diff` 或 `run` 安全：事件流 append-only，日报消费侧按事件键去重——日报内容与运行次数无关。

### 退出码语义（与 legacy 一致）

| 退出码 | 含义 | 触发示例 |
|---|---|---|
| `0` | 成功 | 全链路完成；diff 首轮基线（零事件）也属成功 |
| `1` | 运行失败 | 两库全部抓取失败；快照/事件流损坏；订阅规则文件存在但格式坏 |
| `2` | 用法错误 | 未知命令、缺参数、`--from`/`--to` 只给一个 |
| `3` | 功能/依赖缺失 | 默认离线构建下调用 `fetch`/`run`/`capture`（需 `--features fetch`） |

## 真值基准（一条命令可复现）

```bash
standard-radar benchmark          # 打印指标（人读表格）
standard-radar benchmark --json   # 机读 JSON
standard-radar benchmark --check  # 守门：检出率须 100% 且误报 0（不达标 exit 1）
```

**实测指标（受控样本：16 条目 / 4 场景 / 17 期望事件，`data/fixtures/truth-radar-v1.json`）**：

| 事件类型 | 期望 | 命中 | 检出率 | 误报 |
|---|---|---|---|---|
| new | 5 | 5 | 100% | 0 |
| field_changed | 8 | 8 | 100% | 0 |
| disappeared | 4 | 4 | 100% | 0 |
| **汇总** | **17** | **17** | **100%** | **0** |

Rust 与 legacy Python 在同一冻结输入上的输出逐字节一致（见下"行为等价"）。
诚实口径：以上是该受控样本上的结论，**非穷举承诺**；指标算法单一出处 `crates/standard-radar/src/benchmark.rs`。

## 行为等价（差分证据）

`harness/` 内为差分与基准框架（vendored 自 Phase 0 共享器官框架并新增 standard-radar 适配）：

- **CLI 差分**（`diff_harness.py`）：legacy Python CLI（`legacy` 分支 oracle）↔ Rust 二进制，同参数同输入，比较 stdout / stderr / exit code **逐字节**。
  - 结果：**60 / 60 case 全部一致**（help/usage 错误、parse、snapshot、diff 全序列重放与 span、report MD/HTML、订阅过滤与坏规则、各类损坏 store、benchmark/verify-ledger/gen-pairs 工具命令、生成语料含 4 轮回放与 1k/10k 批量 store）。
- **产物差分**（`compare_workdirs.py`）：两侧工作目录内写出的全部文件（快照 JSON、events.jsonl、日报 MD/HTML 等）逐字节比较。
  - 结果：**75 / 75 文件一致**（0 only_py / 0 only_rs / 0 byte diff）。
- **Rust 测试**：`cargo test` 共 **108 项**全绿；`cargo clippy --all-targets -- -D warnings` 在默认与 `--features fetch` 下均全绿；`cargo fmt -p standard-radar -- --check` 通过。
- **legacy Python 套件**（`legacy` 分支）：**171 passed + 3 skipped = 174 全绿**（CI 在 Python 3.8/3.12 矩阵运行；本机 Python 3.14.5 下修复 `tools/benchmark.py` help 字符串 `%` 后同样全绿）。
- 结果存档：`results/diff-standard-radar.{json,md}`、`results/artifacts-compare.{json,md}`、`results/bench-standard-radar.{json,md}`、`results/cargo-test.txt`。

复跑：

```bash
cargo build --release --examples
python harness/prepare_diff.py                 # 从本地 legacy 分支抽取 oracle + 生成两侧工作目录与语料
python harness/diff_harness.py --config harness/cases/standard-radar.json
python harness/compare_workdirs.py
python harness/bench_harness.py --config harness/cases/standard-radar-bench.json \
    --json results/bench-standard-radar.json --md results/bench-standard-radar.md
```

## 实测基准（三口径：cold / inproc / pure）

同一机器（Windows 11 / Python 3.14.5 / rustc 1.95.0）、同一输入、同一口径；完整输出见 `results/bench-standard-radar.md`。
倍数 = python 中位耗时 ÷ rust 中位耗时。

**cold（每次新进程，1 预热 + n 次，中位）与 inproc（进程内单次调用，中位）**

| case | python cold ms | rust cold ms | cold × | python inproc ms | rust inproc ms | inproc × | py/rs 峰值 MB |
|---|---|---|---|---|---|---|---|
| parse 7 standards | 148.950 | 22.443 | **6.64** | 0.7831 | 0.0105 | 74.58 | 25.68 / 5.77 |
| diff --store store_only_one（读快照 JSON，首轮基线） | 156.312 | 38.043 | **4.11** | 1.4031 | 0.2319 | 6.05 | 26.17 / 5.97 |
| report --store store_only_one --format md | 184.520 | 38.422 | **4.80** | 2.0419 | 0.7143 | 2.86 | 26.33 / 6.10 |

**pure（仅 diff / 基准计算；输入在计时外构造，n 次取中位）**

| pure case | n | python med ms | rust med ms | × |
|---|---|---|---|---|
| diff_entries 1k entries（10% changed） | 200 | 0.7706 | 0.0334 | **23.07** |
| diff_entries 10k entries（10% changed） | 50 | 11.4883 | 0.3997 | **28.74** |
| diff_entries 50k entries（10% changed） | 20 | 62.0365 | 1.9281 | **32.17** |
| compute_benchmark（真值复算，含读文件） | 100 | 1.6411 | 0.4419 | 3.71 |

说明与诚实口径：

- **目标区间 17–50×（50k 条目 diff）**：存档一次实测 **23.1× / 28.7× / 32.2×**（1k/10k/50k），落在目标区间内（多次复测区间约 21–39×，Python 侧受机器负载波动 50–79 ms，Rust 侧 1.9–2.0 ms）。Phase-1 盘点基线为 50k = 50.32 ms，按盘点基线折算约为 **26×**；一律如实报告配对实测值，不虚报。
- **为什么能提速**：条目字符串打包进单块内联缓冲（单条一次内存比较即可判"未变"）+ 按 std_id 有序切片的三路归并（不做排序、不做逐键哈希查找）+ 事件用内联小串/共享轮次标识（热路径几乎零分配）。详见 docs/RUST-REWRITE.md。
- **冷启动不是 100×**：Windows 进程创建下限实测 Rust 极小二进制 min 9.60 / 中位 18.09 ms、python -c pass min 27.47 / 中位 33.45 ms（`harness/reference/spawn_floors.json`）。因此 CLI 冷启动端到端最多约 8–15×；本次 4.11–6.64×（另一轮复测 5.65–7.84×，Rust 冷启动中位 22–38 ms 受 Windows 调度/Defender 方差影响）属真实水平；**不把解释器启动包装成算法 100×**。
- **内存**：峰值工作集 ~25.7–26.3 MB → ~5.8–6.1 MB（约 4.3–4.4×）。
- **100× 口径**：本仓任何指标都**不承诺 100×**（方案报告 §4/§5.6：50k diff 的诚实可达倍数为 17–50×，冷启动 8× 量级）。单二进制形态是确证的架构收益，但不等价于 100×。

## 从 Python 版迁移

旧实现完整保留在 [`legacy` 分支](../../tree/legacy)（源码 `src/standard_radar/`、`tests/`、`tools/` 与 `pyproject.toml` 均在）；`main` 自 v1.1.0 起只含 Rust 实现与数据/文档。

| 旧入口（legacy 分支） | Rust 入口（main） |
|---|---|
| `python -m standard_radar <cmd>` / console script `standard-radar` | `standard-radar <cmd>`（单二进制，无需解释器/安装） |
| `python -m standard_radar fetch` | `standard-radar fetch`（需 `--features fetch` 构建；默认离线构建 exit 3 并说明） |
| `python -m standard_radar run` | `standard-radar run`（同上） |
| `python -m standard_radar snapshot/diff/parse/report/selftest` | 同名子命令，参数与 stdout/stderr/exit code 逐字节一致 |
| `py -3 tools/benchmark.py [--json\|--check]` | `standard-radar benchmark [--json\|--check]` |
| `py -3 tools/verify_ledger.py [--update]` | `standard-radar verify-ledger [--update]` |
| `py -3 tools/gen_snapshot_pairs.py [--check]` | `standard-radar gen-pairs [--check]` |
| `py -3 tools/capture_snapshots.py --lib/--pages/--page-size` | `standard-radar capture --lib/--pages/--page-size`（需 `--features fetch`） |
| `pip install -e ".[dev]"` + `pytest` | `cargo test`（108 项）+ CI 双轨自动跑 legacy 套件 |

数据目录（`data/`）、`docs/`、`plan/`、`CHANGELOG.md` 与旧 tag `v1.0.0` / `v1.0.1` 保持不变；`data/assets-ledger.csv` sha256 台账校验在 Rust 版同样 `verify-ledger` 通过。

### 与 legacy 的已知差异（如实登记）

1. `--version` / `selftest` 首行为 `standard-radar 1.1.0`（legacy 为 1.0.1）；`selftest` 的运行时/编码行反映 Rust 单二进制（不再输出 Python 版本）。
2. `--help` 与 7 个 legacy 子命令帮助文本逐字节保持一致（未在帮助里列出新增的 4 个工具子命令，避免破坏兼容；它们见上表与 `<cmd> --help`）。
3. 未知命令的 argparse 错误里可选命令清单包含 4 个新增工具子命令（11 项而不是 7 项）；其余 usage 错误文案逐字节一致。
4. 默认构建（无 `fetch` feature）调用 `fetch` / `run` / `capture` 返回 exit 3 并提示以 `--features fetch` 重新构建；legacy 默认直接联网。带 feature 的构建实现同一套抓取纪律（UA、超时 15s、超时重试 2 次退避、单库失败隔离、翻页对账/回读校验、raw+meta 留证）。
5. 网络抓取结果含时间戳/耗时（`captured_at` / `duration_s`）不可逐字节比对，因此 fetch 通路以 Rust 侧注入假页的测试（12 项）与 legacy 离线测试同构验证，不纳入字节差分语料。
6. 坏事件流 JSON / 未捕获 OSError 在 legacy 是未捕获异常（traceback + exit 1）；Rust 输出单行错误信息 + exit 1（退出码一致，stderr 文本不同；属更可控的失败形态）。
7. 抓取 meta 的 `duration_s` 舍入与 Python `round(x, 3)` 在极少数半值上可能差 1 ulp（不影响确定性字段与台账）。
8. `PYTHONIOENCODING`/`PYTHONUTF8` 相关编码守卫在 Rust 侧无需存在：stdout/stderr 固定 UTF-8，Windows 下仍按 Python 文本模式做 `\n\r\n` 翻译（与 legacy 一致）。

## 合规与免责

- 仅抓取标准**元数据**（标准号/名称/状态/日期/归口）；不下载标准全文、不镜像详情页；
- 抓取带限频与 UA 自标识，遵守平台 robots 与访问频率；
- 所有报告附免责声明：变更提醒与倒计时**以平台标准原文为准**，不构成合规/法律意见。

## 文档

- [docs/RUST-REWRITE.md](docs/RUST-REWRITE.md) — Rust 重写架构、模块映射、性能设计、差分/基准方法、差异清单
- [docs/tech-report.md](docs/tech-report.md) — 技术报告：接口字段映射 / diff 判定方法 / 版本归并与状态迁移规则
- [docs/RELEASE-M6.md](docs/RELEASE-M6.md) — v1.0.x（Python legacy）发布与资产对账留档
- [plan/00-README总览.md](plan/00-README总览.md) — 项目计划总览与决策记录
- [data/README.md](data/README.md) — 数据源实测记录与合成数据纪律
- [harness/](harness/) — 差分/基准 harness 与语料生成器

## License

[MIT](LICENSE) © yuluo554
