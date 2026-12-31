# standard-radar Rust 重写说明（v1.1.0）

本文记录 Wave 1 全量 Rust 重写的架构、模块映射、性能设计、验证方法与差异清单。方案依据：`public-repos-rewrite-plan.md` §3/§4/§5.6/§7；共享框架：`organ-core-rs`（vendored 在 `crates/organ-core`，见其 `VENDORED.md`）。

## 1. 范围与结论

- **全量功能单二进制**：`fetch` / `snapshot` / `diff` / `parse` / `report` / `run` / `selftest` 全部由 Rust 实现；`tools/` 下 4 个脚本也各有等价子命令（`benchmark` / `verify-ledger` / `gen-pairs` / `capture`）。
- **离线核心零第三方依赖**：默认 feature 只依赖 vendored `organ-core`（纯 std）；`organ-core` 提供与 CPython 逐字节一致的确定性 JSON 写出器/解析器（含 3.14 报错文案）、退出码/IO/CLI 助手。
- **网络 fetch 可选**：`--features fetch` 启用 `ureq` + rustls（UA 自标识、15s 超时、仅超时重试 2 次并指数退避、非 200 不重试、解析失败不重试、限频 1s）。
- **旧实现保留**：`legacy` 分支 = 重写前 main + `tools/benchmark.py` 的 `%`→`%%` 修复（Python 3.14 argparse）；174 条 pytest 全绿（171 passed + 3 skipped）。旧 tag `v1.0.0`/`v1.0.1` 不动。
- **行为等价**：`diff_harness` 60/60 用例 stdout+stderr+exit code 逐字节一致；`compare_workdirs` 75/75 产物文件逐字节一致。
- **100× 口径**：不承诺。50k 条目 diff 存档实测 **32.2×**（配对 Python 62.04 ms → Rust 1.928 ms；复测区间 32–39×，按 Phase-1 基线 50.32 ms 折算约 26×），落在方案给的 17–50× 目标区间；冷启动 4.11–6.64×（复测 5.65–7.84×；Windows 进程创建地板 10–19 ms）。

## 2. 目录结构

```text
standard-radar/
├── Cargo.toml / Cargo.lock         workspace（crates/organ-core + crates/standard-radar）
├── crates/organ-core/              vendored 共享框架（zero-dep：json/exit/cli/io/ledger/...）
├── crates/standard-radar/
│   ├── src/
│   │   ├── main.rs                 bin 入口（CRLF 翻译后写 stdout/stderr）
│   │   ├── lib.rs                  execute()/run() 与版本
│   │   ├── cli.rs                  argparse 兼容解析、子命令、退出码、run 管线
│   │   ├── models.rs               StandardEntry（内联打包缓冲）+ from_json/to_json
│   │   ├── diffing.rs              有序切片三路归并 diff / MissingTracker / span 视图
│   │   ├── snapshot.rs             store 布局、快照读写、events.jsonl append-only
│   │   ├── states.rs               状态迁移、日期解析、倒计时（soon_bucket）
│   │   ├── stdno.rs                标准号解析与版本归并
│   │   ├── report.rs               报表模型 + MD/HTML 单一渲染源
│   │   ├── subscribe.rs            订阅规则加载/匹配
│   │   ├── benchmark.rs            真值基准复算（17/17）
│   │   ├── adapters/{base,gb,hb}.rs  抓取公共契约/翻页核心 + 双源字段映射
│   │   ├── net.rs                  ureq+rustls urlopen_page（cfg(feature="fetch")）
│   │   ├── date.rs / sha256.rs / pyfmt.rs / paths.rs
│   │   └── tools/{benchmark_tool,ledger,gen_pairs,gen_pairs_data}.rs
│   └── examples/inproc_bench.rs    bench_harness 的 inproc/pure 驱动
├── data/                           冻结资产（与 legacy 相同；assets-ledger.csv 管辖）
├── docs/ plan/                     原技术/计划文档 + 本文件
├── harness/                        差分/基准 harness、语料生成、对照脚本
├── results/                        差分/产物比对/基准/测试日志存档
└── .github/workflows/ci.yml        双轨 CI
```

