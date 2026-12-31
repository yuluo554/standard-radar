"""Deterministic generated corpus for the differential harness.

Writes identical fixtures into `.work/py` and `.work/rs`:
  * store_genraw/raw/R0001/{gb,hb}-p*.json   synthetic fetch pages (incl. mapping skips)
  * store_corpus/snapshots/R0001..R0004.json 300-entry multi-round corpus (new / changed /
                                             disappeared with debounce / reappear / pending)
  * store_edges/snapshots/R0001..R0002.json  edge values (HTML chars, pipes, empty strings,
                                             bad dates, date formats, std_code upgrades, None's)
  * store_scale1k/snapshots/R0001..R0002.json  1,000 entries x 2 rounds (~10% changed)
  * store_scale10k/snapshots/R0001..R0002.json 10,000 entries x 2 rounds (~10% changed)

No `random` module and no clock: a tiny LCG with a fixed seed keeps the corpus
byte-identical across Python versions. Usage: `python harness/gen_corpus.py`
(also called by prepare_diff.py).
"""
from __future__ import annotations

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(HERE)
WORK = os.path.join(REPO, ".work")


class Lcg:
    def __init__(self, seed: int):
        self.x = seed & 0xFFFFFFFF

    def next(self) -> int:
        self.x = (1103515245 * self.x + 12345) & 0x7FFFFFFF
        return self.x

    def below(self, n: int) -> int:
        return self.next() % n


def write_json(path: str, obj) -> None:
    os.makedirs(os.path.dirname(path), exist_ok=True)
    text = json.dumps(obj, ensure_ascii=False, indent=2) + "\n"
    with open(path, "w", encoding="utf-8", newline="\n") as fh:
        fh.write(text)


def write_round(store_dir: str, round_id: str, entries: list) -> None:
    doc = {
        "schema_version": 1,
        "meta": {"round_id": round_id, "kind": "generated"},
        "round_id": round_id,
        "entry_count": len(entries),
        "entries": entries,
    }
    write_json(os.path.join(store_dir, "snapshots", round_id + ".json"), doc)


def entry(std_id, lib, code, name, nature="推荐性", issue="2026-01-01", act="2027-01-01",
          state="现行", dept=None, extra=None):
    return {
        "std_id": std_id,
        "source_lib": lib,
        "std_code": code,
        "name_cn": name,
        "nature": nature,
        "issue_date": issue,
        "act_date": act,
        "state": state,
        "dept": dept,
        "extra": extra or {},
    }


