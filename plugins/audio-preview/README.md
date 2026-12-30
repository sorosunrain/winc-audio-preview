# Audio Preview for Winc

Open a local audio file in a Winc tab and listen without leaving the editor. A compact bar shows the play button, seek position and elapsed time. Playback starts only when you ask.

## Requirements

- Winc on macOS 11 or newer, on Apple silicon or Intel. Community code plugins are listed in Winc versions newer than 0.4.0.
- The release includes native programs for both architectures. Winc downloads the matching program. No Rust toolchain, FFmpeg or external player is required.
- The viewer matches WAV, MP3, M4A, AAC, AIFF, AIF, CAF and FLAC extensions in lowercase or uppercase. Codec support depends on macOS. Remote and SSH files are unsupported.

## Controls

Enable Audio Preview after reviewing the process permission. Open a supported file or choose **Open With → Audio Preview** from its context menu. If the development plugin `local.audio-preview` is installed, disable it to avoid overlapping file associations.

| Action | Control |
| --- | --- |
| Play or pause | Click the button, or press Space or Enter with the bar focused |
| Seek | Click or drag along the track, or use the left and right arrow keys |
| Jump to the beginning or end | Home or End |

Short sounds show fractions of a second. Longer tracks use fixed-width digits, including hours when needed. Narrow panes first hide the total duration, then the elapsed time. At the smallest size only the play button remains.

Opening or playing another audio preview pauses playback in the same window. Switching to an ordinary editor tab leaves playback running. Closing the preview stops it. Playback resets at the end.

## Process and data

Winc starts `${plugin:dir}/.winc-bin/audio-preview` with no arguments under your account. Like other native programs it has your account’s file access. The Rust executable calls AVAudioPlayer, Core Graphics and Core Text through objc2. No other programs are launched.

The process receives the file path, locale and canvas input from Winc. It reads the selected local audio file without modifying it. It returns pixels through the plugin protocol or writes them to a temporary frame file supplied and cleaned up by Winc. Playback state lives in memory. The plugin keeps no playback history, makes no network requests and sends no data to external services.

Licensed under MIT.
