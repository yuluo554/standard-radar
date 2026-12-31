# Benchmark report: standard-radar

三口径：cold（新进程）/ inproc（进程内单次调用）/ pure（仅器官计算）。倍数列 = python 中位 / rust 中位。

## cold & inproc

| case | python cold med ms | rust cold med ms | cold × | python inproc med ms | rust inproc med ms | inproc × | py peak MB | rs peak MB |
|---|---|---|---|---|---|---|---|---|
| parse 7 standards (mixed/pending) | 148.95 | 22.443 | 6.64 | 0.7831 | 0.0105 | 74.58 | 25.68 | 5.77 |
| diff --store store_only_one (baseline, reads snapshot JSON) | 156.312 | 38.043 | 4.11 | 1.4031 | 0.2319 | 6.05 | 26.17 | 5.97 |
| report --store store_only_one --format md | 184.52 | 38.422 | 4.8 | 2.0419 | 0.7143 | 2.86 | 26.33 | 6.1 |

## pure compute (pack.evaluate only)

| pure case | n | python med ms | rust med ms | × |
|---|---|---|---|---|
| diff_entries 1k entries (10% changed) | 200 | 0.7706 | 0.0334 | 23.07 |
| diff_entries 10k entries (10% changed) | 50 | 11.4883 | 0.3997 | 28.74 |
| diff_entries 50k entries (10% changed) | 20 | 62.0365 | 1.9281 | 32.17 |
| compute_benchmark (truth fixture recompute) | 100 | 1.6411 | 0.4419 | 3.71 |

## spawn floor (Windows process creation)

| process | n | min ms | median ms | peak WS MB |
|---|---|---|---|---|
| python_noop | 20 | 27.47 | 33.45 | 12.05 |
| python_import_json | 20 | 46.58 | 62.26 | 16.55 |
| node_noop | 20 | 71.6 | 81.68 | 33.9 |
| rust_list | 30 | 9.6 | 18.09 | 4.86 |
| cmd_noop | 20 | 16.34 | 19.03 | 5.41 |

## notes

- 冷启动口径：每次新进程（subprocess.Popen），1 次预热 + n 次，取 min/median/max，PeakWorkingSet 由 psapi.GetProcessMemoryInfo 取得（沿用 baselines/measure.py）。
- 进程内口径：Python 导入 CLI 模块后循环调用 main(argv)、stdout 重定向到 devnull；Rust 循环调用进程内入口写入内存 sink（不含进程创建）；n 次取中位（沿用 baselines/inproc_rules.py）。
- 纯计算口径：只调用 pack.evaluate(subject, basis)，输入 JSON 预先读入；Python/Rust 各自 n 次取中位（沿用 baselines/inproc_pure.py）。
- 倍数列 = python 中位耗时 / rust 中位耗时（>1 表示 Rust 更快）。
- Windows 进程创建地板（harness/reference/spawn_floors.json，Phase-1 实测）：Rust 极小二进制冷启动 min 9.60 / 中位 18.09 ms（峰值 WS 4.86 MB）；python -c pass min 27.47 / 中位 33.45 ms；python -c 'import json,argparse,hashlib,re,unicodedata' min 46.58 / 中位 62.26 ms；cmd /c echo min 16.34 / 中位 19.03 ms。因此 CLI 冷启动端到端最多约 8–15×（Python→Rust），不能把解释器启动包装成算法 100×。
