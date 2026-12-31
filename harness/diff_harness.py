"""Differential harness: Python legacy CLI vs Rust CLI, byte for byte.

For every case it runs the same argument vector against the configured Python
implementation and the Rust implementation, then compares:
  * stdout bytes
  * stderr bytes (unless the case sets "compare_stderr": false)
  * process exit code

Output: a human summary on stdout, optionally a JSON report and a Markdown
report. Exit code 0 = every case matches, 1 = at least one mismatch,
2 = harness/configuration error.

Configuration (JSON):

    {
      "product": "speccalc-smoke",
      "legacy_repos": "<path to the read-only repos dir, relative to this file>",
      "workspace": "<path to the rewrite workspace, relative to this file>",
      "timeout_s": 60,
      "impls": {
        "python": {"cwd": "...", "cmd": ["python", "-m", "speccalc.cli"],
                   "env": {"PYTHONPATH": "..."}, "tokens": {"samples": "..."}},
        "rust":   {"cwd": "...", "cmd": ["../../target/release/speccalc-rs.exe"],
                   "env": {}, "tokens": {"samples": "samples"}}
      },
      "cases": [
        {"id": "list --json", "args": ["list", "--json"]},
        {"id": "check via stdin", "args": ["check", "steel-member", "--input", "-", "--json"],
         "stdin_file": "{samples}/steel-member/a2-fillet-weld.json"}
      ]
    }

Placeholders expanded in cmd / args / cwd / env / stdin_file:
    {workspace}  rewrite workspace root       {legacy_repos}  legacy clones dir
    {samples}    per-impl token from "tokens" {config_dir}    directory of the config file
"""
from __future__ import annotations

import argparse
import difflib
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def expand(text: str, tokens: dict) -> str:
    out = text
    for key, value in tokens.items():
        out = out.replace("{" + key + "}", value)
    return out


def build_tokens(cfg: dict, cfg_dir: str, impl: dict) -> dict:
    tokens = {"config_dir": cfg_dir}
    if "workspace" in cfg:
        tokens["workspace"] = os.path.normpath(
            cfg["workspace"] if os.path.isabs(cfg["workspace"]) else os.path.join(cfg_dir, cfg["workspace"])
        )
    if "legacy_repos" in cfg:
        tokens["legacy_repos"] = os.path.normpath(
            cfg["legacy_repos"]
            if os.path.isabs(cfg["legacy_repos"])
            else os.path.join(cfg_dir, cfg["legacy_repos"])
        )
    for key, value in (impl.get("tokens") or {}).items():
        tokens[key] = expand(value, tokens)
    return tokens


def run_impl(impl: dict, tokens: dict, case: dict, base_env: dict, timeout: float):
    cwd = expand(impl["cwd"], tokens)
    cmd = [expand(part, tokens) for part in impl["cmd"]]
    args = [expand(part, tokens) for part in case.get("args", [])]
    env = dict(base_env)
    env.setdefault("PYTHONDONTWRITEBYTECODE", "1")
    for key, value in (impl.get("env") or {}).items():
        env[key] = expand(str(value), tokens)
    stdin_bytes = None
    if case.get("stdin_file"):
        stdin_path = expand(case["stdin_file"], tokens)
        if not os.path.isabs(stdin_path):
            stdin_path = os.path.join(cwd, stdin_path)
        with open(stdin_path, "rb") as fh:
            stdin_bytes = fh.read()
    elif case.get("stdin") is not None:
        stdin_bytes = case["stdin"].encode("utf-8")
    try:
        proc = subprocess.run(
            cmd + args,
            cwd=cwd,
            env=env,
            input=stdin_bytes,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            timeout=timeout,
        )
        return {"rc": proc.returncode, "stdout": proc.stdout, "stderr": proc.stderr, "error": None}
    except subprocess.TimeoutExpired:
        return {"rc": None, "stdout": b"", "stderr": b"", "error": "timeout after %ss" % timeout}
    except OSError as exc:
        return {"rc": None, "stdout": b"", "stderr": b"", "error": "could not start: %s" % exc}


