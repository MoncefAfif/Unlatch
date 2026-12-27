"""Build the x64 Windows desktop benchmark from the two existing collectors.

Use an x64 MSVC Native Tools Command Prompt and Python 3.10+.
Pass the trusted release digest printed in the release notes, for example
    python build_combined.py <64-hex-character SHA-256>
This command compiles the runner only. It never starts either application.
"""

import argparse
from hashlib import sha256
from pathlib import Path
import re
import shutil
import subprocess
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
PIN = re.compile(r'verify\(exe\(false\),"[0-9a-f]{64}"\);')

# LaunchScan.cpp includes Measure.cpp with the entry point resource_benchmark.
# Keep the measurement functions, order, hash checks and log formats intact.
DRIVER = r"""
#ifndef _M_X64
#error Use an x64 MSVC Native Tools Command Prompt
#endif

int wmain(int argc, wchar_t** argv) {
    if (argc != 2 || (wcscmp(argv[1], L"pair") && wcscmp(argv[1], L"check"))) {
        fputs("Usage: Combined.exe check | pair\n", stderr);
        return 2;
    }
    // A single unprivileged resource check launches only Unlatch.
    // Ignore the post-sample F5 diagnostic, which can lack ETW permission.
    if (!wcscmp(argv[1], L"check")) return resource_benchmark(argc, argv);

    HANDLE token = nullptr;
    if (!OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &token)) return 3;
    Handle closeToken(token);
    TOKEN_ELEVATION elevation{};
    DWORD length = 0;
    if (!GetTokenInformation(token, TokenElevation, &elevation, sizeof elevation, &length)
            || !elevation.TokenIsElevated) {
        fputs("Paired measurements require an elevated terminal.\n", stderr);
        return 3;
    }

    // Each series warms both apps first and measures six alternating pairs.
    // The two original entry points create separate, uniquely named logs.
    int status = resource_benchmark(argc, argv);
    if (status != 0) return status;
    return launch_benchmark(argc, argv);
}
"""


def pin(filename, digest):
    source = (HERE / filename).read_text(encoding="utf-8")
    source, count = PIN.subn(f'verify(exe(false),"{digest}");', source)
    if count != 1:
        raise ValueError(f"Unexpected Unlatch verification in {filename}")
    return source


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sha256", help="Trusted SHA-256 for Unlatch.exe")
    args = parser.parse_args()
    digest = args.sha256.lower()
    if not re.fullmatch("[0-9a-f]{64}", digest):
        parser.error("Supply a 64-digit hexadecimal SHA-256 from a trusted source")
    if sha256((HERE / "Unlatch.exe").read_bytes()).hexdigest() != digest:
        parser.error("Unlatch.exe does not match the supplied digest")
    compiler = shutil.which("cl.exe")
    if not compiler:
        parser.error("Run in an x64 MSVC Native Tools Command Prompt")

    measure = pin("Measure.cpp", digest)
    launch = pin("LaunchScan.cpp", digest)
    if launch.count("int wmain(") != 1:
        raise ValueError("Unexpected LaunchScan.cpp entry point")
    launch = launch.replace("int wmain(", "int launch_benchmark(")
    with TemporaryDirectory(prefix="build-", dir=HERE) as temp:
        build = Path(temp)
        (build / "Measure.cpp").write_text(measure, encoding="utf-8")
        (build / "Combined.cpp").write_text(launch + "\n" + DRIVER, encoding="utf-8")
        subprocess.run(
            [compiler, "/nologo", "/std:c++17", "/EHsc", "/O2", "/MT", "/W4",
             "Combined.cpp", "/link", "/SUBSYSTEM:CONSOLE"],
            cwd=build, check=True,
        )
        (build / "Combined.exe").replace(HERE / "Combined.exe")
    print("Built Combined.exe with Unlatch SHA-256", digest)


if __name__ == "__main__":
    main()
