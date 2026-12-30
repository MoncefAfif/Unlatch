"""Generate the Revo Pro chart and medians from a complete paired run."""
from pathlib import Path
from statistics import median
import argparse
import csv
import math
from html import escape

ROOT = Path(__file__).resolve().parent
LABELS = ("Startup to a responsive window", "Working set at five seconds",
          "Private commit at five seconds", "CPU over the first five seconds",
          "Launch to last common registry entry", "First to last common entry")
UNITS = ("ms", "MiB", "MiB", "%", "ms", "ms")
NAMES = ("Unlatch", "Revo")
PRODUCTS = ("Unlatch 0.11.0", "Revo Uninstaller Pro 5.5.6")
PAIRS = range(1, 7)
COLORS = ("#37d59b", "#ff7179")


def require(ok, text):
    if not ok:
        raise ValueError(text)


def samples(log):
    rows = [r for r in csv.reader(log.splitlines()) if r]
    require(rows and rows[-1] == ["Complete"], "Incomplete benchmark")
    require(len(rows[0]) == 2 and rows[0][0] == "INDEX", "Missing registry index")
    indexed = int(rows[0][1])
    common_rows = [r for r in rows if r[0] == "COMMON"]
    require(len(common_rows) == 1 and len(common_rows[0]) == 2, "Missing or duplicate COMMON")
    common = int(common_rows[0][1])
    require(0 <= common <= indexed, "Inconsistent registry coverage")

    keys = {(i, n) for i in PAIRS for n in NAMES}
    warmups = {(0, n) for n in NAMES}
    columns = {"RESOURCE": 12, "DETAIL": 17, "ACCESS": 8}
    records = {kind: {} for kind in columns}
    for row in rows[1:-1]:
        kind = row[0]
        if kind == "COMMON":
            continue
        require(kind in records and len(row) == columns[kind], f"Bad {kind} row")
        key = int(row[1]), row[2]
        require(key not in records[kind], f"Duplicate {kind} row for {key}")
        require(all(math.isfinite(float(x)) for x in row[3:]), f"Nonfinite {kind} for {key}")
        records[kind][key] = row
    for kind, group in records.items():
        wanted = keys if kind == "ACCESS" else keys | warmups
        require(set(group) == wanted, f"Missing or unexpected {kind} sample")
    order = [(i, n) for i in range(7) for n in (NAMES if i % 2 else NAMES[::-1])]
    require(list(records["RESOURCE"]) == order, "Unexpected launch order")

    resources, elapsed, scans = {}, {}, {}
    processors = {int(r[8]) for r in records["RESOURCE"].values()}
    require(len(processors) == 1 and min(processors) > 0, "Inconsistent processor counts")
    for key, r in records["RESOURCE"].items():
        startup, wall, cpu = float(r[3]), float(r[7]), float(r[9])
        require(0 < startup <= wall and int(r[10]) >= 480 and int(r[11]) >= 300,
                f"Invalid window or timing for {key}")
        require(int(r[4]) > 0 and int(r[5]) > 0 and 0 <= cpu <= 100,
                f"Invalid process readings for {key}")
        # The collector rounds both input durations to three decimal places.
        require(float(r[6]) >= 0 and math.isclose(cpu, 100 * float(r[6]) / wall / int(r[8]),
                                                 abs_tol=0.00004),
                f"CPU percentage disagrees with process time for {key}")
        if key in warmups:
            continue
        elapsed[key] = wall
        resources[key] = [startup, int(r[4]) / 2**20, int(r[5]) / 2**20, cpu]
        d = records["DETAIL"][key]
        a = records["ACCESS"][key]
        require(int(a[3]) == common and common <= int(d[4]) <= indexed,
                f"Registry counts disagree for {key}")
        require(a[7] == d[14] and a[7] in ("0", "1"), f"Inconsistent trace flag for {key}")
        first, last, span = map(float, a[4:7])
        duration, latest, quiet = float(d[3]), float(d[11]), float(d[13])
        require(duration >= wall and quiet >= 0, f"Inconsistent trace duration for {key}")
        if common:
            require(0 <= first <= last <= latest <= duration
                    and span >= 0 and abs(last - first - span) <= 0.0011,
                    f"Invalid registry timing for {key}")
        else:
            require(first == last == span == -1, f"Unexpected timing with no coverage for {key}")
        if a[7] == "1":
            require(int(d[9]) == int(d[10]) == 0 and int(d[4]) >= 30
                    and duration - latest >= 1998.999 and quiet >= 998.999,
                    f"Trace marked valid despite errors, loss or activity for {key}")
            scans[key] = [last, span]

    # A smaller intersection than INDEX is valid. Never compare different sets of
    # entries, or silently skip a trace failure for just one of the applications.
    if common >= 30 and scans.keys() == keys:
        for key in resources:
            resources[key] += scans[key]
    # A late window can delay one side of a sample. Retain both startup times
    # and the independently measured trace, and exclude both five-second readings.
    on_time = [i for i in PAIRS if all(4900 <= elapsed[i, n] <= 5300 for n in NAMES)]
    require(len(on_time) >= 3, "Insufficient pairs at five seconds")
    return resources, indexed, common, elapsed, on_time