def first_diff(a: bytes, b: bytes):
    if a == b:
        return None
    shorter = min(len(a), len(b))
    offset = shorter
    for i in range(shorter):
        if a[i] != b[i]:
            offset = i
            break
    line = a[:offset].count(b"\n") + 1
    return {
        "offset": offset,
        "line": line,
        "a_len": len(a),
        "b_len": len(b),
        "a_context": a[max(0, offset - 60):offset + 100].decode("utf-8", "replace"),
        "b_context": b[max(0, offset - 60):offset + 100].decode("utf-8", "replace"),
        "diff": list(
            difflib.unified_diff(
                a.decode("utf-8", "replace").splitlines(),
                b.decode("utf-8", "replace").splitlines(),
                "python",
                "rust",
                lineterm="",
                n=2,
            )
        )[:40],
    }


def compare_case(cfg: dict, cfg_dir: str, case: dict, base_env: dict):
    timeout = case.get("timeout", cfg.get("timeout_s", 120))
    results = {}
    for name in ("python", "rust"):
        impl = cfg["impls"][name]
        tokens = build_tokens(cfg, cfg_dir, impl)
        results[name] = run_impl(impl, tokens, case, base_env, timeout)
    py, rs = results["python"], results["rust"]
    entry = {
        "id": case["id"],
        "args": case.get("args", []),
        "python": {"rc": py["rc"], "stdout_len": len(py["stdout"]), "stderr_len": len(py["stderr"]), "error": py["error"]},
        "rust": {"rc": rs["rc"], "stdout_len": len(rs["stdout"]), "stderr_len": len(rs["stderr"]), "error": rs["error"]},
        "diffs": [],
    }
    if py["error"] or rs["error"]:
        entry["status"] = "error"
        if py["error"]:
            entry["diffs"].append({"stream": "runner", "side": "python", "error": py["error"]})
        if rs["error"]:
            entry["diffs"].append({"stream": "runner", "side": "rust", "error": rs["error"]})
        return entry
    if py["rc"] != rs["rc"]:
        entry["diffs"].append({"stream": "exit_code", "python": py["rc"], "rust": rs["rc"]})
    out_diff = first_diff(py["stdout"], rs["stdout"])
    if out_diff:
        out_diff["stream"] = "stdout"
        entry["diffs"].append(out_diff)
    if case.get("compare_stderr", True):
        err_diff = first_diff(py["stderr"], rs["stderr"])
        if err_diff:
            err_diff["stream"] = "stderr"
            entry["diffs"].append(err_diff)
    entry["status"] = "pass" if not entry["diffs"] else "fail"
    return entry


