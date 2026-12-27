"""Build the two README charts from checked-in data using Python 3."""
import csv
from html import escape
from math import ceil
from pathlib import Path
from statistics import median

root = Path(__file__).resolve().parent
out = root.parent / "assets"


def data(filename):
    with (root / filename).open(encoding="utf-8-sig", newline="") as stream:
        return list(csv.DictReader(stream))


def rect(x, y, w, h, color, r=0):
    return f'<rect x="{x}" y="{y}" width="{w:.2f}" height="{h}" rx="{r}" fill="{color}"/>'


def label(x, y, msg, size, color, weight=400, align="start"):
    return (f'<text x="{x}" y="{y}" text-anchor="{align}" fill="{color}" '
            f'font-size="{size}" font-weight="{weight}">{escape(str(msg))}</text>')


def save(name, h, title, desc, marks):
    svg = ['<svg xmlns="http://www.w3.org/2000/svg" width="1040" '
           f'height="{h}" viewBox="0 0 1040 {h}" role="img">',
           f'<title>{escape(title)}</title>', f'<desc>{escape(desc)}</desc>',
           '<g font-family="Segoe UI, Arial, sans-serif">', *marks, '</g>', '</svg>']
    (out / name).write_bytes(("\n".join(svg) + "\n").encode("utf-8"))


def sizes():
    packages = data("packages.csv")
    ink, subtle = "#202746", "#515d7a"
    palette = {"Unlatch": "#008040", "Revo Free Portable": "#d91e32"}
    colors = [palette[p["product"]] for p in packages]
    title = "Portable package sizes"
    marks = [rect(1, 1, 1038, 416, "#f4f5fc", 18),
             label(36, 54, title, 29, ink, 700),
             label(36, 86, "Windows  ·  MiB  ·  Smaller bars mean fewer bytes", 17, subtle)]
    for i, x in enumerate([576, 764]):
        p = packages[i]
        marks.extend([rect(x, 42, 14, 14, colors[i], 4),
                      label(x + 23, 55, p["product"] + " " + p["version"], 17, ink, 600)])
    left, scale = 291, 12.7
    for tick in range(0, 51, 10):
        x = left + scale * tick
        marks += [rect(x, 130, 1, 221, "#d6daeb"), label(x, 121, tick, 14, subtle, 400, "middle")]
    desc = []
    for row, (field, name) in enumerate([
        ("download_bytes", "Download"),
        ("unpacked_bytes", "Unpacked files"),
        ("x64_main_exe_bytes", "Main x64 executable"),
    ]):
        y = 141 + 76 * row
        marks.append(label(36, y + 30, name, 19, ink, 600))
        for i, package in enumerate(packages):
            mib = int(package[field]) / 2**20
            py = y + 26 * i
            marks += [rect(left, py, mib * scale, 19, colors[i], 5),
                      label(round(left + mib * scale) + 11, py + 16, f"{mib:.2f}", 16, ink, 600)]
            desc.append(f"{name} for {package['product']} is {mib:.2f} MiB.")
    marks += [rect(36, 365, 968, 1, "#d6daeb"),
              label(36, 395, "Revo bundles x86 and x64 builds, helpers and resources in a ZIP. Unlatch ships one x64 executable.", 17, subtle)]
    save("sizes.svg", 418, title, " ".join(desc), marks)


def timings():
    samples = data("windows-x64.csv")
    assert len(samples) == 31
    title = "Unlatch operation times"
    ink, muted, accent, point = "#ffffff", "#bec9e2", "#a79aff", "#80ebcd"
    marks = [rect(0, 0, 1040, 470, "#191e37", 18),
             label(34, 51, title, 29, ink, 700),
             label(34, 84, "Windows x64  ·  31 runs per operation  ·  Milliseconds", 17, muted),
             label(880, 119, "Median", 16, accent, 600, "end"),
             label(1002, 119, "95th pct.", 16, point, 600, "end")]
    max_p95 = max(sorted(int(r[field]) for r in samples)[29] / 1000
                  for field in samples[0] if field.endswith("_us"))
    step = max(5, ceil(max_p95 / 20) * 5)
    limit = 4 * step
    left, scale = 325, 450 / limit
    for tick in range(0, limit + 1, step):
        x = left + scale * tick
        marks += [rect(x, 131, 1, 261, "#39415f"),
                  label(x, 119, tick, 14, muted, 400, "middle")]
    desc = []
    for row, (field, name) in enumerate([
        ("filter", "Filter 10,000 entries"),
        ("inventory", "List 135 installed apps"),
        ("folder_move", "Quarantine a folder"),
        ("folder_purge", "Delete a quarantine copy"),
        ("registry_remove", "Back up and remove a key"),
        ("registry_restore", "Restore a key"),
    ]):
        values = sorted(int(r[field + "_us"]) for r in samples)
        mid = median(values) / 1000
        p95 = values[ceil(.95 * len(values)) - 1] / 1000
        assert 0 <= mid <= p95 <= limit
        y = 151 + 44 * row
        marks += [label(34, y + 6, name, 18, ink, 500),
                  rect(left, y - 1, scale * p95, 2, "#6f7da7"),
                  rect(left, y - 7, scale * mid, 14, accent, 5),
                  f'<circle cx="{left + scale * p95:.2f}" cy="{y}" r="6" fill="{point}" stroke="#191e37" stroke-width="2"/>',
                  label(880, y + 6, f"{mid:.3f}", 17, accent, 600, "end"),
                  label(1002, y + 6, f"{p95:.3f}", 17, point, 600, "end")]
        desc.append(f"{name} took {mid:.3f} ms at the median and {p95:.3f} ms at p95.")
    marks += [rect(34, 405, 969, 1, "#39415f"),
              label(34, 441, "Folders contain 32 files totaling 1 MiB. Registry tests use three keys and four values. UI time is excluded.", 17, muted)]
    save("timings.svg", 470, title, " ".join(desc), marks)


if __name__ == "__main__":
    sizes()
    timings()
