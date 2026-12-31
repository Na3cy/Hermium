# Code signing policy

**Status:** Hermium's releases are not signed right now. Windows may show a SmartScreen warning when
you install them, and Smart App Control blocks them (see [Installing](README.md#installing)). If
that changes, this page will say who signs them and how.

You can still check that a download is the file we published: compare its SHA-256 with
`SHA256SUMS.txt` on the release page. The README shows how.

## What is in a release

- `hermium.exe`, built from this repository.
- The installer, `hermium-<version>-setup.exe`, built from this repository.

The installer also contains `ffmpeg.exe`, an unchanged LGPL build from
[BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds). It is not built by us.
Its version and SHA-256 are pinned in [installer/build.ps1](installer/build.ps1).

## How a release is made

1. Every change reaches `main` through a pull request, reviewed by a team member who didn't
   write it.
2. A release starts when a version tag (like `v0.1.0`) is pushed. The
   [Release workflow](.github/workflows/release.yml) builds the installer on GitHub's Windows
   machines, from the tagged source only.
3. The files go into a draft GitHub release, which is published by hand.

## Team roles

- **Committers and reviewers:** [Novoah](https://github.com/Novoah),
  [Yousefz-z](https://github.com/Yousefz-z), [anirrudhgg](https://github.com/anirrudhgg)

All team members must use multi-factor authentication for GitHub.

## Privacy

Hermium does not send any information to other networked systems, unless you turn on **Tell me about
new versions** in the settings. Then it asks GitHub once a day for the list of releases. It sends
nothing about you or your clips, but like every website, GitHub sees your IP address. Hermium has no
accounts, no telemetry and no automatic updates. Clips, screenshots, settings and the log file stay on your
PC, in the folders shown in the [README](README.md#settings). The installer doesn't download anything
either: FFmpeg is already inside it.

The bundled FFmpeg only reads your screen and sound and writes files on your PC. Hermium never
gives it a network address.
