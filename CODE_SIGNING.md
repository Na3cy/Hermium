# Code signing policy

**Status:** Hermium has applied to the [SignPath Foundation](https://signpath.org) open source
program. Until the application is accepted, releases are not signed, and Windows may show a
SmartScreen warning when you install them (see [Installing](README.md#installing)).

Once the application is accepted, Windows releases are signed with this attribution:

> Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
> [SignPath Foundation](https://signpath.org).

The certificate is issued to SignPath Foundation, so Windows shows "SignPath Foundation" as the
publisher.

## What is signed

- `hermium.exe`, built from this repository.
- The installer, `hermium-<version>-setup.exe`, built from this repository.

The installer also contains `ffmpeg.exe`, an unchanged LGPL build from
[BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds). It is not built by us, so we don't
sign it. Its version and SHA-256 are pinned in [installer/build.ps1](installer/build.ps1).

## How a release is signed

Once the application is accepted, every release goes through these steps:

1. Every change reaches `main` through a pull request, reviewed by a team member who didn't
   write it.
2. A release starts when a version tag (like `v0.1.0`) is pushed. The
   [Release workflow](.github/workflows/release.yml) builds the installer on GitHub's Windows
   machines, from the tagged source only.
3. The workflow sends the files to SignPath for signing. An approver checks the request and
   approves it by hand. Nothing is signed without that approval.
4. The signed files go into a draft GitHub release, which is published by hand.

## Team roles

- **Committers and reviewers:** [Na3cy](https://github.com/Na3cy),
  [Yousefz-z](https://github.com/Yousefz-z), [anirrudhgg](https://github.com/anirrudhgg)
- **Approvers:** [Na3cy](https://github.com/Na3cy) (owner), with
  [anirrudhgg](https://github.com/anirrudhgg) as backup

All team members must use multi-factor authentication for GitHub and SignPath.

## Privacy

Hermium does not send any information to other networked systems. It has no accounts, no
telemetry and no automatic updates. Clips, screenshots, settings and the log file stay on your
PC, in the folders shown in the [README](README.md#settings). The installer doesn't download anything
either: FFmpeg is already inside it.

The bundled FFmpeg only reads your screen and sound and writes files on your PC. Hermium never
gives it a network address.
