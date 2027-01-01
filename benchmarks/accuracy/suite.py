r"""Windows x64, standard account. Use the same profile throughout.

python -B suite.py create
python -B suite.py verify
python -B suite.py score C:\Test\Unlatch.exe
python -B suite.py cleanup

Leave every item unchecked when comparing another scanner. Use a verified
Unlatch release. This fixture does not install, uninstall or register apps.
Only fixed synthetic names and counts are printed. No force-cleanup option.
"""
import argparse
from contextlib import ExitStack, contextmanager
import csv
import ctypes as ct
from ctypes import wintypes as wt
import json
import os
from pathlib import Path
import re
import secrets
import stat
import subprocess
import sys
import winreg as reg

NAMES = tuple(f"ZefiraCanvas120{i:02d}" for i in range(1, 31))
LEAVES = tuple(leaf for name in NAMES for leaf in (name, name + "Plus"))
PREFIX = "Unlatch-accuracy-120"
FILE = "fixture.txt"
FIELDS = ("name", "mode", "target_folders", "target_keys", "decoy_folders",
          "decoy_keys", "unexpected", "duplicates", "skipped", "warnings", "incomplete")

kernel = ct.WinDLL("kernel32", use_last_error=True)
advapi = ct.WinDLL("advapi32")
shell = ct.WinDLL("shell32")
create = advapi.RegCreateKeyExW
create.argtypes = (wt.HKEY, wt.LPCWSTR, wt.DWORD, wt.LPWSTR, wt.DWORD, wt.DWORD,
                   ct.c_void_p, ct.POINTER(wt.HKEY), ct.POINTER(wt.DWORD))
create.restype = wt.LONG
open_key = advapi.RegOpenKeyExW
open_key.argtypes = (wt.HKEY, wt.LPCWSTR, wt.DWORD, wt.DWORD, ct.POINTER(wt.HKEY))
open_key.restype = wt.LONG
kernel.CreateFileW.argtypes = (wt.LPCWSTR, wt.DWORD, wt.DWORD, ct.c_void_p,
                               wt.DWORD, wt.DWORD, wt.HANDLE)
kernel.CreateFileW.restype = wt.HANDLE
kernel.CloseHandle.argtypes = (wt.HANDLE,)
kernel.GetDriveTypeW.argtypes = (wt.LPCWSTR,)
kernel.FindFirstStreamW.argtypes = (wt.LPCWSTR, wt.DWORD, ct.c_void_p, wt.DWORD)
kernel.FindFirstStreamW.restype = wt.HANDLE
kernel.FindNextStreamW.argtypes = (wt.HANDLE, ct.c_void_p)
kernel.FindClose.argtypes = (wt.HANDLE,)
INVALID = ct.c_void_p(-1).value


def require(ok):
    if not ok:
        raise ValueError("Fixture integrity check failed")


def known(folder):
    out = ct.create_unicode_buffer(260)
    require(shell.SHGetFolderPathW(None, folder | 0x4000, None, 0, out) == 0)
    return Path(out.value)


def roots():
    require(ct.sizeof(ct.c_void_p) == 8)
    profile = known(40)
    require(re.fullmatch(r"[A-Za-z]:\\", profile.anchor))
    require(kernel.GetDriveTypeW(profile.anchor) == 3)
    result = (known(28), known(26))
    require(result == (profile / "AppData" / "Local", profile / "AppData" / "Roaming"))
    return result


def ordinary(path, directory):
    info = path.lstat()
    require(not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT)
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 160)
        require(not info.st_file_attributes & 7)


@contextmanager
def pinned(path):
    # Open the directory itself, deny rename/deletion while checking its children.
    # FILE_READ_ATTRIBUTES, share read/write, OPEN_EXISTING, backup + open reparse.
    handle = kernel.CreateFileW(str(path), 0x80, 3, None, 3, 0x02200000, None)
    if handle == INVALID:
        raise ct.WinError(ct.get_last_error())
    try:
        ordinary(path, True)
        yield
    finally:
        kernel.CloseHandle(handle)


class Stream(ct.Structure):
    _fields_ = [("size", ct.c_longlong), ("name", wt.WCHAR * 296)]


def plain_streams(path, directory=False):
    data = Stream()
    handle = kernel.FindFirstStreamW(str(path), 0, ct.byref(data), 0)
    if handle == INVALID:
        # ERROR_HANDLE_EOF is expected for an ordinary directory.
        require(directory and ct.get_last_error() == 38)
        return
    try:
        require(not directory and data.name == "::$DATA")
        require(not kernel.FindNextStreamW(handle, ct.byref(data)) and ct.get_last_error() == 38)
    finally:
        kernel.FindClose(handle)


def read(path):
    ordinary(path, False)
    plain_streams(path)
    with path.open("rb") as stream:
        return stream.read(161).decode("ascii")


def write(path, value):
    with path.open("xb") as stream:
        stream.write(value.encode("ascii"))
        stream.flush()
        os.fsync(stream.fileno())


def check_dir(folder, marker, remove=False):
    with pinned(folder):
        plain_streams(folder, directory=True)
        require(os.listdir(folder) == [FILE])
        require(read(folder / FILE) == marker)
        if remove:
            (folder / FILE).unlink()
    if remove:
        folder.rmdir()  # Only this now-empty, verified fixture directory.


def new_key(parent, leaf, marker):
    handle, disposition = wt.HKEY(), wt.DWORD()
    err = create(int(parent), leaf, 0, None, 0, reg.KEY_READ | reg.KEY_SET_VALUE,
                 None, ct.byref(handle), ct.byref(disposition))
    if err:
        raise ct.WinError(err)
    try:
        require(disposition.value == 1)  # REG_CREATED_NEW_KEY
        reg.SetValueEx(handle.value, "Fixture", 0, reg.REG_SZ, marker)
    finally:
        reg.CloseKey(handle.value)


