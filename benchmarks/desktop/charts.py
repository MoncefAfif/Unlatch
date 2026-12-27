"""Render the paired comparison and all observations from the validated logs."""
from html import escape
from statistics import median
from pathlib import Path
from xml.etree import ElementTree
import sys

from analyze import APPS, HERE, resources

INK = "#191c36"
MUTED = "#505872"
COLORS = ("#594ad5", "#108377")
FONT = "Segoe UI, Arial, sans-serif"


def render(panels, individual):
    title = "All six trials" if individual else "Unlatch vs Revo Free Portable"
    desc = ("Each pair has two points. Unlatch ran first in odd pairs and Revo ran first in even pairs."
            if individual else "Six warm launches per app in each test. Each pair of bars starts at zero.")
    width = 1080
    height = 740 if individual else 610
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
    for i, name in enumerate(("Unlatch 0.2.0", "Revo Free 2.7.5")):
        x = 679 + i*181
        mark(x, 48, i)
        label(x+17, 55, name, 20, 600)
    for j, (heading, caption, data, unit, decimals, limit) in enumerate(panels):
        x, y = 28 + j % 2 * 522, 110 + j // 2 * (287 if individual else 222)
        rect(x, y, 502, 267 if individual else 202, "#ffffff", 16)
        label(x+23, y+40, heading, 25, 700)
        label(x+23, y+69, caption, 18, 400, MUTED)
        if individual:
            left, span = x+59, 401
            for n in range(5):
                at = left + n * span/4
                rect(at, y+86, 1.4, 143, "#e4e7f2")
                label(at, y+251, f"{limit*n/4:g}", 16, 500, MUTED, "middle")
            for k in range(6):
                yy = y+99+23*k
                label(x+24, yy+6, str(k+1), 16, 500, MUTED)
                p, q = [left + app[k] / limit * span for app in data]
                rect(round(min(p, q), 2), yy-1, abs(q-p), 2, "#c1c6d8")
                for app, pos in enumerate((p, q)):
                    mark(pos, yy, app)
        else:
            values = list(map(median, data))
            for app, v in enumerate(values):
                yy = y+112+49*app
                label(x+23, yy+7, APPS[app], 19, 600)
                rect(x+112, yy-11, 239, 22, "#eceef7", 4)
                rect(x+112, yy-11, 239*v/max(values), 22, COLORS[app], 4)
                label(x+480, yy+7, f"{v:.{decimals}f}{unit}", 20, 700, INK, "end")
    rect(550, y, 502, 267 if individual else 202, "#ffffff", 16)
    label(573, y+40, "Installed-program refresh", 25, 700)
    label(573, y+82, "No comparable timing", 21, 600, MUTED)
    label(573, y+120, "F5 produced no registry opens in Revo", 19, 400, MUTED)
    label(573, y+148, "within the 15-second observation window.", 19, 400, MUTED)
    label(35, height-23, "Each row is one pair. Unlatch ran first in odd pairs, Revo first in even pairs."
          if individual else "Bars start at zero. Each metric has its own scale. Lower values mean less time, memory or CPU.",
          18, 400, MUTED)
    out.append("</g></svg>")
    svg = "\n".join(out) + "\n"
    ElementTree.fromstring(svg)
    return svg


def series(rows, column, scale=1):
    return [[float(r[column])/scale for r in rows if r["app"] == app] for app in APPS]


def panels(desktop, individual):
    specs = [
        ("Startup", "First responsive window", desktop, "launch_ms", 1, " ms", 0, 1400),
        ("RAM at 5 seconds", "Main process working set", desktop, "working_set_bytes", 2**20, " MiB", 1, 120),
        ("CPU over 5 seconds", "Average share of total CPU capacity", desktop, "cpu_pct", 1, "%", 2, 8),
    ]
    for title, desc, rows, col, divisor, unit, precision, upper in specs:
        data = series(rows, col, divisor)
        if any(len(app) != 6 or min(app) <= 0 or max(app) > upper for app in data):
            raise ValueError(f"Check values and scale for {title}")
        caption = desc + (f" ({unit.strip()})" if individual else "")
        yield title, caption, data, unit, precision, upper


if __name__ == "__main__":
    output = Path(sys.argv[1]) if len(sys.argv) > 1 else HERE.parents[1]/"assets"
    desktop = resources(HERE/"raw.txt")
    for name, individual in [("desktop", False), ("trials", True)]:
        svg = render(panels(desktop, individual), individual)
        (output/f"{name}.svg").write_bytes(svg.encode("utf-8"))
