"""Legacy-side CLI shim for the differential harness.

Routes the Rust extension subcommands (benchmark / verify-ledger / gen-pairs) to
the legacy tools/ scripts of the oracle checkout, and everything else to the
legacy Python CLI (standard_radar.cli.main) unchanged, so diff_harness can feed
the same argv to both sides.
"""
from __future__ import annotations

import os
import runpy
import sys


def main() -> None:
    repo = os.environ.get("STANDARD_RADAR_LEGACY_REPO")
    if not repo:
        raise SystemExit("STANDARD_RADAR_LEGACY_REPO not set")
    sys.path.insert(0, os.path.join(repo, "src"))
    argv = sys.argv[1:]
    tools = {
        "benchmark": "benchmark.py",
        "verify-ledger": "verify_ledger.py",
        "gen-pairs": "gen_snapshot_pairs.py",
    }
    if argv and argv[0] in tools:
        script = os.path.join(repo, "tools", tools[argv[0]])
        sys.argv = [script] + argv[1:]
        runpy.run_path(script, run_name="__main__")
        return
    from standard_radar.cli import main as cli_main

    sys.exit(cli_main(argv))


if __name__ == "__main__":
    main()
