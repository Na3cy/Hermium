# Changelog

All notable changes to Hermium are listed here.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and Hermium uses [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Record the screen to an MP4 file with Windows Graphics Capture and NVIDIA NVENC (through FFmpeg).
- `settings.json` in `%APPDATA%\Hermium` to choose clip length, fps, quality and monitor.
- Steady (constant) frame rate in recordings.
- Unit tests, GitHub Actions CI, issue and pull request templates, and Dependabot.

### Changed

- Rewrote the project in Rust (it started as a C# "hello world").
- Pinned dependencies and the Rust toolchain to exact versions.
- Errors are now typed (`thiserror`) instead of plain text.
