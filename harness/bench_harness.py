"""Benchmark harness: one command yields a "baseline vs rust vs speed-up" table.

Three measurement regimes, identical to the Phase-1 inventory (baselines/):

  cold     every sample spawns a fresh process (subprocess.Popen); 1 warm-up +
           n runs; min/median/mean/max seconds and PeakWorkingSet via
           psapi.GetProcessMemoryInfo (baselines/measure.py).
  inproc   process-internal single call: Python imports the CLI module and loops
           main(argv) with stdout on devnull; Rust loops its in-process
           entry point into a memory sink. No process creation
           (baselines/inproc_rules.py).
  pure     engine compute only: pack.evaluate(subject, basis) with inputs parsed
           once beforehand (baselines/inproc_pure.py).

Outputs a JSON report and a Markdown report with:

    | case | python cold ms | rust cold ms | cold x | python inproc ms | rust inproc ms | inproc x | ... |

and a "notes" block that includes the Windows process-creation floor
(harness/reference/spawn_floors.json), so a cold-start speed-up is never
reported without its physical ceiling.

Usage:
    python harness/bench_harness.py --config harness/cases/speccalc-smoke-bench.json \
        --json results/bench-speccalc-smoke.json --md results/bench-speccalc-smoke.md
"""
from __future__ import annotations

import argparse
import ctypes
import ctypes.wintypes as wt
import json
import os
import statistics
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
DRIVER = os.path.join(HERE, "py_inproc_driver.py")


# ---------------------------------------------------------------------------
# Cold-start measurement (port of baselines/measure.py)
# ---------------------------------------------------------------------------
class PROCESS_MEMORY_COUNTERS(ctypes.Structure):
    _fields_ = [
        ("cb", wt.DWORD),
        ("PageFaultCount", wt.DWORD),
        ("PeakWorkingSetSize", ctypes.c_size_t),
        ("WorkingSetSize", ctypes.c_size_t),
        ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPagedPoolUsage", ctypes.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
        ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
        ("PagefileUsage", ctypes.c_size_t),
        ("PeakPagefileUsage", ctypes.c_size_t),
    ]


def _peak_ws(handle):
    if os.name != "nt":
        return None
    counters = PROCESS_MEMORY_COUNTERS()
    counters.cb = ctypes.sizeof(counters)
    ok = ctypes.windll.psapi.GetProcessMemoryInfo(
        wt.HANDLE(int(handle)), ctypes.byref(counters), counters.cb
    )
    if not ok:
        return None
    return counters.PeakWorkingSetSize


def run_once(cmd, cwd=None, env=None, timeout=120):
    t0 = time.perf_counter()
    proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    out, err = proc.communicate(timeout=timeout)
    dt = time.perf_counter() - t0
    peak = _peak_ws(proc._handle)
    return {
        "seconds": dt,
        "peak_ws_bytes": peak,
        "returncode": proc.returncode,
        "stdout_bytes": len(out or b""),
        "stderr_head": (err or b"")[:300].decode("utf-8", "replace"),
    }


def summarize_runs(runs):
    secs = [r["seconds"] for r in runs]
    peaks = [r["peak_ws_bytes"] for r in runs if r.get("peak_ws_bytes")]
    return {
        "n": len(secs),
        "min_ms": round(min(secs) * 1000.0, 3),
        "median_ms": round(statistics.median(secs) * 1000.0, 3),
        "mean_ms": round(statistics.mean(secs) * 1000.0, 3),
        "max_ms": round(max(secs) * 1000.0, 3),
        "peak_ws_max_mb": round(max(peaks) / 1048576.0, 2) if peaks else None,
        "returncode": runs[-1]["returncode"],
        "stdout_bytes": runs[-1]["stdout_bytes"],
        "stderr_head": runs[-1]["stderr_head"],
    }


def bench_cold(cmd, cwd, env, n, warmup=1):
    for _ in range(warmup):
        run_once(cmd, cwd=cwd, env=env)
    runs = [run_once(cmd, cwd=cwd, env=env) for _ in range(n)]
    return summarize_runs(runs)


# ---------------------------------------------------------------------------
# Config helpers (same placeholder rules as diff_harness.py)
# ---------------------------------------------------------------------------
def expand(text: str, tokens: dict) -> str:
    out = text
    for key, value in tokens.items():
        out = out.replace("{" + key + "}", value)
    return out


def build_tokens(cfg: dict, cfg_dir: str, impl: dict) -> dict:
    tokens = {"config_dir": cfg_dir}
    for key in ("workspace", "legacy_repos"):
        if key in cfg:
            value = cfg[key]
            tokens[key] = os.path.normpath(value if os.path.isabs(value) else os.path.join(cfg_dir, value))
    for key, value in (impl.get("tokens") or {}).items():
        tokens[key] = expand(value, tokens)
    return tokens


