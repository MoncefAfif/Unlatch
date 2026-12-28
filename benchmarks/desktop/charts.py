"""Render the paired comparison and all observations from the validated logs."""
from html import escape
from math import floor, isfinite, log10
from statistics import median
from pathlib import Path
from xml.etree import ElementTree
import sys

from analyze import APPS, HERE, resources, scans

INK = "#191c36"
MUTED = "#505872"
PALETTE = {"Unlatch": "#008040", "Revo": "#d91e32"}
COLORS = tuple(PALETTE[app] for app in APPS)
FONT = "Segoe UI, Arial, sans-serif"


def axis_limit(maximum, intervals=4):
    """Round the data extent up to a readable multiple of the tick spacing."""
    if not isfinite(maximum) or maximum <= 0:
        raise ValueError("Axis needs finite, positive measurements")
    unit = 10 ** floor(log10(maximum / intervals))
    for step in (1, 1.25, 1.5, 2, 2.5, 3, 4, 5, 6, 7.5, 8, 10):
        limit = step * unit * intervals
        if limit >= maximum:
            return limit
    return 10 * unit * intervals


def render(panels, individual):
    title = "All six trials" if individual else "Unlatch vs Revo Free Portable"
    desc = ("Each pair has two points. Unlatch ran first in odd pairs and Revo ran first in even pairs."
            if individual else "Six warm launches per app in each test. Each pair of bars starts at zero.")
    width = 1080
    panels = list(panels)
    stride = 287 if individual else 222
    height = 166 + ((len(panels) + 1) // 2) * stride
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
           f'viewBox="0 0 {width} {height}" role="img" aria-labelledby="title desc">',
           f'<title id="title">{escape(title)}</title>',
           f'<desc id="desc">{escape(desc)}</desc>',
           f'<rect width="{width}" height="{height}" rx="24" fill="#f4f5fc"/>',
           f'<g font-family="{FONT}">']

    def label(x, y, value, size=18, weight=400, color=INK, anchor="start"):
        out.append(f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" '
                   f'font-weight="{weight}" text-anchor="{anchor}">{escape(value)}</text>')

    def rect(x, y, w, h, fill, r=0):
        out.append(f'<rect x="{x}" y="{y}" width="{w:.3f}" height="{h}" rx="{r}" fill="{fill}"/>')

    def mark(x, y, app):
        if app:
            rect(round(x-6, 2), y-6, 12, 12, COLORS[app], 1)
        else:
            out.append(f'<circle cx="{x:.2f}" cy="{y}" r="7" fill="{COLORS[app]}"/>')

    label(34, 49, title, 31, 700)
    label(35, 82, "Windows 11  /  x64  /  6 measured pairs per test" if individual else
          "Windows 11  /  x64  /  median of 6 trials per app", 19, 400, MUTED)
    for i, name in enumerate(("Unlatch 0.5.0", "Revo Free 2.7.5")):
        x = 679 + i*181
        mark(x, 48, i)
        label(x+17, 55, name, 20, 600)
    for j, (heading, caption, data, unit, decimals, limit) in enumerate(panels):
        x, y = 28 + j % 2 * 522, 110 + j // 2 * stride
        rect(x, y, 502, 267 if individual else 202, "#ffffff", 16)
        label(x+23, y+40, heading, 25, 700)
        label(x+23, y+69, caption, 18, 400, MUTED)
        if individual:
            left, span = x+59, 401
            for n in range(5):
                at = left + n * span/4
                rect(at, y+86, 1.4, 143, "#e4e7f2")
                label(at, y+251, f"{limit*n/4:,g}", 16, 500, MUTED, "middle")
            for k in range(6):
                yy = y+99+23*k
                label(x+24, yy+6, str(k+1), 16, 500, MUTED)
                p, q = [left + app[k] / limit * span for app in data]
                # Separate coincident markers vertically, preserving their x coordinates.
                offset = 5 if abs(p-q) < 14 else 0
                out.append(f'<line x1="{p:.2f}" y1="{yy-offset}" x2="{q:.2f}" y2="{yy+offset}" '
                           'stroke="#c1c6d8" stroke-width="2"/>')
                mark(p, yy-offset, 0)
                mark(q, yy+offset, 1)
        else:
            values = list(map(median, data))
            for app, v in enumerate(values):
                yy = y+112+49*app
                label(x+23, yy+7, APPS[app], 19, 600)
                rect(x+112, yy-11, 218, 22, "#eceef7", 4)
                rect(x+112, yy-11, 218*v/limit, 22, COLORS[app], 4)
                label(x+480, yy+7, f"{v:,.{decimals}f}{unit}", 20, 700, INK, "end")
    label(35, height-23, "Each row is one pair. Unlatch ran first in odd pairs, Revo first in even pairs."
          if individual else "Bars start at zero. Each metric has its own scale. Lower values mean less time, memory or CPU.",
          18, 400, MUTED)
    out.append("</g></svg>")
    svg = "\n".join(out) + "\n"
    ElementTree.fromstring(svg)
    return svg


