#!/usr/bin/env python3
"""Gets a newer software graphics driver of Windows for the tests: `python3 scripts/windows_driver.py`.

With the longest shaders, those of fog with the light computed before the game, the one that Windows Server
2025 brings sometimes never ends or ends the program. Microsoft gives newer ones, without that fault, as a
package. But with the newer one, other tests lose the device, so `test_together.py` uses it only for the
programs in `PROGRAMS`. Windows only takes it from the folder of a program in its developer mode, which this
turns on, so it is for the computers of CI and needs an administrator."""

import hashlib
import io
import os
import subprocess
import urllib.request
import zipfile
from pathlib import Path

from phones import ROOT

VERSION = "1.0.23"
SHA256 = "700769c2beeea43561f0a0e4337532fbd712be37db8a005ab72f17823f34f3f5"
URL = ("https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.warp/"
       f"{VERSION}/microsoft.direct3d.warp.{VERSION}.nupkg")
NAME = "d3d10warp.dll"
DRIVER = ROOT / "target/windows-driver" / NAME
PROGRAMS = {"prepared"}
DEVELOPER_MODE = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock"


def driver_in(package):
    """The driver for x86-64 of a package, which has to be the known one."""
    found = hashlib.sha256(package).hexdigest()
    if found != SHA256:
        raise SystemExit(f"{URL} is not the known package: its SHA-256 is {found}")
    with zipfile.ZipFile(io.BytesIO(package)) as files:
        return files.read(f"build/native/bin/x64/{NAME}")


def beside(program, driver=DRIVER):
    """The program to run: for those that need the driver, if it is here, the same one in the folder of the
    driver, where Windows looks first."""
    program = Path(program)
    if program.stem.rsplit("-", 1)[0] not in PROGRAMS or not driver.exists():
        return program
    there = driver.parent / program.name
    there.unlink(missing_ok=True)
    os.link(program, there)
    return there


def main():
    with urllib.request.urlopen(URL, timeout=60) as answer:
        driver = driver_in(answer.read())
    DRIVER.parent.mkdir(parents=True, exist_ok=True)
    DRIVER.write_bytes(driver)
    subprocess.run(["reg", "add", DEVELOPER_MODE, "/f", "/t", "REG_DWORD",
                    "/v", "AllowDevelopmentWithoutDevLicense", "/d", "1"], check=True)
    print(f"Software driver of Windows {VERSION} in {DRIVER}")


if __name__ == "__main__":
    main()
