"""Compare artifact files written by the two sides in .work/py vs .work/rs.

diff_harness compares stdout/stderr/exit_code; this script closes the loop on
files written by the commands (snapshots, events.jsonl, reports/*.md|html, ...).
Exit 0 when every file is byte-identical (same relative paths, same bytes).
"""
from __future__ import annotations

import argparse
import os
import sys


def walk(root):
    out = {}
    for dirpath, _dirnames, filenames in os.walk(root):
        for name in filenames:
            path = os.path.join(dirpath, name)
            rel = os.path.relpath(path, root).replace(os.sep, "/")
            out[rel] = path
    return out


def main(argv=None) -> int:
    here = os.path.dirname(os.path.abspath(__file__))
    repo = os.path.dirname(here)
    ap = argparse.ArgumentParser(description="byte-compare .work/py vs .work/rs artifacts")
    ap.add_argument("--py", default=os.path.join(repo, ".work", "py"))
    ap.add_argument("--rs", default=os.path.join(repo, ".work", "rs"))
    ap.add_argument("--json")
    ap.add_argument("--md")
    args = ap.parse_args(argv)
    py_files = walk(args.py)
    rs_files = walk(args.rs)
    only_py = sorted(set(py_files) - set(rs_files))
    only_rs = sorted(set(rs_files) - set(py_files))
    diffs = []
    compared = 0
    for rel in sorted(set(py_files) & set(rs_files)):
        with open(py_files[rel], "rb") as fh:
            a = fh.read()
        with open(rs_files[rel], "rb") as fh:
            b = fh.read()
        compared += 1
        if a != b:
            pos = next((i for i in range(min(len(a), len(b))) if a[i] != b[i]), min(len(a), len(b)))
            diffs.append({
                "path": rel,
                "py_bytes": len(a),
                "rs_bytes": len(b),
                "offset": pos,
                "py_context": a[max(0, pos - 40):pos + 80].decode("utf-8", "replace"),
                "rs_context": b[max(0, pos - 40):pos + 80].decode("utf-8", "replace"),
            })
    report = {
        "compared": compared,
        "only_py": only_py,
        "only_rs": only_rs,
        "byte_diffs": diffs,
        "status": "pass" if not (only_py or only_rs or diffs) else "fail",
    }
    if args.json:
        os.makedirs(os.path.dirname(os.path.abspath(args.json)), exist_ok=True)
        with open(args.json, "w", encoding="utf-8") as fh:
            import json as _json
            _json.dump(report, fh, ensure_ascii=False, indent=2)
            fh.write("\n")
    lines = ["# Workdir artifact comparison (.work/py vs .work/rs)", ""]
    lines.append("- compared files: %d" % compared)
    lines.append("- only in py: %d" % len(only_py))
    lines.append("- only in rs: %d" % len(only_rs))
    lines.append("- byte diffs: %d" % len(diffs))
    lines.append("- status: **%s**" % report["status"])
    if only_py:
        lines.append("")
        lines.append("## Only in py")
        lines.extend("- " + p for p in only_py)
    if only_rs:
        lines.append("")
        lines.append("## Only in rs")
        lines.extend("- " + p for p in only_rs)
    if diffs:
        lines.append("")
        lines.append("## Byte differences")
        for d in diffs:
            lines.append("")
            lines.append("### %s" % d["path"])
            lines.append("")
            lines.append("- py %d B vs rs %d B, first diff at byte %d" % (d["py_bytes"], d["rs_bytes"], d["offset"]))
            lines.append("- py: %r" % d["py_context"])
            lines.append("- rs: %r" % d["rs_context"])
    text = "\n".join(lines) + "\n"
    if args.md:
        os.makedirs(os.path.dirname(os.path.abspath(args.md)), exist_ok=True)
        with open(args.md, "w", encoding="utf-8", newline="\n") as fh:
            fh.write(text)
    print("== artifacts: %d compared, %d only_py, %d only_rs, %d byte_diffs -> %s ==" % (
        compared, len(only_py), len(only_rs), len(diffs), report["status"]))
    for d in diffs:
        print("DIFF %s at byte %d: py=%r rs=%r" % (d["path"], d["offset"], d["py_context"], d["rs_context"]))
    for p in only_py:
        print("ONLY_PY %s" % p)
    for p in only_rs:
        print("ONLY_RS %s" % p)
    return 0 if report["status"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