## 3. Python → Rust 模块映射

| legacy Python | Rust | 说明 |
|---|---|---|
| `models.py` | `models.rs` | 键序冻结的 `StandardEntry::to_json/from_json`；字段比较规则一致 |
| `diffing.py` | `diffing.rs` | `MissingTracker`（MISSING_DEBOUNCE=2）、白名单、pending 侧不误报、std_code 升版单一事件、span 视图、事件键序 |
| `snapshot.py` | `snapshot.rs` | store 布局/轮次号 R####/字节稳定写盘（LF）/错误文案/append-only 事件流 |
| `states.py` | `states.rs` + `date.rs` | 迁移检测、YYYY-MM-DD/\/./. 日期解析、soon_bucket、倒计时（本地日期：Windows GetLocalTime，其他平台取系统 `date`） |
| `stdno.py` | `stdno.rs` | 手写正则等价解析（无 regex crate）、版本族归并/去重/最新版 |
| `report.py` | `report.rs` | 同一中间模型渲染 MD/HTML；HTML 转义与零外链；Windows 下报告文件按 Python 文本模式写 CRLF |
| `subscribe.py` | `subscribe.rs` | v1 规则校验文案逐条对齐（含 `%r` 形态） |
| `benchmark.py` | `benchmark.rs` | 事件键对齐、按类型/场景/汇总指标；`detection_rate` 以 float 输出 `1.0` |
| `adapters/base.py` | `adapters/base.rs` | 翻页核心、计数对账、参数回读、失败原因码、逐页 meta 键序 |
| `adapters/gb.py`/`hb.py` | `adapters/gb.rs`/`hb.rs` | 冻结 v1 映射（GB dept=pending、HB dept=CHARGE_DEPT、extra 全转 str/留证） |
| `compat.py` | （无需） | Rust stdout/stderr 固定 UTF-8；Windows CRLF 由 `organ_core::cli::crlf_translate` 复刻 |
| `cli.py` | `cli.rs` | 7 个 legacy 子命令参数/输出/退出码一致；帮助文本逐字节嵌入；新增 4 个工具子命令 |
| `tools/benchmark.py` | `tools/benchmark_tool.rs` | 文本表格宽度按码点数填充（与 Python %-Ns 一致） |
| `tools/verify_ledger.py` | `tools/ledger.rs` | sha256 复算、CSV 解析/生成（含引号规则） |
| `tools/gen_snapshot_pairs.py` | `tools/gen_pairs.rs` + `gen_pairs_data.rs` | 字面量冻结表 + 确定性 JSON 渲染；`--check` 位级一致、写入逐字节复现 6 个冻结文件 |
| `tools/capture_snapshots.py` | `cli.rs::cmd_capture`（feature） | 活网取证同格式 meta（时间戳/耗时类字段非确定，不在字节差分内） |

## 4. 性能设计（为什么 50k diff 是 ~2 ms）

测量口径与 Phase-1 基线一致：输入条目在计时外构造；`pure` 只计 `diff_entries` 本体（prev/curr 两轮各 n 条，前 n/10 条 state 变更）。

