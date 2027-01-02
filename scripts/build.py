"""Build per-architecture ZIPs for Winc and stage the native program."""
from pathlib import Path
import hashlib
import json
import os
import platform
import shutil
import subprocess
from zipfile import ZipFile, ZIP_DEFLATED, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
PROGRAM = "audio-preview"
PLUGIN = ROOT / "plugins" / PROGRAM
VERSION = json.loads((PLUGIN / "plugin.json").read_bytes())["version"]
BUILD = ROOT / "build" / VERSION
ARCHS = {"macos-arm64": "arm64", "macos-x64": "x86_64",
         "windows-arm64": "arm64", "windows-x64": "x86_64"}


def run(*args):
    subprocess.run(args, check=True, cwd=ROOT)


def build():
    env = os.environ.copy()
    windows = os.name == "nt"
    if not windows:
        env["MACOSX_DEPLOYMENT_TARGET"] = "11.0"
    env["CARGO_TARGET_DIR"] = str(ROOT / "target" / VERSION)
    executable = PROGRAM + (".exe" if windows else "")
    host = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x86_64"
    env["RUSTC"] = subprocess.check_output(
        ["rustup", "which", "--toolchain", "stable", "rustc"], text=True).strip()
    binaries = []
    for system, cpu in ARCHS.items():
        if system.startswith("windows-") != windows:
            continue
        target = ("aarch64" if cpu == "arm64" else cpu) + (
            "-pc-windows-msvc" if windows else "-apple-darwin")
        subprocess.run(["rustup", "run", "stable", "cargo", "build", "--locked",
                        "--release", "--target", target], cwd=ROOT, env=env, check=True)
        binary = BUILD / system / executable
        binary.parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(Path(env["CARGO_TARGET_DIR"]) / target / "release" / executable, binary)
        if not windows:
            run("codesign", "--sign", "-", "--force", "--timestamp=none", binary)
            run("codesign", "--verify", "--strict", binary)
            assert subprocess.check_output(["lipo", "-archs", binary], text=True).strip() == cpu
        output = BUILD / f"{PROGRAM}-{system}.zip"
        member = ZipInfo(executable)
        member.create_system = 3
        member.external_attr = 0o100755 << 16
        with ZipFile(output, "w") as z:
            z.writestr(member, binary.read_bytes(), compress_type=ZIP_DEFLATED, compresslevel=9)
        print(output.name, output.stat().st_size, hashlib.sha256(output.read_bytes()).hexdigest())
        binaries.append(binary)
        if cpu == host:
            dest = PLUGIN / ".winc-bin" / executable
            dest.parent.mkdir(exist_ok=True)
            shutil.copy2(binary, dest.with_suffix(".new"))
            os.replace(dest.with_suffix(".new"), dest)
    return binaries


if __name__ == "__main__":
    build()
