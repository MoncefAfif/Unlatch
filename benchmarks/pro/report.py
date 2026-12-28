"""Generate the Revo Pro chart and medians from a complete paired run."""
from pathlib import Path
from statistics import median
import csv
import math
from html import escape

ROOT = Path(__file__).resolve().parent
LABELS = ("Startup to a responsive window", "Working set at five seconds",
          "Private commit at five seconds", "CPU over the first five seconds",
          "Launch to last common registry entry", "First to last common entry")
UNITS = ("ms", "MiB", "MiB", "%", "ms", "ms")
NAMES = ("Unlatch", "Revo")
COLORS = ("#37d59b", "#ff7179")


def require(ok, text):
    if not ok:
        raise ValueError(text)


def samples(log):
    rows = list(csv.reader(log.splitlines()))
    require(rows[-1] == ["Complete"], "Incomplete benchmark")
    indexed = int(next(r[1] for r in rows if r[0] == "INDEX"))
    common = int(next(r[1] for r in rows if r[0] == "COMMON"))
    resources, scans, elapsed = {}, {}, {}
    for r in rows:
        if r[0] not in ("RESOURCE", "ACCESS", "DETAIL") or not int(r[1]):
            continue
        key = int(r[1]), r[2]
        if r[0] == "RESOURCE":
            require(key not in resources, "Duplicate resource row")
            require(0 < float(r[3]) <= float(r[7]), "Window not ready")
            elapsed[key] = float(r[7])
            resources[key] = [float(r[3]), int(r[4])/2**20, int(r[5])/2**20, float(r[9])]
        elif r[0] == "ACCESS":
            require(key not in scans, "Duplicate access row")
            scans[key] = [float(r[5]), float(r[6])] if int(r[3]) == common and int(r[7]) == 1 else []
    wanted = {(i, n) for i in range(1, 7) for n in NAMES}
    require(set(resources) == wanted, "Missing or unexpected pair")
    valid = common >= 30 and set(scans) == wanted and all(scans.values())
    if valid:
        for key in resources:
            resources[key] += scans[key]
    for values in resources.values():
        require(all(x >= 0 and math.isfinite(x) for x in values), "Bad measurement")
    # Late window readiness delays the resource sample. Keep launch and
    # trace timings from these pairs, but exclude BOTH late-pair resource
    # readings from the fixed five-second metrics. Publish every raw value.
    on_time = [i for i in range(1,7) if all(4900 <= elapsed[i,n] <= 5300 for n in NAMES)]
    require(len(on_time) >= 3, "Insufficient pairs at five seconds")
    return resources, indexed, common, elapsed, on_time


def fmt(v, unit):
    return (f"{v:,.3f}%" if unit == "%" else f"{v:,.2f} {unit}")


def render(data, indexed, common, elapsed, on_time):
    size = len(next(iter(data.values())))
    def pairs(metric):
        return on_time if metric in (1, 2, 3) else range(1, 7)
    values = [[median(data[i, n][j] for i in pairs(j)) for n in NAMES] for j in range(size)]
    print("On-time pairs",on_time)
    height = 162 + size * 112
    svg = [f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 980 {height}" role="img" aria-labelledby="title desc">',
           '<title id="title">Unlatch 0.8.0 and Revo Uninstaller Pro 5.5.6</title>',
           '<desc id="desc">Median of six paired runs. Each metric has its own zero baseline.</desc>',
           f'<rect width="980" height="{height}" rx="20" fill="#111728"/>',
           '<g font-family="Segoe UI,Arial,sans-serif" fill="#f4f6ff">']
    def text(x, y, s, size=16, color="#f4f6ff", weight=400, anchor="start"):
        svg.append(f'<text x="{x}" y="{y}" font-size="{size}" fill="{color}" font-weight="{weight}" text-anchor="{anchor}">{escape(s)}</text>')
    text(34, 47, "Windows 11  /  Desktop performance", 29, weight=700)
    text(945, 45, "6 PAIRED RUNS", 15, "#b1bbd5", 700, "end")
    for i, label in enumerate(("Unlatch 0.8.0", "Revo Uninstaller Pro 5.5.6")):
        x = 42 + i*206
        svg.append(f'<circle cx="{x}" cy="82" r="7" fill="{COLORS[i]}"/>')
        text(x+17, 88, label, 18, COLORS[i], 600)
    text(945, 87, "Medians   /   Lower is better", 16, "#c1cbe1", 400, "end")
    print("Indexed", indexed, "Common", common, "Metrics", size)
    for j, pair in enumerate(values):
        y = 108 + 112*j
        text(34, y+26, LABELS[j], 19, weight=600)
        text(944, y+26, f"{len(pairs(j))} pairs", 15, "#b6c2da", 400, "end")
        print(LABELS[j], *(fmt(v, UNITS[j]) for v in pair))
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
    render(*samples((ROOT/"raw.txt").read_text(encoding="utf8")))
