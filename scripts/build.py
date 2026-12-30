"""Build signed per-architecture ZIPs for Winc and stage the native program."""
from pathlib import Path
import hashlib
import os
import platform
import shutil
import subprocess
from zipfile import ZipFile, ZIP_DEFLATED, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
PROGRAM = "audio-preview"
PLUGIN = ROOT / "plugins" / PROGRAM
BUILD = ROOT / "build"
ARCHS = {"macos-arm64": "arm64", "macos-x64": "x86_64"}


def run(*args):
    subprocess.run(args, check=True, cwd=ROOT)


def build():
    env = os.environ.copy()
    env["MACOSX_DEPLOYMENT_TARGET"] = "11.0"
    env["CARGO_TARGET_DIR"] = str(ROOT / "target")
    env["RUSTC"] = subprocess.check_output(
        ["rustup", "which", "--toolchain", "stable", "rustc"], text=True).strip()
    binaries = []
    for system, cpu in ARCHS.items():
        target = ("aarch64" if cpu == "arm64" else cpu) + "-apple-darwin"
        subprocess.run(["rustup", "run", "stable", "cargo", "build", "--locked",
                        "--release", "--target", target], cwd=ROOT, env=env, check=True)
        binary = BUILD / system / PROGRAM
        binary.parent.mkdir(exist_ok=True, parents=True)
        shutil.copy2(ROOT / "target" / target / "release" / PROGRAM, binary)
        run("codesign", "--sign", "-", "--force", "--timestamp=none", binary)
        run("codesign", "--verify", "--strict", binary)
        assert subprocess.check_output(["lipo", "-archs", binary], text=True).strip() == cpu
        output = BUILD / f"{PROGRAM}-{system}.zip"
        member = ZipInfo(PROGRAM)
        member.create_system = 3
        member.external_attr = 0o100755 << 16
        with ZipFile(output, "w") as z:
            z.writestr(member, binary.read_bytes(), compress_type=ZIP_DEFLATED, compresslevel=9)
        print(output.name, output.stat().st_size, hashlib.sha256(output.read_bytes()).hexdigest())
        binaries.append(binary)
        if cpu == platform.machine():
            dest = PLUGIN / ".winc-bin" / PROGRAM
            dest.parent.mkdir(exist_ok=True)
            shutil.copy2(binary, dest.with_suffix(".new"))
            os.replace(dest.with_suffix(".new"), dest)
    return binaries


if __name__ == "__main__":
    build()
