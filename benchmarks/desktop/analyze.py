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


if __name__ == "__main__":
    path = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE/"raw.txt"
    desktop = resources(path)
    write_csv(HERE/"desktop.csv", RESOURCE, desktop)
    report(desktop, [("launch_ms", 1), ("working_set_bytes", 2**20), ("cpu_pct", 1)])
