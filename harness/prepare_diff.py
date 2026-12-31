"""Prepare .work/ (legacy oracle + per-side working dirs) for diff/bench harnesses.

What it does:
  1. `.work/oracle/standard-radar` <- legacy branch (via `git archive legacy`, or --legacy-src DIR).
     The legacy branch keeps the original Python implementation (as the read-only oracle).
  2. `.work/py` and `.work/rs` <- identical seeded working directories:
     - data/                       (repo data copy: Rust data_root + benchmark/subscriptions paths)
     - stdradar_store/raw/R0001/   (real captured GB/HB pages -> snapshot/diff/report chain)
     - store_pairs/snapshots/R1..R3 (paired fixtures -> diff/report)
     - store_only_one/snapshots/R1.json
     - store_badsnap/, store_badschema/, store_badentry/  (error-path fixtures)
     - rules_*.json                (subscription rule fixtures)

Run:
    python harness/prepare_diff.py
    python harness/diff_harness.py  --config harness/cases/standard-radar.json --json ... --md ...
    python harness/compare_workdirs.py
    python harness/bench_harness.py --config harness/cases/standard-radar-bench.json --json ... --md ...
"""
from __future__ import annotations

import argparse
import io
import json
import os
import shutil
import subprocess
import sys
import tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
if HERE not in sys.path:
    sys.path.insert(0, HERE)
REPO = os.path.dirname(HERE)
WORK = os.path.join(REPO, ".work")
ORACLE = os.path.join(WORK, "oracle", "standard-radar")


def extract_legacy() -> None:
    if os.path.isdir(ORACLE):
        shutil.rmtree(ORACLE)
    os.makedirs(ORACLE, exist_ok=True)
    proc = subprocess.run(
        ["git", "-C", REPO, "archive", "--format=tar", "legacy"],
        capture_output=True,
    )
    if proc.returncode != 0:
        raise SystemExit(
            "git archive legacy failed: "
            + proc.stderr.decode("utf-8", "replace")
            + "\n(hint: pass --legacy-src <dir> pointing to a legacy checkout)"
        )
    with tarfile.open(fileobj=io.BytesIO(proc.stdout)) as tf:
        try:
            tf.extractall(ORACLE, filter="data")
        except TypeError:  # Python < 3.12
            tf.extractall(ORACLE)


def seed(base: str) -> None:
    shutil.copytree(os.path.join(REPO, "data"), os.path.join(base, "data"))

    raw_dir = os.path.join(base, "stdradar_store", "raw", "R0001")
    os.makedirs(raw_dir)
    for lib in ("gb", "hb"):
        for page in ("p1", "p2"):
            src = os.path.join(
                REPO, "data", "snapshots", "raw", lib, "%s-%s.json" % (lib, page)
            )
            shutil.copyfile(src, os.path.join(raw_dir, "%s-%s.json" % (lib, page)))

    snaps = os.path.join(base, "store_pairs", "snapshots")
    os.makedirs(snaps)
    for rnd in ("R1", "R2", "R3"):
        shutil.copyfile(
            os.path.join(REPO, "data", "snapshots", "pairs", "rounds", "%s.json" % rnd),
            os.path.join(snaps, "%s.json" % rnd),
        )

    one = os.path.join(base, "store_only_one", "snapshots")
    os.makedirs(one)
    shutil.copyfile(
        os.path.join(REPO, "data", "snapshots", "pairs", "rounds", "R1.json"),
        os.path.join(one, "R1.json"),
    )

    bad = os.path.join(base, "store_badsnap", "snapshots")
    os.makedirs(bad)
    with open(os.path.join(bad, "R0001.json"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write("{oops")

    bad_schema = os.path.join(base, "store_badschema", "snapshots")
    os.makedirs(bad_schema)
    with open(os.path.join(bad_schema, "R0001.json"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(json.dumps({"schema_version": 2, "entries": []}, ensure_ascii=False, indent=2) + "\n")

    bad_entry = os.path.join(base, "store_badentry", "snapshots")
    os.makedirs(bad_entry)
    with open(os.path.join(bad_entry, "R0001.json"), "w", encoding="utf-8", newline="\n") as fh:
        fh.write(json.dumps({"schema_version": 1, "entries": [{"std_code": "x"}]}, ensure_ascii=False, indent=2) + "\n")

    rules_ok = {
        "version": 1,
        "groups": [
            {"name": "AI", "keywords": ["人工智能", "数据标注"]},
            {"name": "航空", "keywords": ["MH/T", "民用航空"], "exclude": ["无人机"]},
        ],
    }
    files = {
        "rules_ok.json": json.dumps(rules_ok, ensure_ascii=False, indent=2),
        "rules_bad_json.json": "{oops",
        "rules_bad_version.json": json.dumps({"version": 2, "groups": []}, ensure_ascii=False),
        "rules_bad_groups.json": json.dumps({"version": 1, "groups": "not-a-list"}, ensure_ascii=False),
    }
    for name, text in files.items():
        with open(os.path.join(base, name), "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="prepare .work/ for standard-radar diff/bench harnesses")
    ap.add_argument("--legacy-src", help="existing legacy checkout to use as the oracle")
    args = ap.parse_args(argv)
    os.makedirs(WORK, exist_ok=True)
    if args.legacy_src:
        if os.path.isdir(ORACLE):
            shutil.rmtree(ORACLE)
        shutil.copytree(
            args.legacy_src,
            ORACLE,
            ignore=shutil.ignore_patterns("__pycache__", ".git", "*.pyc", "target", ".pytest_cache"),
        )
    else:
        extract_legacy()
    for side in ("py", "rs"):
        base = os.path.join(WORK, side)
        if os.path.isdir(base):
            shutil.rmtree(base)
        os.makedirs(base)
        seed(base)
    import gen_corpus  # local module: deterministic generated corpus

    for side in ("py", "rs"):
        gen_corpus.generate(os.path.join(WORK, side))
    print("prepared: %s" % WORK)
    return 0


if __name__ == "__main__":
    sys.exit(main())