def render_markdown(report: dict) -> str:
    lines = []
    lines.append("# Differential report: %s" % report["product"])
    lines.append("")
    lines.append("- cases: **%d** · pass: **%d** · fail: **%d** · error: **%d**" % (
        report["summary"]["total"], report["summary"]["passed"], report["summary"]["failed"], report["summary"]["errors"]
    ))
    lines.append("")
    lines.append("| case | python rc | rust rc | py stdout B | rs stdout B | result |")
    lines.append("|---|---|---|---|---|---|")
    for c in report["cases"]:
        mark = {"pass": "PASS", "fail": "FAIL", "error": "ERROR"}[c["status"]]
        lines.append("| %s | %s | %s | %s | %s | %s |" % (
            c["id"].replace("|", "\\|"), c["python"]["rc"], c["rust"]["rc"],
            c["python"]["stdout_len"], c["rust"]["stdout_len"], mark,
        ))
    failures = [c for c in report["cases"] if c["status"] != "pass"]
    if failures:
        lines.append("")
        lines.append("## Differences")
        for c in failures:
            lines.append("")
            lines.append("### %s" % c["id"])
            lines.append("")
            lines.append("```")
            lines.append("args: %s" % " ".join(c["args"]))
            for d in c["diffs"]:
                stream = d.get("stream")
                if stream in ("stdout", "stderr"):
                    lines.append("%s differs at byte %d (line %d): python %d B vs rust %d B" % (
                        stream, d["offset"], d["line"], d["a_len"], d["b_len"]))
                    lines.append("  python: %r" % d["a_context"])
                    lines.append("  rust  : %r" % d["b_context"])
                    lines.extend("  " + row for row in d["diff"][:20])
                elif stream == "exit_code":
                    lines.append("exit code: python %s vs rust %s" % (d["python"], d["rust"]))
                else:
                    lines.append("%s error (%s): %s" % (stream, d.get("side"), d.get("error")))
            lines.append("```")
    lines.append("")
    return "\n".join(lines)


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(description="Python legacy vs Rust differential harness")
    ap.add_argument("--config", required=True, help="path to the cases JSON")
    ap.add_argument("--json", help="write the JSON report here")
    ap.add_argument("--md", help="write the Markdown report here")
    ap.add_argument("--only", help="run only cases whose id contains this substring")
    ap.add_argument("--quiet", action="store_true", help="only print the summary line")
    args = ap.parse_args(argv)

    cfg_path = os.path.abspath(args.config)
    with open(cfg_path, "r", encoding="utf-8") as fh:
        cfg = json.load(fh)
    cfg_dir = os.path.dirname(cfg_path)
    base_env = os.environ.copy()
    base_env.update(cfg.get("env") or {})
    base_env.setdefault("PYTHONDONTWRITEBYTECODE", "1")

    cases = cfg.get("cases", [])
    if args.only:
        cases = [c for c in cases if args.only in c["id"]]
    if not cases:
        print("no cases selected", file=sys.stderr)
        return 2

    entries = []
    for case in cases:
        entry = compare_case(cfg, cfg_dir, case, base_env)
        entries.append(entry)
        if not args.quiet:
            mark = {"pass": "PASS", "fail": "FAIL", "error": "ERROR"}[entry["status"]]
            print("%-4s %-52s py_rc=%-4s rs_rc=%-4s" % (mark, entry["id"], entry["python"]["rc"], entry["rust"]["rc"]))
            for d in entry["diffs"]:
                stream = d.get("stream")
                if stream in ("stdout", "stderr"):
                    print("       %s differs at byte %d (line %d); python %d B vs rust %d B" % (
                        stream, d["offset"], d["line"], d["a_len"], d["b_len"]))
                    print("       python: %r" % d["a_context"][:200])
                    print("       rust  : %r" % d["b_context"][:200])
                elif stream == "exit_code":
                    print("       exit code: python %s vs rust %s" % (d["python"], d["rust"]))
                else:
                    print("       %s error (%s): %s" % (stream, d.get("side"), d.get("error")))

    summary = {
        "total": len(entries),
        "passed": sum(1 for e in entries if e["status"] == "pass"),
        "failed": sum(1 for e in entries if e["status"] == "fail"),
        "errors": sum(1 for e in entries if e["status"] == "error"),
    }
    report = {"product": cfg.get("product", ""), "config": cfg_path, "summary": summary, "cases": entries}
    if args.json:
        os.makedirs(os.path.dirname(os.path.abspath(args.json)), exist_ok=True)
        with open(args.json, "w", encoding="utf-8") as fh:
            json.dump(report, fh, ensure_ascii=False, indent=2)
            fh.write("\n")
    if args.md:
        os.makedirs(os.path.dirname(os.path.abspath(args.md)), exist_ok=True)
        with open(args.md, "w", encoding="utf-8") as fh:
            fh.write(render_markdown(report))
    print("== diff harness: %d cases, %d pass, %d fail, %d error ==" % (
        summary["total"], summary["passed"], summary["failed"], summary["errors"]))
    return 0 if summary["passed"] == summary["total"] else 1


if __name__ == "__main__":
    sys.exit(main())
