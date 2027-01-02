# The Windows installer

Hermium's installer is made with [Inno Setup](https://jrsoftware.org/isinfo.php)
(version 6.3 or newer; 7 is recommended).
It puts `hermium.exe` and a bundled FFmpeg in one folder, so people don't have to
install FFmpeg or Rust themselves.

## What the installer does

- Installs for the **current user only**, in `%LOCALAPPDATA%\Programs\Hermium`.
  It needs no admin rights.
- Adds Hermium to the Start menu, and optionally to the desktop.
- Asks you to close Hermium first if it is running, also when uninstalling, so no file is
  still in use.
- Includes `THIRD-PARTY-LICENSES.txt` with the licences of the code and fonts inside
  `hermium.exe`, made from `Cargo.lock` during every build (see below), and
  `Rust-LICENSES.html` with the licences of Rust's standard library, copied from the toolchain.
- Bundles an **LGPL build of FFmpeg** (`ffmpeg.exe`) from BtbN/FFmpeg-Builds, checked
  against a fixed SHA-256, next to `hermium.exe`, with its
  licence (`FFmpeg-LICENSE.txt`) and a notice with a link to its source code
  (`FFmpeg-NOTICE.txt`). Windows looks next to `hermium.exe` first, so the bundled
  FFmpeg is used even if another FFmpeg is installed.

Uninstalling removes the program files, the replay buffer
(`%LOCALAPPDATA%\Hermium\buffer`, short pieces of video that are recorded over all the
time), the log file (`hermium.log`), what Hermium told or asked you before, and its startup
entry if it points to this copy.
It **never deletes saved clips** (`Videos\Hermium`, or wherever `output_folder` points)
and keeps `settings.json`, so reinstalling keeps your settings.

## Building it

You need Rust, cargo-about and Inno Setup 6.3 or newer:

```
cargo install cargo-about --version 0.9.3 --locked --features cli
winget install JRSoftware.InnoSetup
```

Then, from the repository folder:

```
.\installer\build.ps1
```

If Windows says running scripts is disabled on this system, run it like this instead:
`powershell -ExecutionPolicy Bypass -File .\installer\build.ps1`

The script builds `hermium.exe`, copies `Rust-LICENSES.html` from the toolchain and writes
`THIRD-PARTY-LICENSES.txt` with cargo-about. That stops the build if a package has a licence
that isn't accepted in `about.toml`, or if one of the font texts listed there changed: then
read the new text and update its checksum.

It then downloads the LGPL FFmpeg build and checks that it has no GPL or non-free parts and
supports screen capture (`gfxcapture`), NVIDIA encoding (`h264_nvenc`) and the encoder of
Windows (`h264_mf`). It then downloads the matching FFmpeg source code and compiles the
installer. The result is in `installer\Output\hermium-<version>-setup.exe`.

Downloads are kept in `installer\build`, so a second build is fast. The FFmpeg zip's
SHA-256 is checked on every run, so a damaged or different file is never used.

## Updating the bundled FFmpeg

`build.ps1` always bundles one exact FFmpeg build from
[BtbN/FFmpeg-Builds](https://github.com/BtbN/FFmpeg-Builds/releases), set by three lines
at the top of the script. BtbN removes old daily builds after about two weeks, but keeps the
last build of every month much longer. So when the download fails, or to get a newer FFmpeg:

1. Open the [releases page](https://github.com/BtbN/FFmpeg-Builds/releases) and pick a
   dated release (`autobuild-...`, not `latest`), best the last one of a month.
2. In its `checksums.sha256` file, find the line for the `win64-lgpl` zip of the FFmpeg
   version you want (not `shared`, not `gpl`). Hermium needs FFmpeg 8.1 or newer.
3. Copy the release tag into `$ffmpegRelease`, the file name without `.zip` into
   `$ffmpegName`, and the checksum into `$ffmpegSha256`.
4. Delete `installer\build`, run `build.ps1`, and test the installer again.

## Publishing a release

GitHub builds the installer with the **Release** workflow (`.github/workflows/release.yml`),
which runs `build.ps1` on a Windows machine.

- **To test a build:** on the Actions tab, open "Release" and press "Run workflow". The
  installer, the FFmpeg source code and `SHA256SUMS.txt` can be downloaded from the run's
  page for 7 days. Nothing is released. GitHub does sign a note about the files, in a public
  list ([CODE_SIGNING.md](../CODE_SIGNING.md) says what that is for).
- **To make a release:**
  1. Set the version in `Cargo.toml` (for example `0.1.0-beta.1`), then run `cargo check`
     so `Cargo.lock` gets the new version too. Commit both files in a pull request. CI
     builds with `--locked`, so it fails if `Cargo.lock` still has the old version.
  2. After it is merged, tag that commit with the same version and a `v` in front, and push
     the tag:

     ```powershell
     git switch main
     git pull
     git tag v0.1.0-beta.1
     git push origin v0.1.0-beta.1
     ```

  3. The workflow checks that the tag matches `Cargo.toml` and makes a **draft** release
     with the installer, the FFmpeg source code and `SHA256SUMS.txt` attached. A tag with
     a `-` in it, like `v0.1.0-beta.1`, is marked as a pre-release.
  4. Read the draft on the Releases page, add what changed, and press **Publish**.

FFmpeg's [licence checklist](https://ffmpeg.org/legal.html) asks for the FFmpeg source
code to be offered in the same place as the program. The workflow attaches it and adds
this to the release notes, so don't remove either:

> Hermium includes FFmpeg, licensed under the LGPL (the exact version is in
> `FFmpeg-NOTICE.txt`). Its source code is attached to this release as
> `ffmpeg-source-<commit>.zip`.

## Not done yet

- **Signed releases:** releases are not signed for now. Windows SmartScreen may warn people
  when they install Hermium, and Smart App Control blocks it. See the
  [code signing policy](../CODE_SIGNING.md).
- **"Start with Windows" in the installer:** for now, people turn on the
  `start_with_windows` setting. If the installer gets a checkbox later, it should change
  that setting rather than write to the registry itself.