def timeline(scan):
    """Show the measured interval on one time axis and print its duration."""
    count = scan[0]["common"]
    out = ['<svg xmlns="http://www.w3.org/2000/svg" width="1080" height="492" '
           'viewBox="0 0 1080 492" role="img" aria-labelledby="title desc">',
           f'<title id="title">Opening {count} uninstall entries at launch</title>',
           '<desc id="desc">Each segment starts at the first indexed entry and ends at the first '
           'open of the last distinct entry. Duration is listed for both apps in milliseconds.</desc>',
           '<rect width="1080" height="492" rx="24" fill="#f4f5fc"/>',
           '<rect x="27" y="104" width="1026" height="328" rx="16" fill="white"/>',
           f'<g font-family="{FONT}">']

    def text(x, y, value, size=18, weight=400, color=MUTED, anchor="start"):
        out.append(f'<text x="{x}" y="{y}" font-size="{size}" font-weight="{weight}" '
                   f'fill="{color}" text-anchor="{anchor}">{escape(value)}</text>')

    text(34, 47, f"Opening {count} uninstall entries at launch", 30, 700, INK)
    text(35, 80, "Each line starts at the first entry and ends when the app has opened every entry once.", 19)
    text(49, 140, "Pair", 18, 600)
    text(119, 140, "Time since launch", 18, 600)
    text(888, 140, "Unlatch", 19, 700, COLORS[0], "end")
    text(1024, 140, "Revo", 19, 700, COLORS[1], "end")
    seconds = axis_limit(max(float(row["covered_ms"]) for row in scan) / 1000, 5)
    for tick in range(6):
        x = 119 + tick * 120
        out.append(f'<path d="M{x} 155v233" stroke="#e0e4f2" stroke-width="1.5"/>')
        text(x, 414, f"{tick*seconds/5:g} s", 17, 500, anchor="middle")
    for i in range(6):
        y = 173 + i*39
        rows = [next(r for r in scan if r["app"] == app and int(r["pair"]) == i+1) for app in APPS]
        flag = "*" if any(r["collector_valid"] == "0" for r in rows) else ""
        text(60, y+6, f"{i+1}{flag}", 18, 600, INK)
        for a, row in enumerate(rows):
            start, end = [119 + float(row[col]) * .6 / seconds for col in ("first_ms", "covered_ms")]
            if not 119 <= start < end <= 719.001:
                raise ValueError("Scan outside chart range")
            out.append(f'<path d="M{start:.3f} {y}H{end:.3f}" stroke="{COLORS[a]}" stroke-width="11"/>')
            # Show an endpoint even when the true duration is less than a pixel.
            out.append(f'<circle cx="{end:.3f}" cy="{y}" r="3.5" fill="{COLORS[a]}"/>')
            text((888, 1024)[a], y+6, f"{float(row['span_ms']):,.1f} ms", 19, 600, COLORS[a], "end")
    if any(r["collector_valid"] == "0" for r in scan):
        text(35, 470, "* Both apps opened all entries. At least one missed the two-second quiet check after its final open.")
    else:
        text(35, 470, "Both apps opened all entries and passed the two-second quiet check in every pair.")
    out.append("</g></svg>")
    svg = "\n".join(out) + "\n"
    ElementTree.fromstring(svg)
    return svg


def series(rows, column, scale=1):
    return [[float(r[column])/scale for r in rows if r["app"] == app] for app in APPS]


def panels(desktop, scan, individual):
    specs = [
        ("Startup", "First responsive window", desktop, "launch_ms", 1, " ms", 0),
        ("CPU over 5 seconds", "Average share of total CPU capacity", desktop, "cpu_pct", 1, "%", 2),
        ("RAM at 5 seconds", "Main process working set", desktop, "working_set_bytes", 2**20, " MiB", 1),
        ("Private commit at 5 seconds", "Memory committed to this process",
         desktop, "private_bytes", 2**20, " MiB", 1),
        ("Installed-program scan", f"Launch to opening all {scan[0]['common']} registry entries",
         scan, "covered_ms", 1, " ms", 0),
        ("Scan interval", "First to last distinct registry entry opened", scan, "span_ms", 1, " ms", 1),
    ]
    for title, desc, rows, col, divisor, unit, precision in specs:
        data = series(rows, col, divisor)
        if any(len(app) != 6 or any(v <= 0 or not isfinite(v) for v in app) for app in data):
            raise ValueError(f"Check values for {title}")
        upper = axis_limit(max((max if individual else median)(app) for app in data))
        caption = desc + (f" ({unit.strip()})" if individual else "")
        yield title, caption, data, unit, precision, upper


if __name__ == "__main__":
    output = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE.parents[1]/"assets"
    desktop = resources(HERE/"raw.txt")
    scan = scans(HERE/"launch.txt")
    for name, individual in [("desktop", False), ("trials", True)]:
        svg = render(panels(desktop, scan, individual), individual)
        (output/f"{name}.svg").write_bytes(svg.encode("utf-8"))
    (output/"inventory.svg").write_bytes(timeline(scan).encode("utf-8"))