def impl_env(impl: dict, tokens: dict, base_env: dict) -> dict:
    env = dict(base_env)
    for key, value in (impl.get("env") or {}).items():
        env[key] = expand(str(value), tokens)
    return env


def ratio(python_ms, rust_ms):
    if python_ms is None or rust_ms is None or rust_ms <= 0:
        return None
    return round(python_ms / rust_ms, 2)


# ---------------------------------------------------------------------------
# In-process drivers
# ---------------------------------------------------------------------------
def run_inproc_python(impl, tokens, env, args, n):
    cmd = [
        sys.executable, DRIVER, "--mode", "cli", "--n", str(n),
        "--cwd", expand(impl["cwd"], tokens),
        "--pythonpath", env.get("PYTHONPATH", ""),
        "--module", impl["module"], "--",
    ] + args
    proc = subprocess.run(cmd, env=env, capture_output=True, timeout=600)
    if proc.returncode != 0:
        raise RuntimeError("python inproc driver failed: %s" % proc.stderr.decode("utf-8", "replace")[:500])
    return json.loads(proc.stdout.decode("utf-8").strip().splitlines()[-1])


def run_inproc_rust(impl, tokens, env, args, n):
    exe = expand(impl["inproc_exe"], tokens)
    cmd = [exe, "--mode", "inproc", "--n", str(n), "--argv", json.dumps(args, ensure_ascii=False)]
    proc = subprocess.run(cmd, cwd=expand(impl["cwd"], tokens), env=env, capture_output=True, timeout=600)
    if proc.returncode != 0:
        raise RuntimeError("rust inproc driver failed: %s" % proc.stderr.decode("utf-8", "replace")[:500])
    return json.loads(proc.stdout.decode("utf-8").strip().splitlines()[-1])


def run_pure_python(impl, tokens, env, spec):
    cmd = [
        sys.executable, DRIVER, "--mode", "pure", "--n", str(spec.get("n", 1000)),
        "--cwd", expand(impl["cwd"], tokens),
        "--pythonpath", env.get("PYTHONPATH", ""),
        "--adapter", spec["adapter"], "--organ", spec["organ"],
        "--input", expand(spec["input"], tokens),
        "--basis", expand(spec.get("basis", ""), tokens),
    ]
    proc = subprocess.run(cmd, env=env, capture_output=True, timeout=900)
    if proc.returncode != 0:
        raise RuntimeError("python pure driver failed: %s" % proc.stderr.decode("utf-8", "replace")[:500])
    return json.loads(proc.stdout.decode("utf-8").strip().splitlines()[-1])


def run_pure_rust(impl, tokens, env, spec):
    exe = expand(impl["inproc_exe"], tokens)
    cmd = [
        exe, "--mode", "pure", "--n", str(spec.get("n", 1000)),
        "--input", expand(spec["input"], tokens),
        "--basis", expand(spec["basis"], tokens),
    ]
    proc = subprocess.run(cmd, cwd=expand(impl["cwd"], tokens), env=env, capture_output=True, timeout=900)
    if proc.returncode != 0:
        raise RuntimeError("rust pure driver failed: %s" % proc.stderr.decode("utf-8", "replace")[:500])
    return json.loads(proc.stdout.decode("utf-8").strip().splitlines()[-1])


# ---------------------------------------------------------------------------
# Reports
# ---------------------------------------------------------------------------
def spawn_floor_block(cfg, cfg_dir):
    rel = cfg.get("spawn_floor")
    if not rel:
        return None
    path = rel if os.path.isabs(rel) else os.path.join(cfg_dir, rel)
    if not os.path.exists(path):
        return None
    with open(path, "r", encoding="utf-8") as fh:
        raw = json.load(fh)
    out = {}
    for key, value in raw.items():
        out[key] = {
            "n": value.get("n"),
            "min_ms": round(value["min_s"] * 1000.0, 2),
            "median_ms": round(value["median_s"] * 1000.0, 2),
            "peak_ws_max_mb": value.get("peak_ws_max_mb"),
        }
    return out


