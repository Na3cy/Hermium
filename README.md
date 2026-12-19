<p align="center">
  <img src="assets/logo.png" alt="Hermium logo: a white wing on a green background" width="160">
</p>

# Hermium

[![CI](https://github.com/Na3cy/Hermium/actions/workflows/ci.yml/badge.svg)](https://github.com/Na3cy/Hermium/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-informational)
![Rust 1.100](https://img.shields.io/badge/rust-1.100-orange.svg)

Lightweight, open-source instant replay for Windows. Clip your best gaming moments with low RAM use. No accounts, no social feed, just clips.

> **Status:** early development. Instant replay works (video only, NVIDIA only).
> Audio and game detection are next.

## Features

- [x] Record the screen with Windows Graphics Capture (no injection into games, anti-cheat safe)
- [x] Hardware encoding on NVIDIA graphics cards (NVENC)
- [x] Instant replay: press a hotkey to save the last 30 seconds, instantly (no re-encoding)
- [x] Low memory: about 50 MB in total while recording (hard limit 150 MB)
- [x] Choose clip length, hotkey, fps, quality and monitor in a settings file
- [ ] AMD (AMF) and Intel (QuickSync) hardware encoding
- [ ] Game and microphone audio on separate tracks
- [ ] Automatic game detection from a simple, community-editable JSON list
- [ ] Clip library, trimming and export (including "compress to Discord size")

No accounts, no social feed, no uploads.

The full plan is in [ROADMAP.md](ROADMAP.md).

## Requirements

- Windows 10 (version 2004 or newer) or Windows 11
- An NVIDIA graphics card (AMD and Intel support is planned)
- [FFmpeg](https://ffmpeg.org) 8.1 or newer, for example `winget install Gyan.FFmpeg`

## Running it from source

1. Install [Rust](https://rustup.rs). On Windows this also needs the Microsoft C++ Build Tools.
2. Install FFmpeg (see above).
3. In a terminal, run:

   ```
   git clone https://github.com/Na3cy/Hermium.git
   cd Hermium
   cargo run
   ```

Hermium now records in the background. Press **Alt+F8** to save the last 30 seconds
to `Videos\Hermium`. Press **Ctrl+C** in the terminal to quit.

While it runs, Hermium keeps only the last few seconds of video in small pieces in
`%LOCALAPPDATA%\Hermium\buffer`, so it never fills up your disk.

## Settings

The first time you run Hermium it creates `%APPDATA%\Hermium\settings.json`.
Open it with Notepad, change a value, save, and run Hermium again.

| Setting         | Default            | What it does                                         |
| --------------- | ------------------ | ---------------------------------------------------- |
| `clip_seconds`  | `30`               | How many seconds a saved clip contains (1 to 3600)   |
| `hotkey`        | `Alt+F8`           | Shortcut that saves a clip, like `Ctrl+Shift+S` or `F9` |
| `screenshot_hotkey` | `Alt+F7`       | Shortcut that saves a PNG screenshot; `""` turns it off |
| `fps`           | `60`               | Frames per second (1 to 240)                         |
| `frame_rate_mode` | `constant`       | `constant` (best for editing) or `variable` (smaller files when little moves) |
| `show_cursor`   | `true`             | Show the mouse pointer in recordings                 |
| `quality`       | `23`               | 1 is best quality and biggest file, 51 is the worst  |
| `codec`         | `h264`             | Video format: `h264` (plays everywhere), `h265` (often smaller files; some Apple and older devices may not play it), `av1` (newest; needs RTX 40 or newer, and some apps can't play it yet) |
| `monitor`       | `0`                | Which screen: 0 is your main one, 1 the next, and so on |
| `output_folder` | `Videos\Hermium`   | Where videos are saved (use `\\` between folders)    |

## Contributing

Contributions are welcome, including from beginners. See [CONTRIBUTING.md](CONTRIBUTING.md)
to get started, and please follow the [Code of Conduct](CODE_OF_CONDUCT.md).
To report a security problem, see [SECURITY.md](SECURITY.md).

## License

Hermium is released under the [MIT License](LICENSE).

Hermium runs FFmpeg as a separate program and does not include its code.
FFmpeg is licensed under the LGPL/GPL; see [ffmpeg.org/legal.html](https://ffmpeg.org/legal.html).
