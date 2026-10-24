"""Compares today's search (scripts/parity-search.ts) with the Rust search on a state file (pothole-cli search), the
milestone 7 check in PLAN-REWRITE.md: the first rows (today's limit) match field for field, and the Rust search
returns every other matching offer as well.

    python scripts/compare-search.py testdata/parity/search-ts.json.gz RS_DIR

RS_DIR holds <name>.json from `pothole-cli search` for each search in the TypeScript file.
"""
import gzip
import json
import math
import sys
from datetime import datetime

# Fields compared on every row. Times are compared as instants; the deal score (which counts menu age to the
# microsecond) within 0.15.
ROW_FIELDS = [
    "id", "tier", "storeId", "source", "name", "brand", "subtype", "strainType", "form", "infused", "licenseType",
    "thc", "thcUnit", "thca", "productKey", "price", "originalPrice", "onSale", "label", "weightG", "weightSource",
    "stock", "flags", "autoFlags", "effPrice", "effPricePerG", "effPricePer100mgThc", "afterTax", "taxRate",
    "taxIncluded", "discountPct", "typicalPricePerG", "typicalPricePer100mg", "confidence", "miles", "groupOffers",
    "groupStores", "groupMin", "groupMax", "lowestDays", "dealTitle", "itemUrl", "imageUrl", "storeName", "city",
]
TIME_FIELDS = ["fetchedAt", "saleSince"]
STORE_FIELDS = [
    "name", "address", "city", "zip", "phone", "miles", "menuItems", "licenseType", "licenseNumber", "services",
    "paidPlacement", "openNow", "status", "week", "taxRate", "taxIncluded", "bestPricePerG", "matches",
]


def ms(t):
    if t is None:
        return None
    # To the millisecond: the store keeps times in milliseconds, Postgres in microseconds.
    return math.floor(round(datetime.fromisoformat(t.replace("Z", "+00:00")).timestamp() * 1e6) / 1000)


def same(a, b):
    if isinstance(a, float) or isinstance(b, float):
        if a is None or b is None:
            return a is None and b is None
        return a == b or (math.isnan(a) and math.isnan(b))
    if isinstance(a, list) and isinstance(b, list):
        return len(a) == len(b) and all(same(x, y) for x, y in zip(a, b))
    if isinstance(a, dict) and isinstance(b, dict):
        return a.keys() == b.keys() and all(same(a[k], b[k]) for k in a)
    return a == b


def type_same(ts, rs):
    """Seeds and Clones are their own types in the rewrite; today they're under Other or Cultivation."""
    if ts == rs:
        return True
    return rs in ("Seeds", "Clones") and ts in ("Other", "Cultivation")


def compare(name, ts, rs):
    problems = []
    t_items, r_items = ts["items"], rs["items"]
    total = ts["total"]
    print(f"{name}: today {len(t_items)} rows of {total['offers']} offers at {total['stores']} stores;"
          f" Rust {len(r_items)} rows of {rs['total']['offers']} offers at {rs['total']['stores']} stores")
    if ts["total"] != rs["total"]:
        problems.append(f"totals differ: {ts['total']} vs {rs['total']}")
    grouped = ts.get("body", {}).get("group")
    expected_rows = total["offers"] if not grouped else None
    if expected_rows is not None and len(r_items) != expected_rows:
        problems.append(f"Rust returned {len(r_items)} rows, not every one of the {expected_rows} offers")
    remapped = 0
    for i, t in enumerate(t_items):
        if i >= len(r_items):
            problems.append(f"row {i}: missing in Rust")
            break
        r = r_items[i]
        diffs = [f for f in ROW_FIELDS if not same(t.get(f), r.get(f))]
        diffs += [f for f in TIME_FIELDS if ms(t.get(f)) != ms(r.get(f))]
        if not type_same(t.get("productType"), r.get("productType")):
            diffs.append("productType")
        elif t.get("productType") != r.get("productType"):
            remapped += 1
        if t.get("dealScore") is None or r.get("dealScore") is None or abs(t["dealScore"] - r["dealScore"]) > 0.15:
            diffs.append("dealScore")
        if diffs:
            problems.append(f"row {i} (item {t['id']} tier {t['tier']}): " + ", ".join(f"{f} {t.get(f)!r} vs {r.get(f)!r}" for f in diffs[:6]))
    # Every Rust row past today's limit is a real offer in order: none repeated.
    keys = [(r["id"], r["tier"]) for r in r_items]
    if len(keys) != len(set(keys)):
        problems.append("Rust rows repeat")
    t_stores = {s["id"]: s for s in ts["stores"]}
    r_stores = {s["id"]: s for s in rs["stores"]}
    if t_stores.keys() != r_stores.keys():
        problems.append(f"stores differ: only today {sorted(t_stores.keys() - r_stores.keys())}, only Rust {sorted(r_stores.keys() - t_stores.keys())}")
    for sid in sorted(t_stores.keys() & r_stores.keys()):
        t, r = t_stores[sid], r_stores[sid]
        diffs = [f for f in STORE_FIELDS if not same(t.get(f), r.get(f))]
        # The listings come in table order today, so their paid placements may join in another order.
        paid = lambda x: sorted((x or "").split(", "))
        if "paidPlacement" in diffs and paid(t.get("paidPlacement")) == paid(r.get("paidPlacement")):
            diffs.remove("paidPlacement")
        num = lambda v: float(v) if isinstance(v, int) and not isinstance(v, bool) else v
        deal = lambda x: json.dumps({k: num(v) for k, v in dict(x, endsAt=ms(x["endsAt"]), detail=x.get("detail")).items()}, sort_keys=True)
        if sorted(map(deal, t["deals"])) != sorted(map(deal, r["deals"])):
            diffs.append("deals")
        listing = lambda x: json.dumps(dict(x, menuFetchedAt=ms(x["menuFetchedAt"])), sort_keys=True)
        if sorted(map(listing, t["sources"])) != sorted(map(listing, r["sources"])):
            diffs.append("sources")
        if sorted(t.get("flags") or []) != sorted(r.get("flags") or []):
            diffs.append("flags")
        event = lambda x: (x["kind"], x["detail"], ms(x["at"]))
        if list(map(event, t["events"])) != list(map(event, r["events"])):
            diffs.append("events")
        if diffs:
            problems.append(f"store {sid}: " + ", ".join(f"{f} {t.get(f)!r} vs {r.get(f)!r}" for f in diffs[:5]))
    if remapped:
        print(f"  {remapped} rows filed under Seeds or Clones instead of Other or Cultivation")
    for p in problems[:int(__import__('os').environ.get('SHOW', 25))]:
        print("  " + p)
    if len(problems) > 25:
        print(f"  ... {len(problems) - 25} more")
    print("  same" if not problems else f"  {len(problems)} differences")
    return not problems


def main():
    ts_all = json.loads(gzip.open(sys.argv[1]).read())
    ok = True
    for name, run in ts_all.items():
        with open(f"{sys.argv[2]}/{name}.json", encoding="utf-8") as f:
            rs = json.load(f)
        run["result"]["body"] = run["body"]
        ok &= compare(name, run["result"], rs)
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