1. **`StandardEntry` 内联打包缓冲**（`models.rs`）：9 个字符串字段按固定顺序拼进 96 字节内联数组（超长溢出到单块 Box<str>），附 `ends[9]` 偏移与 `present` 位掩码。判"未变"＝比较 present/ends/buf_len + 一次连续 memcmp（`same_content`），不逐字段解引用堆指针、不重建字符串。`getter` 直接切片（UTF-8 不变式由构造路径保证）。
2. **有序切片三路归并**（`diffing.rs::diff_entries_sorted`）：CLI 载入快照后按 std_id 排序一次；diff 对 prev/curr 两段连续内存与 `tracker.missing` 有序键做线性归并——没有 `sorted(set(...))`、没有逐键哈希查找、没有中间 `Vec<&String>` 收集。
3. **热路径近零分配的事件**：`DiffEvent` 的 `event`/`field` 是 `&'static str`，`std_id`/`source_lib`/`std_code`/`old_value`/`new_value` 用 22 字节内联小串（`InlineStr`），`prev_round`/`curr_round` 用 `Rc<str>` 共享（每次 diff 只分配一次）。事件列表预分配容量。
4. **确定性 JSON**：复用 organ-core 的有序 `JsonValue` 与 Python 兼容写出器（缩进 2、`ensure_ascii=False`、float 最短往返 repr）。
5. 未改变语义：相等时无事件、std_code 变更只报单一升版事件、pending 侧不误报、恢复撤销去抖、事件按 std_id 升序。

## 5. 验证

### 5.1 差分语料（`harness/`）

`prepare_diff.py` 每次重建：
- oracle：`git archive legacy` → `.work/oracle/standard-radar`（真实 legacy 分支，只读使用）；
- 两侧同构工作目录 `.work/py` 与 `.work/rs`：`data/` 副本、真实抓取页种子（`store_genraw`、`stdradar_store/raw/R0001`）、冻结 R1–R3 对（`store_pairs`）、单轮 store、三类损坏 store、订阅规则夹具；
- 确定性生成语料（`gen_corpus.py`，固定 LCG 无随机/时钟）：4 轮 300 条回放 store、边界值 store（HTML/引号/竖线/空状态/坏日期/斜杠日期/空值）、1k 与 10k 批量 store。

`diff_harness.py --config harness/cases/standard-radar.json` 逐字节比较 60 个 case 的 stdout/stderr/exit code（legacy 侧经 `legacy_cli_shim.py` 把新工具子命令路由到 legacy `tools/*.py`，保证同 argv）。
`compare_workdirs.py` 比较两侧写出的所有文件（快照、事件流、日报等）。

当前结果：**60/60 通过；75/75 文件一致**（存档 `results/`）。

### 5.2 Rust 测试（108 项）

| 文件 | 数量 | 覆盖 |
|---|---|---|
| `tests/models_tools.rs` | 13 | SHA-256 向量、JSON 默认分隔符、码点填充、HTML 转义、日期校验、条目 getter/setter/溢出缓冲/None-vs-空串、from_json 报错形态、gen-pairs 位级复现 |
| `tests/diffing_states_stdno.rs` | 27 | K4 首轮基线、K5 去抖/恢复、七字段白名单、pending 阴性面、std_code 升版、冻结 R1–R3 全序列与 span 真值、有序核心与 BTreeMap 包装一致、事件键序、日期/倒计时/soon_bucket、迁移、标准号解析/版本族 |
| `tests/report_subscribe.rs` | 22 | 去重、分组、状态迁移择一与兜底、倒计时排序/阈值、pending、MD/HTML 同源与转义、确定性；订阅规则校验文案/匹配/排除/首组优先/样例文件 |
| `tests/snapshot_bench_tools.rs` | 14 | store 布局与幂等、轮次号、字节稳定、覆盖保护、损坏路径报错、多轮排序、重复 id、事件流 append/读过滤；真值基准指标与 JSON 形态；台账校验/篡改/缺失/重建复现 |
| `tests/cli_pipeline.rs` | 20 | --version/help/usage 错误/退出码、selftest 成功与失败、离线构建 fetch/run exit 3、真实抓取页 snapshot、快照错误路径、diff 全序列/span/首轮、报告内容（MD/HTML/订阅/幂等）、坏 store/坏规则/坏事件流 |
| `tests/fetch_adapters.rs` | 12 | 注入假页：GB/HB 映射、分页停止、truncated 原因、回读不一致、单库故障隔离、双库失败、round-meta 结构、限频 sleep、两轮全链路（fetch→snapshot→diff→report）、生成留证映射跳计 |
| **合计** | **108** | 全绿；`--features fetch` 下同样全绿（fetch 相关逻辑通过注入假页测试，不联网） |

