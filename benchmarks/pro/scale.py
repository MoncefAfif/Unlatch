"""Windows only. Stage 500 inert HKCU listings, wait for paired run, then undo.

Run from a standard account with a verified --exe. The only argument passed
to Unlatch is --list. The paired collector runs separately. Nothing in the
test keys is executable. Only counts are written to stdout.
"""
import argparse
import ctypes
from ctypes import wintypes
from contextlib import contextmanager
import json
from pathlib import Path
import subprocess
import uuid
import winreg as reg

BRANCH = r"Software\Microsoft\Windows\CurrentVersion\Uninstall"
COUNT = 500
create = ctypes.WinDLL("advapi32").RegCreateKeyExW
create.argtypes = (wintypes.HKEY, wintypes.LPCWSTR, wintypes.DWORD, wintypes.LPWSTR,
                   wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                   ctypes.POINTER(wintypes.HKEY), ctypes.POINTER(wintypes.DWORD))
create.restype = wintypes.LONG


def exclusive(parent, name):
    key, disposition = wintypes.HKEY(), wintypes.DWORD()
    err = create(int(parent), name, 0, None, 1, reg.KEY_READ | reg.KEY_SET_VALUE,
                 None, ctypes.byref(key), ctypes.byref(disposition))
    if err:
        raise ctypes.WinError(err)
    if disposition.value != 1:
        reg.CloseKey(key.value)
        raise FileExistsError("Refusing to reuse a registry key")
    return key.value


@contextmanager
def fixtures(branch, entries):
    """Delete no subtrees. If a key changed, stop short of deleting it."""
    owned = []
    try:
        for leaf, fields in entries:
            key = exclusive(branch, leaf)
            actual = {}
            owned.append((leaf, actual))
            try:
                for field, value in fields.items():
                    reg.SetValueEx(key, field, 0, reg.REG_SZ, value)
                    actual[field] = (value, reg.REG_SZ)
            finally:
                reg.CloseKey(key)
        yield
    finally:
        changed = 0
        for leaf, expected in reversed(owned):
            try:
                with reg.OpenKey(branch, leaf) as k:
                    subkeys, n, _ = reg.QueryInfoKey(k)
                    if subkeys or n != len(expected) or any(
                            reg.QueryValueEx(k, f) != val for f, val in expected.items()):
                        raise ValueError("Fixture changed")
                    reg.DeleteKey(branch, leaf)
            except (ValueError, OSError):
                changed += 1
        if changed:
            raise RuntimeError(f"Review {changed} changed test keys")
        print("Removed", len(owned), "owned registry entries", flush=True)


def inventory(exe):
    run = subprocess.run([exe, "--list"], capture_output=True, timeout=60, check=True)
    return [p["name"] for p in json.loads(run.stdout)]


@contextmanager
def staged(exe):
    exe = exe.resolve(strict=True)
    before = inventory(exe)
    tag = "ULScale" + uuid.uuid4().hex
    entries = [(f"{tag}-{i:03}", {
        "DisplayName": f"Unlatch inventory fixture {i:03} {tag}",
        "DisplayVersion": f"1.{i}.0",
        "Publisher": "Unlatch test fixture",
        "UninstallString": f'"C:\\{tag}\\absent-{i:03}.exe"',
    }) for i in range(COUNT)]
    expected = {d["DisplayName"] for _, d in entries}
    with reg.OpenKey(reg.HKEY_CURRENT_USER, BRANCH, 0, reg.KEY_READ | reg.KEY_WRITE) as branch:
        with fixtures(branch, entries):
            after = inventory(exe)
            if len(after) != len(before) + COUNT or not expected.issubset(after):
                raise RuntimeError("Unexpected inventory coverage")
            print(f"Verified inventory: {len(before)} + {COUNT} = {len(after)}", flush=True)
            yield len(after)
        names = inventory(exe)
        if expected.intersection(names) or any(
                reg.EnumKey(branch, j).startswith(tag) for j in range(reg.QueryInfoKey(branch)[0])):
            raise RuntimeError("A test key remains")
        print("Verified removal. Visible apps:", len(names))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    with staged(parser.parse_args().exe):
        input("Run collector now. Press Enter after it exits.\n")
