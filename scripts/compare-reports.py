"""Compares today's Reports numbers (scripts/parity-reports.ts) with a state file's (pothole-cli reports), built from the
same dump: the state's medians by size, its WeedBuddy comparison, and the US-wide day-of-week patterns, price history
counts, store counts and newest events.

    python scripts/compare-reports.py testdata/parity/reports-ts.json.gz RS.json
"""
import gzip
import json
import math
import sys
from datetime import datetime


def ms(t):
    if t is None:
        return None
    # To the millisecond: the store keeps times in milliseconds, Postgres in microseconds.
    return math.floor(round(datetime.fromisoformat(t.replace("Z", "+00:00")).timestamp() * 1e6) / 1000)


def check(name, ts, rs):
    if ts == rs:
        print(f"{name}: {len(ts) if hasattr(ts, '__len__') else ts} the same")
        return True
    print(f"{name}: differ")
    if isinstance(ts, dict) and isinstance(rs, dict):
        only_ts = [k for k in ts if k not in rs][:5]
        only_rs = [k for k in rs if k not in ts][:5]
        diff = [(k, ts[k], rs[k]) for k in ts if k in rs and ts[k] != rs[k]][:5]
        print(f"  only today {only_ts}\n  only Rust {only_rs}\n  values {diff}")
    else:
        print(f"  today {str(ts)[:400]}\n  Rust  {str(rs)[:400]}")
    return False


def main():
    t = json.loads(gzip.open(sys.argv[1]).read())
    r = json.loads(open(sys.argv[2], encoding="utf-8").read().strip().splitlines()[-1])
    st = t["state"]
    stats, pi = t["stats"], t["priceIndex"]
    key = lambda m: (m["city"], m["state_total"], m["product_type"], m["weight_g"])
    val = lambda m: (m["median_ppg"], m["prices"], m["stores"])
    ok = check("medians", {key(m): val(m) for m in stats["medians"] if m["state"] == st}, {key(m): val(m) for m in r["medians"]})
    ckey = lambda c: c["city"]
    cval = lambda c: (c["theirs"], c["sample"], c["as_of"], c["ours"], c["prices"], c["stores"])
    ok &= check("WeedBuddy", {ckey(c): cval(c) for c in pi["weedbuddy"] if c["state"] == st}, {ckey(c): cval(c) for c in r["weedbuddy"]})
    ok &= check("weekdays", stats["weekdays"], r["weekdays"])
    ok &= check("tracking", (ms(stats["tracking"]["since"]), stats["tracking"]["changes"]), (ms(r["tracking"]["since"]), r["tracking"]["changes"]))
    ok &= check("store counts", {s["code"]: s["stores"] for s in stats["programs"]["states"] if s["stores"]}, r["storeCounts"])
    ev = lambda e: (e["kind"], e["detail"], ms(e["at"]), e["store_id"], e["store_name"], e["city"])
    ok &= check("events", sorted(map(ev, stats["events"]), key=str), sorted(map(ev, r["events"]), key=str))
    sys.exit(0 if ok else 1)


main()
