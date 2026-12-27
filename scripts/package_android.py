"""Builds a game into a package that Android installs, signed with a key for tests.

    python3 scripts/package_android.py GAME --id com.example.game --out game.apk \\
        [--target aarch64-linux-android] [--debug] -- play scenes/arena.json --bindings bindings.json

GAME is a program of the workspace in `games/GAME`, whose folder goes in the package without its
code. What follows `--` is its command line, with each file as an argument of its own: `--sounds FILE`,
not `--sounds=FILE`. It runs on Linux x86-64 with `zip`, the Android SDK in `ANDROID_HOME` with platform
35 and build tools 35 or later, its NDK in `ANDROID_NDK_HOME`, a JDK, and `rustup target add` for the
target.
"""

import argparse
import json
import os
import shutil
import subprocess
import tempfile
import xml.sax.saxutils
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ABIS = {"aarch64-linux-android": "arm64-v8a", "x86_64-linux-android": "x86_64"}
# Android 9, the first with Vulkan 1.1. The manifest leaves out the devices without it.
OLDEST_API = 28
TARGET_API = 35
CODE = shutil.ignore_patterns("src", "tests", "Cargo.toml", "*.md")
# Android only replaces a game by one with the same key, so it is kept between builds.
TEST_KEY = ROOT / "target/android-test.keystore"
TEST_PASSWORD = "android"


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, cwd=ROOT, **options)


def build_library(game, target):
    """The program as a library: SDL's activity loads it and calls its `main`."""
    ndk = Path(os.environ["ANDROID_NDK_HOME"])
    tools = ndk / "toolchains/llvm/prebuilt/linux-x86_64/bin"
    name = target.replace("-", "_")
    clang = tools / f"{target}{OLDEST_API}-clang"
    environment = os.environ | {
        f"CC_{name}": str(clang),
        f"CXX_{name}": f"{clang}++",
        f"AR_{name}": str(tools / "llvm-ar"),
        f"CARGO_TARGET_{name.upper()}_LINKER": str(clang),
        f"CMAKE_TOOLCHAIN_FILE_{name}": str(ndk / "build/cmake/android.toolchain.cmake"),
    }
    # SDL has some C++, whose library Android does not provide. Some devices have pages of 16 KB.
    link = ["-shared", "-lc++_static", "-lc++abi", "-Wl,--no-undefined,-z,max-page-size=16384"]
    command = ["cargo", "rustc", "-p", game, "--bin", game, "--target", target]
    messages = ["--message-format=json-render-diagnostics"]
    built = run(*command, "--release", "--locked", *messages, "--",
                *(f"-Clink-arg={it}" for it in link), env=environment, stdout=subprocess.PIPE)
    programs = [json.loads(line).get("executable") for line in built.stdout.splitlines()]
    return Path([program for program in programs if program][-1])


def sdl_java():
    """SDL's own Java code, of the same version that is linked."""
    metadata = run("cargo", "metadata", "--format-version=1", "--locked", stdout=subprocess.PIPE)
    packages = json.loads(metadata.stdout)["packages"]
    manifest = next(Path(it["manifest_path"]) for it in packages if it["name"] == "sdl3-src")
    return manifest.parent / "SDL/android-project/app/src/main/java"


def package(options, library, folder):
    home = Path(os.environ["ANDROID_HOME"])
    tools = max((home / "build-tools").glob("[0-9]*.0.0"), key=lambda it: int(it.name.split(".")[0]))
    system = home / f"platforms/android-{TARGET_API}/android.jar"

    assets = folder / "assets/game"
    shutil.copytree(ROOT / "games" / options.game, assets, ignore=CODE)
    (assets / "arguments.txt").write_text("".join(f"{it}\n" for it in options.arguments))
    manifest = (ROOT / "android/AndroidManifest.xml").read_text()
    title = xml.sax.saxutils.escape(options.game, {'"': "&quot;"})
    (folder / "AndroidManifest.xml").write_text(manifest.replace("GAME_NAME", title))

    classes = folder / "classes"
    sources = [ROOT / "android/GameActivity.java", *sdl_java().rglob("*.java")]
    run("javac", "-nowarn", "--release", "11", "-cp", system, "-d", classes, *sources)
    dex = [tools / "d8", "--lib", system, "--min-api", OLDEST_API, "--output", folder]
    run(*dex, *classes.rglob("*.class"))

    unsigned = folder / "unsigned.apk"
    debug = ["--debug-mode"] if options.debug else []
    run(tools / "aapt2", "link", "-I", system, "--manifest", folder / "AndroidManifest.xml",
        "--rename-manifest-package", options.id, "--min-sdk-version", OLDEST_API,
        "--target-sdk-version", TARGET_API, "--version-code", options.version_code,
        "--version-name", options.version_code, "-A", folder / "assets", *debug, "-o", unsigned)
    libraries = folder / "lib" / ABIS[options.target]
    libraries.mkdir(parents=True)
    shutil.copy(library, libraries / "libmain.so")
    subprocess.run(["zip", "-qr", unsigned, "classes.dex", "lib"], check=True, cwd=folder)

    aligned = folder / "aligned.apk"
    run(tools / "zipalign", "-P", 16, 4, unsigned, aligned)
    if not TEST_KEY.exists():
        TEST_KEY.parent.mkdir(exist_ok=True)
        run("keytool", "-genkeypair", "-keystore", TEST_KEY, "-storepass", TEST_PASSWORD, "-alias",
            "test", "-keyalg", "RSA", "-validity", 10000, "-dname", "CN=test")
    run(tools / "apksigner", "sign", "--ks", TEST_KEY, "--ks-pass", f"pass:{TEST_PASSWORD}",
        "--out", options.out.resolve(), aligned)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    parser.add_argument("game")
    parser.add_argument("--id", required=True, help="unique identifier, such as com.example.game")
    parser.add_argument("--out", required=True, type=Path)
    parser.add_argument("--target", choices=ABIS, default="aarch64-linux-android")
    parser.add_argument("--version-code", type=int, default=1)
    parser.add_argument("--debug", action="store_true", help="let adb read the files of the game")
    parser.add_argument("arguments", nargs="+", help="command line of the game")
    options = parser.parse_args()
    library = build_library(options.game, options.target)
    with tempfile.TemporaryDirectory() as folder:
        package(options, library, Path(folder))
    print(options.out)


if __name__ == "__main__":
    main()