def gen_corpus_store(base: str) -> None:
    store = os.path.join(base, "store_corpus")
    rng = Lcg(20261015)
    states = ["现行", "即将实施", "废止"]
    base_entries = {}
    for i in range(300):
        sid = "c-%03d" % i
        lib = "GB" if i % 3 else "HB"
        state = states[rng.below(3)]
        act = "2027-%02d-%02d" % (1 + rng.below(12), 1 + rng.below(28))
        nature = None if i % 29 == 0 else "推荐性"
        issue = None if i % 31 == 0 else "2026-%02d-%02d" % (1 + rng.below(9), 1 + rng.below(28))
        dept = None if lib == "GB" else "工业和信息化部"
        if i % 41 == 0:
            state = None
        base_entries[sid] = entry(
            sid, lib, "GB/T %d-2026" % (40000 + i) if lib == "GB" else "HB %d—2026" % (40000 + i),
            "生成样本：条目%03d 规范" % i, nature=nature, issue=issue, act=act, state=state,
            dept=dept, extra={"seq": str(i)} if i % 7 == 0 else {},
        )

    def changed_copy(sid, e, rnd):
        e2 = dict(e)
        i = int(sid.split("-")[1])
        if rnd == 2:
            if i % 11 == 0:
                e2["state"] = "现行" if e["state"] != "现行" else "废止"
            if i % 13 == 0:
                e2["act_date"] = "2027-06-15"
            if i % 17 == 0:
                e2["std_code"] = e["std_code"].replace("2026", "2025")
            if i % 19 == 0:
                e2["name_cn"] = e["name_cn"] + ' <b>&"\'改'
            if i % 23 == 0 and e["dept"] is None:
                e2["dept"] = "国家标准化管理委员会"
            if i % 27 == 0 and e["nature"] is None:
                e2["nature"] = "强制性"
        elif rnd == 3:
            if i % 29 == 0:
                e2["act_date"] = None
            if i % 31 == 0:
                e2["issue_date"] = "2026-10-01"
            if i % 37 == 0:
                e2["state"] = "现行"
            if i % 43 == 0:
                e2["name_cn"] = e["name_cn"] + "（修订）"
        elif rnd == 4:
            if i % 47 == 0:
                e2["state"] = "即将实施"
                e2["act_date"] = "2026-12-31"
            if i % 53 == 0:
                e2["dept"] = "交通运输部"
        return e2

    # R0001: baseline (all 300)
    order1 = ["c-%03d" % i for i in range(300)]
    r1 = [base_entries[s] for s in order1]
    # R0002: drop i%37==0 (missing #1), add 20 new ids
    dropped = [s for s in order1 if int(s.split("-")[1]) % 37 == 0]
    added_r2 = ["c-%03d" % i for i in range(300, 320)]
    r2_map = {}
    for s in order1:
        if s in dropped:
            continue
        r2_map[s] = changed_copy(s, base_entries[s], 2)
    for i, s in enumerate(added_r2):
        r2_map[s] = entry(s, "GB", "GB/T %d-2026" % (41000 + i), "生成样本：新增条目%02d" % i,
                          state="即将实施", act="2026-12-%02d" % (20 + i % 10))
    # R0003: dropped still missing (confirm), one reappears; add/drop others
    reappear = dropped[0]
    r3_map = {}
    for s, e in r2_map.items():
        i = int(s.split("-")[1])
        if i % 41 == 0 and s != reappear and i < 300:
            continue  # newly missing (only 1 round by R0003 -> not reported)
        r3_map[s] = changed_copy(s, e, 3)
    r3_map[reappear] = base_entries[reappear]
    r3_map["c-320"] = entry("c-320", "HB", "MH/T 320—2026", "生成样本：新增条目 320",
                            state="即将实施", act="2027-01-05", dept="中国民用航空局")
    # R0004: further changes, new removals confirm for R2-removed
    r4_map = {}
    for s, e in r3_map.items():
        i = int(s.split("-")[1])
        if s == "c-320":
            r4_map[s] = e
            continue
        r4_map[s] = changed_copy(s, e, 4)
    r4_map["c-321"] = entry("c-321", "GB", "GB/T 321-2026", "生成样本：末轮新增",
                            state="现行", act="2026-02-01")
    rounds = [
        ("R0001", r1),
        ("R0002", [r2_map[s] for s in order1 + added_r2 if s in r2_map]),
        ("R0003", [r3_map[s] for s in sorted(r3_map)]),
        ("R0004", [r4_map[s] for s in sorted(r4_map)]),
    ]
    for rid, entries in rounds:
        write_round(store, rid, entries)


def gen_edges_store(base: str) -> None:
    store = os.path.join(base, "store_edges")
    r1 = [
        entry("e-1", "GB", "GB/T 1-2026", '<script>alert("x") & \'y\'</script> | pipe',
              state="即将实施", act="2026-12-30"),
        entry("e-2", "GB", "GB/T 2-2026", "坏日期条目", state="即将实施", act="2026-13-40"),
        entry("e-3", "HB", "HB 3—2026", "全空可选字段", nature=None, issue=None, act=None,
              state=None, dept=None),
        entry("e-4", "GB", "GB/T 4-2026", "空状态起步", state=""),
        entry("e-5", "GB", "GB/T 5-2020", "升版条目", state="现行", act="2021-01-01"),
        entry("e-6", "HB", "MH/T 6—2026", "倒计时临界", state="即将实施", act="2027-01-30",
              dept="中国民用航空局"),
        entry("e-7", "GB", "GB/T 7-2026", "斜杠日期", state="即将实施", act="2026/12/25"),
    ]
    r2 = [
        entry("e-1", "GB", "GB/T 1-2026", '<script>alert("x") & \'y\'</script> | pipe',
              state="现行", act="2026-12-30"),
        entry("e-2", "HB", "GB/T 2-2026", "坏日期条目", state="即将实施", act="2027.01.15",
              dept="工业和信息化部"),
        entry("e-3", "HB", "HB 3—2026", "全空可选字段", nature="推荐性", issue=None, act=None,
              state=None, dept=None),
        entry("e-4", "GB", "GB/T 4-2026", "空状态起步", state="现行"),
        entry("e-5", "GB", "GB/T 5-2025", "升版条目", nature="强制性", state="即将实施",
              act="2026-06-01"),
        entry("e-6", "HB", "MH/T 6—2026", "倒计时临界", state="即将实施", act="2027-01-30",
              dept="中国民用航空局"),
        entry("e-8", "GB", "GB/T 8-2026", "第二轮新增", state="即将实施", act="2026-02-01"),
    ]
    write_round(store, "R0001", r1)
    write_round(store, "R0002", r2)