def fmt(v, unit):
    return f"{v:,.3f}%" if unit == "%" else f"{v:,.2f} {unit}"


def render(data, indexed, common, elapsed, on_time, *, summary_only=False):
    size = len(next(iter(data.values())))

    def pairs(metric):
        return on_time if metric in (1, 2, 3) else PAIRS

    values = [[median(data[i, n][j] for i in pairs(j)) for n in NAMES] for j in range(size)]
    print(f"Six startup pairs, five-second pairs {on_time}, registry intersection {common}/{indexed}")
    for name in NAMES:
        startup = [data[i, name][0] for i in PAIRS]
        print(f"{name} startup range {min(startup):.2f}-{max(startup):.2f} ms")
    if size != 6:
        print("Registry timing omitted because coverage or trace validity was insufficient")
    print("Metric | Pairs | Unlatch | Revo Pro | Unlatch vs Revo median")
    for j, (unlatch, revo) in enumerate(values):
        relative = f"{100 * (unlatch - revo) / revo:+.1f}%" if revo else "n/a"
        print(LABELS[j], len(pairs(j)), fmt(unlatch, UNITS[j]), fmt(revo, UNITS[j]),
              relative, sep=" | ")
    if summary_only:
        return
    height = 162 + size * 112
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 980 {height}" role="img" aria-labelledby="title desc">',
           f'<title id="title">{PRODUCTS[0]} and {PRODUCTS[1]}</title>',
           f'<desc id="desc">Six startup pairs and {len(on_time)} five-second pairs. Each metric starts at zero.</desc>',
           f'<rect width="980" height="{height}" rx="20" fill="#111728"/>',
           '<g font-family="Segoe UI,Arial,sans-serif" fill="#f4f6ff">']
    def text(x, y, s, size=16, color="#f4f6ff", weight=400, anchor="start"):
        svg.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" font-weight="{weight}" text-anchor="{anchor}">{escape(s)}</text>')
    text(34, 47, "Windows 11  /  Desktop performance", 29, weight=700)
    text(945, 45, "6 PAIRED RUNS", 15, "#b1bbd5", 700, "end")
    for i, label in enumerate(PRODUCTS):
        x = 42 + i*206
        svg.append(f'<circle cx="{x}" cy="82" r="7" fill="{COLORS[i]}"/>')
        text(x+17, 88, label, 18, COLORS[i], 600)
    text(945, 87, "Medians   /   Lower is better", 16, "#c1cbe1", 400, "end")
    for j, pair in enumerate(values):
        y = 108 + 112*j
        text(34, y+26, LABELS[j], 19, weight=600)
        text(944, y+26, f"{len(pairs(j))} pairs", 15, "#b6c2da", 400, "end")
        for i, v in enumerate(pair):
            pos = y+41+i*29
            text(34, pos+14, ("Unlatch", "Revo Pro")[i], 16, COLORS[i], 600)
            width = 663*v/max(max(pair), 0.00001)
            svg.append(f'<rect x="136" y="{pos}" width="663" height="16" fill="#242e49" rx="5"/>')
            svg.append(f'<rect x="136" y="{pos}" width="{width:.3f}" height="16" rx="4" fill="{COLORS[i]}"/>')
            text(945, pos+14, fmt(v, UNITS[j]), 17, weight=600, anchor="end")
        svg.append(f'<path d="M34 {y+103}h911" stroke="#30394e"/>')
    footer = (f"{common} common registry entries   /   Access timing excludes leftover detection" if size == 6
              else "Registry access excluded because the complete series could not be verified")
    text(34, height-22, footer, 16, "#b6c2da")
    svg.append("</g></svg>")
    (ROOT / "../../assets/pro.svg").write_text("\n".join(svg)+"\n", encoding="utf8")
    with (ROOT / "pairs.csv").open("w", encoding="utf8", newline="") as out:
        w=csv.writer(out,lineterminator="\n")
        w.writerow(["pair", "product", "startup_ms", "working_set_MiB", "private_commit_MiB", "cpu_percent", "last_common_ms", "common_span_ms"][:size+2] + ["sample_elapsed_ms", "five_second_pair"])
        for key in sorted(data):
            w.writerow([*key, *data[key], elapsed[key], key[0] in on_time])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--log", type=Path, help="Summarize this log without writing any files")
    args = parser.parse_args()
    path = args.log or ROOT / "raw.txt"
    try:
        render(*samples(path.read_text(encoding="utf-8-sig")), summary_only=args.log is not None)
    except (OSError, ValueError, csv.Error) as exc:
        parser.error(str(exc))
