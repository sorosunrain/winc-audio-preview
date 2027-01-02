# Audio Preview for Winc

This Rust plugin plays local audio in a Winc tab on macOS and Windows. Click to start, drag to seek, or use the keyboard. The time display stays in place as the recording plays.

<img src="docs/development/audio-preview.png" width="500" alt="Playback bar at 1 minute 13 seconds of a 3 minute 17 second recording">

[Usage and privacy](plugins/audio-preview/README.md) · [中文说明](plugins/audio-preview/README.zh-CN.md) · [开发指南](docs/development.md) · [MIT](LICENSE)

## Install

Search for **Audio Preview** (`sorosunrain.audio-preview`) in a Winc version newer than 0.4.0 once the registry entry is available. Winc installs the native executable for your system and CPU. Enable the plugin after reviewing its process permission.

The player handles WAV, MP3, M4A, AAC, AIFF, AIF, CAF and FLAC files. Codec support and duration metadata depend on the platform and encoding. It works offline and leaves the source audio untouched.

<img src="docs/development/audio-preview-short.png" width="500" alt="Subsecond precision for a 1.72 second sound">
<img src="docs/development/audio-preview-hours.png" width="500" alt="Hours, minutes and seconds on a ten-hour recording">

## Build and test

On macOS with Xcode or its command-line tools, stable Rust via rustup, Python 3 and the Winc CLI, run the following from the repository root.

```sh
rustup target add --toolchain stable aarch64-apple-darwin x86_64-apple-darwin
cargo test --locked
python3 scripts/build.py
winc plugin check plugins/audio-preview
python3 tests/smoke.py
```

On Windows, install the x64 and ARM64 MSVC build tools, stable Rust and Python 3. Use `rustup target add --toolchain stable x86_64-pc-windows-msvc aarch64-pc-windows-msvc`, then run `cargo test --locked`, `python scripts/build.py` and `python tests/smoke.py`.

The build writes both architecture ZIPs under `build/<version>/` and stages the host architecture in `plugins/audio-preview/.winc-bin/` for development. Load `plugins/audio-preview` as a development plugin in Winc. Rebuild and restart the plugin process after Rust changes.

The [macOS player](src/playback.rs) uses AVAudioPlayer and [Core Graphics](src/bar/macos.rs). The [Windows player](src/windows_playback.rs) uses Rodio, Symphonia and [tiny-skia](src/bar/windows.rs). Both share the same [layout and hit testing](src/bar.rs). For an offline universal macOS installer, run `python3 scripts/package.py` and select the resulting ZIP in `dist/`.

Tests use silent fixtures. FFmpeg is optional for additional codec checks. On hosts without an audio device, use `python3 tests/smoke.py --no-playback`.

## Release

The [build workflow](.github/workflows/build.yml) compiles the four programs from the same Rust source, verifies the macOS signatures, runs smoke tests and uploads the four ZIPs. Each platform archive contains a single executable named `audio-preview` or `audio-preview.exe` at the archive root. Winc verifies their SHA-256 and exact byte count against `main.binaries`.

Download the four ZIPs from a successful Actions run into a clean directory. On macOS, run `python3 scripts/pin_release.py OWNER/REPO DIRECTORY` to verify the executables and set the URLs, hashes and byte counts. Check the manifest, commit it on the default branch and publish the **same** ZIPs in a GitHub release tagged `v<version>` at that commit.

The [registration guide](https://github.com/DEEIX-AI/winc-registry/blob/main/.github/CONTRIBUTING.md) explains how to pin a release commit and link its build run.
