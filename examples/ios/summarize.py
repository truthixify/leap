"""Summarize process-cold and warm timings from a single device."""
from pathlib import Path
from statistics import median
import json
import sys


def require(valid, reason):
    if not valid:
        raise SystemExit(reason)


trials = [json.loads(Path(p).read_text()) for p in sys.argv[1:]]
require(trials, "Pass one or more trial JSON files from one device.")
require(len({t["number"] for t in trials}) == len(trials), "Duplicate trial.")
require(len({(t["source"], t["digest"]) for t in trials}) == 1, "Mixed inputs.")
for t in trials:
    require(not t.get("failure") and not t["interrupted"], t.get("failure") or "Interrupted.")
    require(len(t["rows"]) == 12 and t["beforeBytes"] > 0, "Incomplete trial.")
    for i, row in enumerate(t["rows"]):
        require(row["revision"] == i + 1 and row["status"] == "Checked", "Check failed.")
        require(row["dependencies"] > 0 and row["evidenceBytes"] > 0, "Missing evidence.")
        require(("open" in row["timingUs"]) == (i == 0), "Unexpected environment state.")
        require(0 < row["footprintBytes"] <= row["peakBytes"] < 2**63, "Invalid footprint.")

cold = [t["rows"][0] for t in trials]
warm = [row for t in trials for row in t["rows"][1:]]


def stats(label, samples, scale=1000):
    xs = sorted(v / scale for v in samples)
    print(f"{label:<29} {len(xs):>4} {min(xs):>10.2f} {median(xs):>10.2f} {max(xs):>10.2f}")


print(f"{'Metric':<29} {'n':>4} {'min':>10} {'median':>10} {'max':>10}")
stats("First request (ms)", (r["wallUs"] for r in cold))
stats("Open + validate (ms)", (r["timingUs"]["open"] for r in cold))
stats("First session (ms)", (r["timingUs"]["check"] for r in cold))
stats("Warm request (ms)", (r["wallUs"] for r in warm))
stats("Warm process CPU (ms)", (r["cpuUs"] for r in warm))
for field in ["load", "elaborate", "dependenciesAndKernel", "export"]:
    stats(f"Warm {field} (ms)", (r["timingUs"][field] for r in warm))
stats("Initial footprint (MiB)", (t["beforeBytes"] for t in trials), 2**20)
stats("Peak footprint (MiB)", (max(r["peakBytes"] for r in t["rows"]) for t in trials), 2**20)
stats("Final footprint (MiB)", (t["rows"][-1]["footprintBytes"] for t in trials), 2**20)