def gen_scale_store(base: str, name: str, n: int) -> None:
    store = os.path.join(base, name)
    r1 = []
    r2 = []
    for i in range(n):
        sid = "s-%06d" % i
        changed = i < n // 10
        e1 = entry(sid, "GB", "GB/T %d-2026" % (10000 + i), "批量标准%06d" % i,
                   state="即将实施", act="2026-12-01", dept="标准委")
        e2 = dict(e1)
        if changed:
            e2["state"] = "现行"
        if i % 1000 == 0:
            e2["act_date"] = "2027-03-01"
        r1.append(e1)
        r2.append(e2)
    write_round(store, "R0001", r1)
    write_round(store, "R0002", r2)


def gen_genraw_store(base: str) -> None:
    raw_dir = os.path.join(base, "store_genraw", "raw", "R0001")
    os.makedirs(raw_dir, exist_ok=True)
    gb_rows_p1 = [
        {"id": "G1", "C_STD_CODE": "GB/T 90001-2026", "C_C_NAME": "生成页条目一", "STD_NATURE": "推荐性",
         "ISSUE_DATE": "2026-09-01", "ACT_DATE": "2027-01-01", "STATE": "即将实施", "PROJECT_ID": 123},
        {"id": "G2", "C_STD_CODE": "GB/T 90002-2026", "C_C_NAME": "生成页条目二", "STD_NATURE": "",
         "STATE": "现行", "UNKNOWN_FIELD": "保留", "EMPTY_FIELD": ""},
    ]
    gb_rows_p2 = [
        {"id": "G3", "C_STD_CODE": "GB/T 90003-2026", "C_C_NAME": "生成页条目三"},
        {"id": "G4", "C_STD_CODE": "GB/T 90004-2026"},  # missing C_C_NAME -> skipped
        {"id": "", "C_STD_CODE": "GB/T 90005-2026", "C_C_NAME": "空 id"},  # skipped
    ]
    hb_rows_p1 = [
        {"id": 77, "C_STD_CODE": "MH/T 90010—2026", "C_C_NAME": "生成行标一", "CHARGE_DEPT": "中国民用航空局",
         "STD_NATURE": "推荐性", "STATE": "现行", "STD_CODE2": "MHT90010—2026", "STD_CODE5": "变体五"},
        {"id": "H2", "C_STD_CODE": "", "C_C_NAME": "空标准号"},  # skipped
    ]
    pages = {
        "gb-p1.json": {"total": 5, "pageNumber": 1, "rows": gb_rows_p1},
        "gb-p2.json": {"total": 5, "pageNumber": 2, "rows": gb_rows_p2},
        "hb-p1.json": {"total": 2, "pageNumber": 1, "rows": hb_rows_p1},
    }
    for name, body in pages.items():
        with open(os.path.join(raw_dir, name), "w", encoding="utf-8", newline="\n") as fh:
            json.dump(body, fh, ensure_ascii=False)


def generate(base: str) -> None:
    gen_genraw_store(base)
    gen_corpus_store(base)
    gen_edges_store(base)
    gen_scale_store(base, "store_scale1k", 1000)
    gen_scale_store(base, "store_scale10k", 10000)


def main(argv=None) -> int:
    for side in ("py", "rs"):
        base = os.path.join(WORK, side)
        if not os.path.isdir(base):
            raise SystemExit("run harness/prepare_diff.py first (missing %s)" % base)
        generate(base)
    print("generated corpus in %s/{py,rs}" % WORK)
    return 0


if __name__ == "__main__":
    sys.exit(main())