def check_key(parent, leaf, marker, remove=False):
    handle = wt.HKEY()
    # REG_OPTION_OPEN_LINK: validate the key itself, never a link destination.
    err = open_key(int(parent), leaf, 8, reg.KEY_READ, ct.byref(handle))
    if err:
        raise ct.WinError(err)
    try:
        require(reg.QueryInfoKey(handle.value)[:2] == (0, 1))
        require(reg.EnumValue(handle.value, 0) == ("Fixture", marker, reg.REG_SZ))
        if remove:
            reg.DeleteKey(parent, leaf)
    finally:
        reg.CloseKey(handle.value)


def absent(branch, areas, state):
    existing = {reg.EnumKey(branch, i).casefold() for i in range(reg.QueryInfoKey(branch)[0])}
    require(not any(leaf.casefold() in existing for leaf in LEAVES))
    for path in [state] + [root / leaf for root in areas for leaf in LEAVES]:
        try:
            path.lstat()
        except FileNotFoundError:
            continue
        raise FileExistsError("Reserved location occupied")


def records(areas, nonce):
    for leaf in LEAVES:
        for area, root in zip(("local", "roaming"), areas):
            yield root / leaf, f"{nonce}/{area}/{leaf}"
        yield leaf, f"{nonce}/registry/{leaf}"


def check(branch, record, remove=False):
    item, marker = record
    if isinstance(item, Path):
        check_dir(item, marker, remove)
    else:
        check_key(branch, item, marker, remove)


def stage(branch, areas, state):
    absent(branch, areas, state)
    nonce = PREFIX + "/" + secrets.token_hex(24)
    write(state, nonce)
    owned = []
    try:
        for item, marker in records(areas, nonce):
            if isinstance(item, Path):
                item.mkdir()
                with pinned(item):
                    write(item / FILE, marker)
            else:
                new_key(branch, item, marker)
            owned.append((item, marker))
        verify(branch, areas, state)
    except BaseException:
        # Never remove an incomplete record lacking its ownership marker.
        require(read(state) == nonce)
        for entry in reversed(owned):
            check(branch, entry, remove=True)
        # Leave the nonce for manual review if a partial item still exists.
        if len(owned) == len(LEAVES) * 3:
            state.unlink()
        raise


def verify(branch, areas, state):
    nonce = read(state)
    require(re.fullmatch(PREFIX + r"/[0-9a-f]{48}", nonce))
    for entry in records(areas, nonce):
        check(branch, entry)
    return nonce


def cleanup(branch, areas, state):
    nonce = verify(branch, areas, state)  # Preflight the entire set first.
    for entry in records(areas, nonce):
        check(branch, entry, remove=True)
    require(read(state) == nonce)
    state.unlink()
    absent(branch, areas, state)


def score_row(areas, name, mode, data):
    if mode == "deep-scan":
        rows = data["rows"]
        paths = [row["path"] for row in rows]
        skipped = data["skipped"]
        warnings = 0
        incomplete = data["incomplete"] or skipped or any(row["incomplete"] for row in rows)
    else:
        paths = data["folders"] + data["registry"] + [row["path"] for row in data["caches"]]
        warnings = len(data["warnings"])
        skipped = 0
        incomplete = warnings or data["review_only"] is not None
    found = {path.casefold() for path in paths}
    expected = set()
    counts = []
    for leaf in (name, name + "Plus"):
        folders = {str(root / leaf).casefold() for root in areas}
        keys = {("HKCU\\Software\\" + leaf).casefold()}
        expected.update(folders | keys)
        counts.extend([len(found & folders), len(found & keys)])
    return (name, mode, *counts, len(found - expected), len(paths) - len(found),
            skipped, warnings, int(bool(incomplete)))


def score(branch, areas, state, executable):
    exe = executable.resolve(strict=True)
    require(exe.is_file() and exe.suffix.lower() == ".exe")
    nonce = verify(branch, areas, state)
    rows = []
    for name in NAMES:
        for mode in ("scan", "deep-scan"):
            result = subprocess.run([str(exe), "--" + mode, name], capture_output=True,
                                    timeout=60, check=True, creationflags=subprocess.CREATE_NO_WINDOW)
            require(not result.stderr.strip())
            rows.append(score_row(areas, name, mode, json.loads(result.stdout)))
    require(verify(branch, areas, state) == nonce)
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(FIELDS)
    writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("create", "verify", "score", "cleanup"))
    parser.add_argument("exe", nargs="?", type=Path)
    args = parser.parse_args()
    if (args.action == "score") != (args.exe is not None):
        parser.error("Provide the verified executable only with score.")
    areas = roots()
    state = areas[0] / (PREFIX + ".marker")
    with ExitStack() as stack:
        for area in areas:
            for folder in [*reversed(area.parents), area]:
                stack.enter_context(pinned(folder))
        access = reg.KEY_READ
        if args.action in ("create", "cleanup"):
            access |= reg.KEY_CREATE_SUB_KEY
        branch = stack.enter_context(reg.OpenKey(reg.HKEY_CURRENT_USER, "Software", 0, access))
        if args.action == "score":
            score(branch, areas, state, args.exe)
            return
        {"create": stage, "verify": verify, "cleanup": cleanup}[args.action](branch, areas, state)
        print(f"{args.action} OK (30 names, 120 folders, 60 HKCU keys)")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        sys.exit(f"{type(error).__name__}: check the fixture, executable and Windows profile. "
                 "Inspect any partial changes manually.")
