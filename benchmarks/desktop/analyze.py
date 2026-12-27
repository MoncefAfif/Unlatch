"""Validate one complete alternating benchmark series and reproduce the published CSVs."""
import csv
import math
import sys
from pathlib import Path
from statistics import median

HERE = Path(__file__).resolve().parent
APPS = ("Unlatch", "Revo")
ORDER = [(str(n), app) for n in range(7) for app in (APPS if n % 2 else APPS[::-1])]
RESOURCE = ("pair app launch_ms working_set_bytes private_bytes process_cpu_ms "
            "cpu_window_ms logical_cpus cpu_pct width height").split()


def read_run(path):
    lines = path.read_text(encoding="ascii").splitlines()
    if not lines or lines[-1] != "Complete":
        raise ValueError(f"{path} is incomplete")
    return lines[:-1]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def write_csv(path, header, rows):
    with path.open("w", newline="", encoding="ascii") as stream:
        writer = csv.DictWriter(stream, fieldnames=header, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def resources(path):
    lines = read_run(path)
    require(len(lines) == 29 and "Pair mode 1" in lines[0], "expected seven pairs")
    result = []
    for i, key in enumerate(ORDER):
        kind, *values = lines[1 + 2*i].split(",")
        require(kind == "RESOURCE" and tuple(values[:2]) == key and len(values) == len(RESOURCE),
                "incomplete or misordered resource pair")
        # F5 was unreliable. Check for the matching diagnostic but exclude it from all metrics.
        require(lines[2 + 2*i].split(",")[:3] == ["SCAN", *key], "missing diagnostic")
        r = dict(zip(RESOURCE, values))
        require(all(math.isfinite(float(v)) and float(v) > 0 for col, v in r.items()
                    if col not in ("pair", "app")), "invalid resource value")
        elapsed = float(r["cpu_window_ms"])
        pct = 100 * float(r["process_cpu_ms"]) / elapsed / int(r["logical_cpus"])
        require(abs(elapsed - 5000) < 100 and abs(pct - float(r["cpu_pct"])) < 0.00002,
                "invalid CPU window or normalization")
        require(float(r["launch_ms"]) <= elapsed, "window appeared after resource sample")
        if key[0] != "0":
            result.append(r)
    return result


def report(data, columns):
    for col, divisor in columns:
        for app in APPS:
            values = [float(r[col])/divisor for r in data if r["app"] == app]
            print(col, app, "min", min(values), "median", median(values), "max", max(values))


DETAIL = ("pair app observed_ms matched absolute relative unchecked total_opens "
          "status lost last_match_ms last_open_ms cpu_quiet_ms valid roots candidates").split()
ACCESS = "pair app common first_ms covered_ms span_ms valid".split()
OUTPUT = ACCESS[:-1] + ["indexed", "matched", "observed_ms", "last_match_ms",
                        "cpu_quiet_ms", "lost", "collector_valid"]


def scans(path):
    lines = read_run(path)
    require(len(lines) == 28 and lines[0].startswith("INDEX,") and lines[15].startswith("COMMON,"),
            "incomplete scan log")
    indexed = int(lines[0].split(",")[1])
    common = int(lines[15].split(",")[1])
    # Require the entire independently indexed set. An intersection alone
    # cannot rule out an unexpected early end to the recording.
    require(30 <= common == indexed, "missing indexed records")
    details = {}
    for key, line in zip(ORDER, lines[1:15]):
        kind, *values = line.split(",")
        require(kind == "DETAIL" and len(values) == len(DETAIL) and tuple(values[:2]) == key,
                "invalid detail record or launch order")
        info = dict(zip(DETAIL, values))
        if key[0] == "0":
            continue
        require(info["status"] == info["lost"] == "0", "trace failure or lost events")
        require(info["valid"] in ("0", "1"), "invalid collector flag")
        require(common <= int(info["matched"]) <= indexed, "impossible record count")
        require(int(info["matched"]) <= int(info["absolute"]) + int(info["relative"])
                <= int(info["total_opens"]),
                "insufficient verified opens")
        # The runner's quiet check includes repeated opens. Preserve its
        # result separately from the time to first open the full index.
        elapsed = float(info["observed_ms"])
        last = float(info["last_match_ms"])
        require(math.isfinite(elapsed) and elapsed >= last > 0 and
                999 <= float(info["cpu_quiet_ms"]) <= elapsed, "invalid observation interval")
        require((info["valid"] == "1") == (elapsed - last >= 1999),
                "quiet check inconsistent with observation interval")
        details[key] = info
    result = {}
    for line in lines[16:]:
        kind, *values = line.split(",")
        key = tuple(values[:2])
        require(kind == "ACCESS" and len(values) == len(ACCESS) and key in details and key not in result,
                "unpaired scan")
        info = details[key]
        r = dict(zip(ACCESS, values))
        require(r["valid"] == info["valid"] and int(r["common"]) == common, "inconsistent common set")
        first, covered, span = (float(r[k]) for k in ("first_ms", "covered_ms", "span_ms"))
        require(0 < first < covered <= float(info["last_match_ms"]) <= float(info["observed_ms"])
                and abs(covered - first - span) < 0.002, "invalid elapsed time")
        merged = dict(info, **r, indexed=indexed, collector_valid=r["valid"])
        result[key] = {col: merged[col] for col in OUTPUT}
    return [result[key] for key in ORDER[2:]]


def quiet_pairs(scan):
    excluded = {row["pair"] for row in scan if row["collector_valid"] != "1"}
    return [row for row in scan if row["pair"] not in excluded]


if __name__ == "__main__":
    if len(sys.argv) not in (1, 3):
        raise SystemExit("Usage: python analyze.py [resource-log scan-log]")
    source, trace = map(Path, sys.argv[1:]) if len(sys.argv) == 3 else (HERE/"raw.txt", HERE/"launch.txt")
    desktop, scan = resources(source), scans(trace)
    write_csv(HERE/"desktop.csv", RESOURCE, desktop)
    write_csv(HERE/"scan.csv", OUTPUT, scan)
    report(desktop, [("launch_ms", 1), ("working_set_bytes", 2**20),
                     ("private_bytes", 2**20), ("cpu_pct", 1)])
    report(scan, [("first_ms", 1), ("covered_ms", 1), ("span_ms", 1)])
    quiet = quiet_pairs(scan)
    print("Pairs passing both post-scan quiet checks", len(quiet)//2)
    if quiet:
        report(quiet, [("covered_ms", 1), ("span_ms", 1)])
