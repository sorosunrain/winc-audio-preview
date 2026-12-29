"""Build the two Winc release archives and stage the native executable for local tests."""
import hashlib
import os
from pathlib import Path
import platform
import shutil
import subprocess
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
PLUGIN = ROOT / "plugins/audio-preview"
BUILD = ROOT / "build"
PROGRAM = "audio-preview"
ARCHS = {"macos-arm64": "arm64", "macos-x64": "x86_64"}


def build(target, arch, sdk):
    binary = BUILD / target / PROGRAM
    binary.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["xcrun", "swiftc", "-swift-version", "5", "-O", "-sdk", sdk,
                    "-target", f"{arch}-apple-macosx11.0", str(PLUGIN / "main.swift"),
                    "-o", str(binary)], check=True)
    subprocess.run(["codesign", "--force", "--sign", "-", "--timestamp=none", str(binary)], check=True)
    subprocess.run(["codesign", "--verify", "--strict", str(binary)], check=True)
    if subprocess.check_output(["lipo", "-archs", str(binary)], text=True).strip() != arch:
        raise RuntimeError(f"Unexpected architecture for {target}")
    archive = BUILD / f"{PROGRAM}-{target}.zip"
    with ZipFile(archive, "w") as package:
        member = ZipInfo(PROGRAM)
        member.create_system = 3
        member.external_attr = 0o100755 << 16
        package.writestr(member, binary.read_bytes(), compress_type=ZIP_DEFLATED, compresslevel=9)
    with ZipFile(archive) as package:
        if package.namelist() != [PROGRAM] or package.read(PROGRAM) != binary.read_bytes():
            raise RuntimeError(f"Invalid archive for {target}")
    print(archive.name, archive.stat().st_size, hashlib.sha256(archive.read_bytes()).hexdigest())
    if arch == platform.machine():
        local = PLUGIN / ".winc-bin" / PROGRAM
        local.parent.mkdir(exist_ok=True)
        staging = local.with_suffix(".new")
        shutil.copy2(binary, staging)
        os.replace(staging, local)


if __name__ == "__main__":
    sdk = subprocess.check_output(["xcrun", "--sdk", "macosx", "--show-sdk-path"], text=True).strip()
    for system, cpu in ARCHS.items():
        build(system, cpu, sdk)
