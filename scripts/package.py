"""Create an offline ZIP. Winc Registry uses scripts/build.py and pin_release.py instead."""
from pathlib import Path
import hashlib
import json
import os
import shutil
from tempfile import TemporaryDirectory
from zipfile import ZipFile
from build import BUILD, ROOT, PLUGIN, PROGRAM, build, run


def main():
    binaries = build()
    manifest = json.loads((PLUGIN / "plugin.json").read_bytes())
    command = "${plugin:dir}/bin/" + PROGRAM
    manifest["main"] = {"command": command}
    manifest["platforms"] = ["macos"]
    manifest["permissions"] = [{"kind": "process", "command": command, "args": []}]
    output = ROOT / "dist" / f"{manifest['id']}-{manifest['version']}-macos-universal.zip"
    output.parent.mkdir(exist_ok=True)
    with TemporaryDirectory(dir=BUILD) as tmp:
        stage = Path(tmp) / PROGRAM
        shutil.copytree(PLUGIN, stage, ignore=shutil.ignore_patterns("bin", ".winc-bin", ".DS_Store"))
        (stage / "plugin.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2)+"\n", encoding="utf-8")
        binary = stage / "bin" / PROGRAM
        binary.parent.mkdir()
        run("lipo", "-create", *binaries, "-output", binary)
        run("codesign", "--sign", "-", "--force", "--timestamp=none", binary)
        run("codesign", "--verify", "--strict", binary)
        run("winc", "plugin", "check", stage)
        archive = stage.parent / output.name
        run("winc", "plugin", "pack", stage, "-o", archive)
        with ZipFile(archive) as z:
            assert z.testzip() is None
            assert z.read("bin/" + PROGRAM) == binary.read_bytes()
            assert (z.getinfo("bin/" + PROGRAM).external_attr >> 16) & 0o111
        os.replace(archive, output)
    print(output, hashlib.sha256(output.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