> legacy 174 条测试中大量是"逐函数断言"细粒度用例；Rust 侧合并为 108 项更紧凑的集成/单元测试，断言密度不低于 legacy（见上表）。legacy 套件本身在 CI 的 `legacy-python` job 原样运行。

### 5.3 CI（`.github/workflows/ci.yml`）

- `legacy-python`：checkout `legacy` 分支到 `legacy-src`，Python 3.8/3.12 矩阵跑 `pip install -e ".[dev]"` + `pytest` + selftest；
- `rust`：`cargo fmt -p standard-radar -- --check`、`cargo clippy --all-targets -- -D warnings`（默认与 `--features fetch`）、`cargo test`、`cargo build --release --examples`；
- `differential`：checkout legacy 到 `legacy-src`，`prepare_diff.py --legacy-src` → `diff_harness` → `compare_workdirs`；
- `bench`：`bench_harness` 产出 JSON/MD 并上传 artifact；
- `hygiene`：`git ls-files` 不含 `target/`、`.work/`、`*.whl`、`*.zip`、`*.exe`、`.env`；单文件 ≤ 1 MiB。

## 6. 基准（实测，2026-12-31，Windows 11 / Python 3.14.5 / rustc 1.95.0）

见 README "实测基准"章节与 `results/bench-standard-radar.md`。摘要：

- pure diff：1k **23.07×**（0.771→0.0334 ms）、10k **28.74×**（11.488→0.400 ms）、50k **32.17×**（62.037→1.928 ms）；复测区间约 21–39×；
- pure compute_benchmark（含读小文件）：**3.71×**（1.641→0.442 ms）；
- cold：parse **6.64×**（148.95→22.44 ms）、diff **4.11×**（156.31→38.04 ms）、report **4.80×**（184.52→38.42 ms）；另一轮复测为 7.84×/6.61×/5.65×（Rust 冷启动 22–38 ms，其中 ~18 ms 是 Windows 进程创建地板，方差来自调度/Defender）；
- 峰值工作集：Python ~26 MB → Rust ~6 MB（~4.4×）；
- inproc：parse 74.58×（Python 每次重建解析器对象，Rust 几乎纯函数；不作为算法倍率宣传）、diff 6.05×、report 2.86×。

如实口径：**本仓没有 ≥100× 的指标**；单二进制/内存/冷启动是架构收益，diff 是算法+数据结构收益，数字以 `harness/bench_harness.py` 复测为准。

## 7. 与 legacy 的差异清单

见 README "与 legacy 的已知差异" 8 条（版本号、selftest 运行时行、帮助未列新子命令、未知命令可选清单、离线构建 fetch/run 行为、网络抓取不入字节差分、坏事件流/OSError 失败形态、duration 舍入、编码守卫）。除这些外，全部确定性输出与退出码与 legacy 逐字节一致。

## 8. 复跑与维护

```bash
cargo build --release --examples
python harness/prepare_diff.py
python harness/diff_harness.py --config harness/cases/standard-radar.json --json results/diff-standard-radar.json --md results/diff-standard-radar.md
python harness/compare_workdirs.py --json results/artifacts-compare.json --md results/artifacts-compare.md
python harness/bench_harness.py --config harness/cases/standard-radar-bench.json --json results/bench-standard-radar.json --md results/bench-standard-radar.md
cargo test
```

- 升级 Python 后如 organ-core JSON 报错文案变化，重跑差分即可暴露（本仓冻结输入无坏 JSON 依赖的解析报错文案除外：坏快照/坏规则用例会比对本仓 `JSONDecodeError` 文案）。
- 修改数据资产后：`standard-radar verify-ledger --update`（或 legacy `tools/verify_ledger.py --update`）重建台账并同步 `gen-pairs` 字面量表。
