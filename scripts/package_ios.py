"""Builds a game into an application for iPhone and iPad.

    python3 scripts/package_ios.py GAME --id com.example.game --out Game.app \\
        [--target aarch64-apple-ios] [--every-command] -- play scenes/arena.json --bindings bindings.json

GAME is a program of the workspace in `games/GAME`, whose folder goes in the package without what
only serves to make it (`published.py`). What follows `--` is its command line, with paths that start in that folder. It runs on a Mac
with Xcode, CMake and `rustup target add` for the target. The signature names nobody: it is enough for
a simulated iPhone, and a real one needs that of an Apple account.
"""

import argparse
import os
import plistlib
import shutil
import subprocess
import sys
from pathlib import Path

from phones import ROOT, built_program, copy_game, run, source_of

SDKS = {"aarch64-apple-ios": "iphoneos", "aarch64-apple-ios-sim": "iphonesimulator"}
CLANG_LIBRARIES = {
    "aarch64-apple-ios": "libclang_rt.ios.a",
    "aarch64-apple-ios-sim": "libclang_rt.iossim.a",
}
PLATFORMS = {"iphoneos": "iPhoneOS", "iphonesimulator": "iPhoneSimulator"}
OLDEST_IOS = "15.0"
PROBE_ALLOWED = "!is_virtual && !tier1_mac"
IPHONE, IPAD = 1, 2


def build_program(game, target, for_players):
    name = target.replace("-", "_")
    environment = os.environ | {
        "FORJA_IOS_SDK": SDKS[target],
        "IPHONEOS_DEPLOYMENT_TARGET": OLDEST_IOS,
        f"CMAKE_TOOLCHAIN_FILE_{name}": str(ROOT / "ios/toolchain.cmake"),
    }
    # Rust leaves out the library of clang that says which iOS is running, and SDL asks it.
    resources = run("xcrun", "clang", "--print-resource-dir", stdout=subprocess.PIPE, text=True).stdout
    library = Path(resources.strip(), "lib/darwin", CLANG_LIBRARIES[target])
    if SDKS[target] == "iphoneos":
        return built_program(game, target, [library], environment, for_players=for_players)
    return built_program(game, target, [library], environment, for_simulator(), for_players)


def for_simulator():
    """wgpu 31.0.1 asks a simulated iPhone for something that ends the program (E93), so there it is
    built from a copy that does not, with its own list of versions."""
    source = source_of("wgpu-hal")
    folder = ROOT / "target/for-simulator"
    graphics = folder / source.name
    # Always whole, because the cache of CI brings `target` back without some files. Every file keeps its
    # date, so Cargo does not compile the copy again for the next game.
    shutil.copytree(source, graphics, dirs_exist_ok=True)
    adapter = "src/metal/adapter.rs"
    code = (source / adapter).read_text()
    if code.count(PROBE_ALLOWED) != 1:
        sys.exit("wgpu-hal changed: if it no longer needs `for_simulator`, remove it, and E93")
    (graphics / adapter).write_text(code.replace(PROBE_ALLOWED, PROBE_ALLOWED + ' && !cfg!(target_abi = "sim")'))
    shutil.copystat(source / adapter, graphics / adapter)
    shutil.copy(ROOT / "Cargo.lock", folder)
    settings = {"patch.crates-io.wgpu-hal.path": graphics, "resolver.lockfile-path": folder / "Cargo.lock"}
    return [part for name, value in settings.items() for part in ("--config", f'{name}="{value}"')]


def description(options):
    """What iOS reads before it starts the game."""
    sides = ["Portrait", "PortraitUpsideDown", "LandscapeLeft", "LandscapeRight"]
    return {
        "CFBundleDisplayName": options.game,
        "CFBundleExecutable": options.game,
        "CFBundleIdentifier": options.id,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": options.game,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": options.version,
        "CFBundleSupportedPlatforms": [PLATFORMS[SDKS[options.target]]],
        "CFBundleVersion": options.version,
        "LSRequiresIPhoneOS": True,
        "MinimumOSVersion": OLDEST_IOS,
        # For the mouse of an iPad.
        "UIApplicationSupportsIndirectInputEvents": True,
        "UIDeviceFamily": [IPHONE, IPAD],
        # Without it iOS shows the game small, as if it were made for an old iPhone.
        "UILaunchScreen": {},
        "UIRequiredDeviceCapabilities": ["arm64", "metal"],
        "UISupportedInterfaceOrientations": [f"UIInterfaceOrientation{side}" for side in sides],
        # Without it an iPhone never draws more than 60 pictures per second.
        "CADisableMinimumFrameDurationOnPhone": True,
    }


def package(options, program):
    shutil.rmtree(options.out, ignore_errors=True)
    copy_game(options.game, options.arguments, options.out)
    shutil.copy(program, options.out / options.game)
    (options.out / "Info.plist").write_bytes(plistlib.dumps(description(options)))
    run("codesign", "--force", "--sign", "-", options.out.resolve())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("game")
    parser.add_argument("--id", required=True, help="unique identifier, such as com.example.game")
    parser.add_argument("--out", required=True, type=Path, help="a folder; what was in it is lost")
    parser.add_argument("--target", choices=SDKS, default="aarch64-apple-ios")
    parser.add_argument("--version", default="1")
    parser.add_argument("--every-command", action="store_true",
                        help="keep the commands that only serve to make a game, such as `capture`")
    parser.add_argument("arguments", nargs="+", help="command line of the game")
    options = parser.parse_args()
    if options.out.suffix != ".app":
        parser.error("--out must end in .app")
    package(options, build_program(options.game, options.target, not options.every_command))
    print(options.out)


if __name__ == "__main__":
    main()