def build_notes(spawn_floor):
    notes = [
        "冷启动口径：每次新进程（subprocess.Popen），1 次预热 + n 次，取 min/median/max，PeakWorkingSet 由 psapi.GetProcessMemoryInfo 取得（沿用 baselines/measure.py）。",
        "进程内口径：Python 导入 CLI 模块后循环调用 main(argv)、stdout 重定向到 devnull；Rust 循环调用进程内入口写入内存 sink（不含进程创建）；n 次取中位（沿用 baselines/inproc_rules.py）。",
        "纯计算口径：只调用 pack.evaluate(subject, basis)，输入 JSON 预先读入；Python/Rust 各自 n 次取中位（沿用 baselines/inproc_pure.py）。",
        "倍数列 = python 中位耗时 / rust 中位耗时（>1 表示 Rust 更快）。",
    ]
    if spawn_floor:
        rust = spawn_floor.get("rust_list", {})
        py = spawn_floor.get("python_noop", {})
        imp = spawn_floor.get("python_import_json", {})
        cmd = spawn_floor.get("cmd_noop", {})
        notes.append(
            "Windows 进程创建地板（harness/reference/spawn_floors.json，Phase-1 实测）：Rust 极小二进制冷启动 min %.2f / 中位 %.2f ms（峰值 WS %s MB）；"
            "python -c pass min %.2f / 中位 %.2f ms；python -c 'import json,argparse,hashlib,re,unicodedata' min %.2f / 中位 %.2f ms；cmd /c echo min %.2f / 中位 %.2f ms。"
            "因此 CLI 冷启动端到端最多约 8–15×（Python→Rust），不能把解释器启动包装成算法 100×。"
            % (
                rust.get("min_ms", 0), rust.get("median_ms", 0), rust.get("peak_ws_max_mb"),
                py.get("min_ms", 0), py.get("median_ms", 0),
                imp.get("min_ms", 0), imp.get("median_ms", 0),
                cmd.get("min_ms", 0), cmd.get("median_ms", 0),
            )
        )
    return notes


def render_markdown(report: dict) -> str:
    lines = []
    lines.append("# Benchmark report: %s" % report["product"])
    lines.append("")
    lines.append("三口径：cold（新进程）/ inproc（进程内单次调用）/ pure（仅器官计算）。倍数列 = python 中位 / rust 中位。")
    lines.append("")
    lines.append("## cold & inproc")
    lines.append("")
    lines.append("| case | python cold med ms | rust cold med ms | cold × | python inproc med ms | rust inproc med ms | inproc × | py peak MB | rs peak MB |")
    lines.append("|---|---|---|---|---|---|---|---|---|")
    for case in report["cases"]:
        cold = case.get("cold", {})
        inproc = case.get("inproc", {})
        pc, rc = cold.get("python", {}), cold.get("rust", {})
        pi, ri = inproc.get("python", {}), inproc.get("rust", {})
        lines.append("| %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (
            case["id"].replace("|", "\\|"),
            pc.get("median_ms"), rc.get("median_ms"), cold.get("speedup"),
            pi.get("median_ms"), ri.get("median_ms"), inproc.get("speedup"),
            pc.get("peak_ws_max_mb"), rc.get("peak_ws_max_mb"),
        ))
    if report.get("pure"):
        lines.append("")
        lines.append("## pure compute (pack.evaluate only)")
        lines.append("")
        lines.append("| pure case | n | python med ms | rust med ms | × |")
        lines.append("|---|---|---|---|---|")
        for item in report["pure"]:
            lines.append("| %s | %s | %s | %s | %s |" % (
                item["id"].replace("|", "\\|"), item.get("n"),
                item["python"]["median_ms"], item["rust"]["median_ms"], item["speedup"],
            ))
    if report.get("spawn_floor"):
        lines.append("")
        lines.append("## spawn floor (Windows process creation)")
        lines.append("")
        lines.append("| process | n | min ms | median ms | peak WS MB |")
        lines.append("|---|---|---|---|---|")
        for name, row in report["spawn_floor"].items():
            lines.append("| %s | %s | %s | %s | %s |" % (
                name, row.get("n"), row.get("min_ms"), row.get("median_ms"), row.get("peak_ws_max_mb")))
    lines.append("")
    lines.append("## notes")
    lines.append("")
    for note in report.get("notes", []):
        lines.append("- " + note)
    lines.append("")
    return "\n".join(lines)


