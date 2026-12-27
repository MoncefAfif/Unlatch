"""Convert Unlatch's opt-in benchmark stdout into a CSV with no app names."""
import csv
import re
import sys

rows = {}
for line in sys.stdin:
    match = re.search(r"UNLATCH_BENCH,([a-z_]+),(\d+),(\d+)", line)
    if match:
        task, index, us = match.groups()
        key = (task, int(index))
        if key in rows:
            raise ValueError("duplicate sample")
        rows[key] = int(us)

tasks = ["filter", "inventory", "folder_move", "folder_purge", "registry_remove", "registry_restore"]
if set(rows) != {(task, n) for task in tasks for n in range(31)}:
    raise ValueError("expected 31 samples for each of six operations")

writer = csv.writer(sys.stdout, lineterminator="\n")
writer.writerow(["run"] + [task + "_us" for task in tasks])
for n in range(31):
    writer.writerow([n + 1] + [rows[task, n] for task in tasks])
