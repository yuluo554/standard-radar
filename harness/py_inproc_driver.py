"""In-process benchmark driver for the Python legacy side (used by bench_harness.py).

Two modes, mirroring baselines/inproc_rules.py and baselines/inproc_pure.py:

  cli   import <module> (e.g. speccalc.cli), redirect stdout to devnull, call
        module.main(argv) n times, report median/min/p90 milliseconds.
  pure  load organ data once (product adapter), time pack.evaluate(subject, basis)
        only, n times.

Prints one JSON line: {"mode":..., "n":..., "median_ms":..., "min_ms":..., "p90_ms":...}
"""
from __future__ import annotations

import argparse
import contextlib
import importlib
import json
import os
import statistics
import sys
import time


def setup_paths(cwd: str, pythonpath: str):
    for entry in reversed([p for p in (pythonpath or "").split(os.pathsep) if p]):
        if entry not in sys.path:
            sys.path.insert(0, entry)
    if cwd:
        os.chdir(cwd)
    sys.dont_write_bytecode = True


def summarize(ms):
    ordered = sorted(ms)
    n = len(ordered)
    p90 = ordered[min(n - 1, int(n * 0.9))]
    return {"median_ms": round(statistics.median(ms), 4), "min_ms": round(ordered[0], 4), "p90_ms": round(p90, 4)}


def bench_cli(args):
    setup_paths(args.cwd, args.pythonpath)
    module = importlib.import_module(args.module)
    argv = list(args.argv or [])
    devnull = open(os.devnull, "w", encoding="utf-8")
    try:
        for _ in range(2):  # warmup
            with contextlib.redirect_stdout(devnull):
                module.main(argv)
        samples = []
        for _ in range(args.n):
            t0 = time.perf_counter()
            with contextlib.redirect_stdout(devnull):
                module.main(argv)
            samples.append((time.perf_counter() - t0) * 1000.0)
    finally:
        devnull.close()
    return summarize(samples)


def load_pure(args):
    setup_paths(args.cwd, args.pythonpath)
    adapter = args.adapter
    if adapter == "speccalc":
        from speccalc.engines.registry import get
        from speccalc.io.files import load_basis, read_json_object
        from speccalc.core.basis import Basis
        pack = get(args.organ)
        subject = read_json_object(args.input)
        basis = load_basis(args.basis) if args.basis else Basis.empty()
        return lambda: pack.evaluate(subject, basis)
    if adapter == "byteproof":
        from byteproof.auditors import load_builtin
        load_builtin()
        from byteproof.core.registry import get
        from byteproof.io import load_basis, load_subject
        pack = get(args.organ)
        subject = load_subject(args.input)
        basis = load_basis(args.basis, pack.slug) if args.basis else load_basis(None, pack.slug)
        return lambda: pack.evaluate(subject, basis)
    if adapter == "standard_radar":
        # Standard-radar has no organ packs; two pure workloads matching
        # crates/standard-radar/examples/inproc_bench.rs:
        #   organ="diff"               -> diff_entries on generated entry maps
        #                                 (input = entry count, changed = n // 10)
        #   organ="compute_benchmark"  -> benchmark.compute_benchmark()
        if args.organ == "compute_benchmark":
            from standard_radar.benchmark import compute_benchmark
            return lambda: compute_benchmark()
        from standard_radar.diffing import diff_entries
        from standard_radar.models import StandardEntry
        count = int(args.input)
        changed = count // 10

        def make_entries(n, changed_n):
            out = {}
            for i in range(n):
                e = StandardEntry(
                    std_id="s-%d" % i,
                    source_lib="GB",
                    std_code="GB/T %d-2026" % (10000 + i),
                    name_cn="标准%d" % i,
                    nature="推荐性",
                    issue_date="2026-01-01",
                    act_date="2026-12-01",
                    state="现行" if i < changed_n else "即将实施",
                    dept="标准委",
                )
                out[e.std_id] = e
            return out

        prev = make_entries(count, 0)
        curr = make_entries(count, changed)
        return lambda: diff_entries(prev, curr, "R1", "R2")
    if adapter == "clauseproof":
        from clauseproof.packs.registry import load_builtin as load_packs
        load_packs()
        from clauseproof.core.registry import get
        from clauseproof.core.basis import Basis
        from clauseproof.io.jsonio import read_subject
        pack = get(args.organ)
        subject = read_subject(args.input)
        basis = Basis.from_json(args.basis)
        return lambda: pack.evaluate(subject, basis)
    raise SystemExit("unknown --adapter %r (expected speccalc | byteproof | clauseproof | standard_radar)" % adapter)


def bench_pure(args):
    call = load_pure(args)
    for _ in range(3):  # warmup
        call()
    samples = []
    for _ in range(args.n):
        t0 = time.perf_counter()
        call()
        samples.append((time.perf_counter() - t0) * 1000.0)
    return summarize(samples)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--mode", choices=("cli", "pure"), required=True)
    ap.add_argument("--cwd", default="")
    ap.add_argument("--pythonpath", default="")
    ap.add_argument("--module", default="")
    ap.add_argument("--adapter", default="")
    ap.add_argument("--organ", default="")
    ap.add_argument("--input", default="")
    ap.add_argument("--basis", default="")
    ap.add_argument("--n", type=int, default=40)
    ap.add_argument("argv", nargs="*")
    args = ap.parse_args(argv)
    if args.mode == "cli":
        if not args.module:
            ap.error("--module is required in cli mode")
        result = bench_cli(args)
    else:
        result = bench_pure(args)
    result.update({"mode": args.mode, "n": args.n, "driver": "python"})
    print(json.dumps(result, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