def main(argv=None):
    ap = argparse.ArgumentParser(description="baseline (python) vs rust benchmark harness")
    ap.add_argument("--config", required=True)
    ap.add_argument("--json")
    ap.add_argument("--md")
    ap.add_argument("--only", help="only cases/pure whose id contains this substring")
    ap.add_argument("--cold-n", type=int, help="override cold iterations")
    ap.add_argument("--inproc-n", type=int, help="override in-process iterations")
    args = ap.parse_args(argv)

    cfg_path = os.path.abspath(args.config)
    with open(cfg_path, "r", encoding="utf-8") as fh:
        cfg = json.load(fh)
    cfg_dir = os.path.dirname(cfg_path)
    base_env = os.environ.copy()
    base_env["PYTHONDONTWRITEBYTECODE"] = "1"
    base_env["PYTHONIOENCODING"] = "utf-8"
    base_env["PYTHONUTF8"] = "1"
    base_env.update(cfg.get("env") or {})

    impls = cfg["impls"]
    py_tokens = build_tokens(cfg, cfg_dir, impls["python"])
    rs_tokens = build_tokens(cfg, cfg_dir, impls["rust"])
    py_env = impl_env(impls["python"], py_tokens, base_env)
    rs_env = impl_env(impls["rust"], rs_tokens, base_env)
    py_cwd = expand(impls["python"]["cwd"], py_tokens)
    rs_cwd = expand(impls["rust"]["cwd"], rs_tokens)

    cases_out = []
    for case in cfg.get("cases", []):
        if args.only and args.only not in case["id"]:
            continue
        cold_n = args.cold_n or case.get("cold_n", cfg.get("cold_n", 10))
        inproc_n = args.inproc_n or case.get("inproc_n", cfg.get("inproc_n", 40))
        py_args = [expand(a, py_tokens) for a in case["args"]]
        rs_args = [expand(a, rs_tokens) for a in case["args"]]
        py_cmd = [expand(p, py_tokens) for p in impls["python"]["cmd"]] + py_args
        rs_cmd = [expand(p, rs_tokens) for p in impls["rust"]["cmd"]] + rs_args
        entry = {"id": case["id"], "args": case["args"]}
        entry["cold"] = {
            "python": bench_cold(py_cmd, py_cwd, py_env, cold_n),
            "rust": bench_cold(rs_cmd, rs_cwd, rs_env, cold_n),
        }
        entry["cold"]["speedup"] = ratio(entry["cold"]["python"]["median_ms"], entry["cold"]["rust"]["median_ms"])
        pi = run_inproc_python(impls["python"], py_tokens, py_env, py_args, inproc_n)
        ri = run_inproc_rust(impls["rust"], rs_tokens, rs_env, rs_args, inproc_n)
        entry["inproc"] = {"python": pi, "rust": ri, "speedup": ratio(pi["median_ms"], ri["median_ms"])}
        cases_out.append(entry)
        print("case %-46s cold py=%8.2f ms rs=%7.2f ms x%-6s | inproc py=%7.3f ms rs=%7.4f ms x%s" % (
            case["id"], entry["cold"]["python"]["median_ms"], entry["cold"]["rust"]["median_ms"],
            entry["cold"]["speedup"], pi["median_ms"], ri["median_ms"], entry["inproc"]["speedup"]))

    pure_out = []
    for spec in cfg.get("pure", []):
        if args.only and args.only not in spec["id"]:
            continue
        pi = run_pure_python(impls["python"], py_tokens, py_env, spec)
        ri = run_pure_rust(impls["rust"], rs_tokens, rs_env, spec)
        item = {"id": spec["id"], "n": spec.get("n", 1000), "python": pi, "rust": ri,
                "speedup": ratio(pi["median_ms"], ri["median_ms"])}
        pure_out.append(item)
        print("pure %-46s py=%9.4f ms rs=%9.4f ms x%s" % (
            spec["id"], pi["median_ms"], ri["median_ms"], item["speedup"]))

    spawn_floor = spawn_floor_block(cfg, cfg_dir)
    report = {
        "product": cfg.get("product", ""),
        "config": cfg_path,
        "methodology": {
            "cold": "fresh process per sample (warmup 1 + n), min/median/mean/max, PeakWorkingSet via psapi",
            "inproc": "process-internal single call (Python main(argv) with stdout=devnull; Rust run() into Vec sink)",
            "pure": "pack.evaluate(subject, basis) with inputs pre-loaded",
        },
        "cases": cases_out,
        "pure": pure_out,
        "spawn_floor": spawn_floor,
        "notes": build_notes(spawn_floor),
    }
    if args.json:
        os.makedirs(os.path.dirname(os.path.abspath(args.json)), exist_ok=True)
        with open(args.json, "w", encoding="utf-8") as fh:
            json.dump(report, fh, ensure_ascii=False, indent=2)
            fh.write("\n")
    md = render_markdown(report)
    if args.md:
        os.makedirs(os.path.dirname(os.path.abspath(args.md)), exist_ok=True)
        with open(args.md, "w", encoding="utf-8") as fh:
            fh.write(md)
    print()
    print(md)
    return 0


if __name__ == "__main__":
    sys.exit(main())
