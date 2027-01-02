"""Record the verified release artifacts in the Winc manifest."""
import argparse
import hashlib
import json
import re
import subprocess
import tempfile
from pathlib import Path
from zipfile import ZipFile

from build import ARCHS, PLUGIN, PROGRAM


def inspect(path, arch):
    windows = "-windows-" in path.name
    executable = PROGRAM + (".exe" if windows else "")
    with ZipFile(path) as archive:
        if archive.namelist() != [executable]:
            raise ValueError(f"{path} must contain only {executable} at the archive root")
        info = archive.getinfo(executable)
        if info.external_attr >> 16 != 0o100755 or not 0 < info.file_size <= 64 << 20:
            raise ValueError(f"Incorrect executable permissions or size in {path}")
        if windows:
            image = archive.read(executable)
            offset = int.from_bytes(image[60:64], "little")
            machine = {"arm64": b"\x64\xaa", "x86_64": b"\x64\x86"}[arch]
            if image[:2] != b"MZ" or image[offset:offset+6] != b"PE\0\0" + machine:
                raise ValueError(f"Unexpected PE architecture in {path}")
        else:
            with tempfile.TemporaryDirectory() as tmp:
                binary = Path(tmp) / PROGRAM
                binary.write_bytes(archive.read(PROGRAM))
                if subprocess.check_output(["lipo", "-archs", binary], text=True).strip() != arch:
                    raise ValueError(f"Unexpected architecture in {path}")
                subprocess.run(["codesign", "--verify", "--strict", binary], check=True)
    data = path.read_bytes()
    return {"sha256": hashlib.sha256(data).hexdigest(), "size": len(data)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("repository", help="Exact owner/repo on GitHub")
    parser.add_argument("artifacts", type=Path, help="Directory of ZIPs downloaded from Actions")
    args = parser.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9-]+/[A-Za-z0-9._-]+", args.repository):
        parser.error("Expected owner/repo")
    path = PLUGIN / "plugin.json"
    manifest = json.loads(path.read_bytes())
    release = f"https://github.com/{args.repository}/releases/download/v{manifest['version']}"
    entries = {}
    for target, arch in ARCHS.items():
        name = f"{PROGRAM}-{target}.zip"
        entries[target] = {"url": f"{release}/{name}", **inspect(args.artifacts / name, arch)}
    manifest["platforms"] = ["macos", "windows"]
    command = "${plugin:dir}/.winc-bin/" + PROGRAM
    manifest["main"]["command"] = {"macos": command, "windows": command + ".exe"}
    manifest["permissions"] = [{"kind": "process", "command": cmd, "args": []}
                               for cmd in manifest["main"]["command"].values()]
    manifest["main"]["binaries"] = entries
    path.write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    print(json.dumps(entries, indent=2))


if __name__ == "__main__":
    main()
