# Builds the Hermium installer. Run it from the repository folder:
#
#     .\installer\build.ps1
#
# It needs Rust, cargo-about (cargo install cargo-about --version 0.9.3 --locked --features cli)
# and Inno Setup 6.3 or newer (winget install JRSoftware.InnoSetup).
# What it does:
#   1. Builds hermium.exe (release build), writes the licences of the code and fonts inside it
#      to THIRD-PARTY-LICENSES.txt, and copies the licences of Rust's standard library.
#   2. Downloads one exact LGPL build of FFmpeg from BtbN/FFmpeg-Builds, checks its SHA-256,
#      checks it has what Hermium needs and no GPL or non-free parts, and writes FFmpeg's
#      licence and source notice.
#   3. Downloads the matching FFmpeg source code, to attach to the GitHub release.
#   4. Compiles installer\hermium.iss into installer\Output\hermium-<version>-setup.exe.
#
# Downloads are kept in installer\build, and checked again on every run.

# The exact FFmpeg build Hermium bundles. To update it, see "Updating the bundled FFmpeg"
# in docs/installer.md: all three lines change together.
$ffmpegRelease = "autobuild-2026-12-19-13-21"
$ffmpegName = "ffmpeg-n9.1-55-g7b14643730-win64-lgpl-9.1"
$ffmpegSha256 = "e123b7ecb2d6f438d4baed288a32531f4f12f8df6105a198876e808e036bb525"

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue" # downloads are much faster without the progress bar
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = Split-Path $PSScriptRoot -Parent
$build = Join-Path $PSScriptRoot "build"
New-Item -ItemType Directory -Force $build | Out-Null

# 1. hermium.exe
Write-Host "Building hermium.exe..."
Push-Location $root
try {
    cargo build --release --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed." }
    # Stops if a package has a licence that isn't accepted in about.toml.
    $licenses = Join-Path $build "THIRD-PARTY-LICENSES.txt"
    cargo about generate --locked installer\third-party-licenses.hbs --output-file $licenses
    if ($LASTEXITCODE -ne 0) { throw "cargo about could not write THIRD-PARTY-LICENSES.txt. Is it installed, and are all licences accepted in about.toml?" }
    # Rust's standard library is inside hermium.exe too, but not in Cargo.lock. Rust brings the
    # list of its licences, so this copies the one of the toolchain that built hermium.exe.
    $rustLicenses = Join-Path (rustc --print sysroot) "share\doc\rust\COPYRIGHT-library.html"
    if (-not (Test-Path $rustLicenses)) { throw "Could not find $rustLicenses, the licences of Rust's standard library." }
    Copy-Item $rustLicenses (Join-Path $build "Rust-LICENSES.html") -Force
    $appVersion = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
}
finally {
    Pop-Location
}

# 2. FFmpeg, LGPL build from BtbN/FFmpeg-Builds (the "lgpl" variant has no GPL-only libraries)
$name = $ffmpegName
$zip = Join-Path $build "$name.zip"
if (-not (Test-Path $zip)) {
    Write-Host "Downloading $name.zip..."
    $url = "https://github.com/BtbN/FFmpeg-Builds/releases/download/$ffmpegRelease/$name.zip"
    try {
        Invoke-WebRequest $url -OutFile $zip
    }
    catch {
        Remove-Item $zip -ErrorAction SilentlyContinue
        throw "Could not download $url ($($_.Exception.Message)). If BtbN removed this old build, pick a newer one as described in docs/installer.md."
    }
}
# Only ever use the exact file we checked: a different or damaged download is refused.
$actualSha256 = (Get-FileHash $zip -Algorithm SHA256).Hash
if ($actualSha256 -ne $ffmpegSha256) {
    Remove-Item $zip
    throw "$name.zip has the wrong SHA-256 ($actualSha256, expected $ffmpegSha256). It was deleted; nothing was built."
}
Expand-Archive $zip -DestinationPath $build -Force
Copy-Item (Join-Path $build "$name\bin\ffmpeg.exe") (Join-Path $build "ffmpeg.exe") -Force
Copy-Item (Join-Path $build "$name\LICENSE.txt") (Join-Path $build "FFmpeg-LICENSE.txt") -Force
$ffmpeg = Join-Path $build "ffmpeg.exe"

# Check it is LGPL and has what Hermium uses: screen capture, NVIDIA encoding and the encoder of Windows.
$buildConfig = (& $ffmpeg -hide_banner -buildconf) -join "`n"
if ($buildConfig -match "--enable-(gpl|nonfree)") {
    throw "This FFmpeg build contains GPL or non-free parts. Hermium may only bundle an LGPL build."
}
if (-not ((& $ffmpeg -hide_banner -filters) -match "\sgfxcapture\s")) {
    throw "This FFmpeg build has no gfxcapture (screen capture). Use FFmpeg 8.1 or newer."
}
if (-not ((& $ffmpeg -hide_banner -encoders) -match "\sh264_nvenc\s")) {
    throw "This FFmpeg build has no h264_nvenc (NVIDIA encoding)."
}
if (-not ((& $ffmpeg -hide_banner -encoders) -match "\sh264_mf\s")) {
    throw "This FFmpeg build has no h264_mf (the encoder of Windows, for PCs without an NVIDIA card)."
}

# Builds made with --enable-version3 are LGPL version 3; the others are LGPL version 2.1.
if ($buildConfig -match "--enable-version3") { $lgpl = "version 3 or later" } else { $lgpl = "version 2.1 or later" }

# The version line looks like "ffmpeg version n9.1-5-g1a2b3c4d5e-20261219 Copyright ...".
# The part after "-g" is the exact FFmpeg source commit.
$versionLine = (& $ffmpeg -version | Select-Object -First 1)
$ffmpegBuild = ($versionLine -split " ")[2]
if ($ffmpegBuild -match "-g([0-9a-f]{7,40})") {
    $sourceRef = $Matches[1]
}
elseif ($ffmpegBuild -match "^n\d+(\.\d+)*$") {
    $sourceRef = $ffmpegBuild # an exact release tag
}
else {
    throw "Could not tell which FFmpeg source '$ffmpegBuild' was built from."
}
$sourceUrl = "https://github.com/FFmpeg/FFmpeg/tree/$sourceRef"

@"
Hermium includes FFmpeg (ffmpeg.exe), which is licensed under the GNU Lesser General
Public License (LGPL), $lgpl. See FFmpeg-LICENSE.txt in this folder.
FFmpeg is not part of hermium.exe: Hermium runs ffmpeg.exe as a separate program.

FFmpeg version: $ffmpegBuild
Built by BtbN/FFmpeg-Builds (https://github.com/BtbN/FFmpeg-Builds), release
$ffmpegRelease, LGPL variant, without changes. To see how it was configured, run: ffmpeg -buildconf

Source code of this exact version: $sourceUrl
A copy of this source code is also attached to the Hermium release this installer came from.
"@ | Set-Content (Join-Path $build "FFmpeg-NOTICE.txt") -Encoding utf8

# 3. FFmpeg source code, to attach to the GitHub release next to the installer
$sourceZip = Join-Path $build "ffmpeg-source-$sourceRef.zip"
if (-not (Test-Path $sourceZip)) {
    Write-Host "Downloading the FFmpeg source code ($sourceRef)..."
    Invoke-WebRequest "https://github.com/FFmpeg/FFmpeg/archive/$sourceRef.zip" -OutFile $sourceZip
}

# 4. The installer
$iscc = @(
    (Get-Command iscc.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source),
    "$env:LOCALAPPDATA\Programs\Inno Setup 7\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 7\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 7\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
) | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
if (-not $iscc) {
    throw "Inno Setup was not found. Install it with: winget install JRSoftware.InnoSetup"
}
# File properties only allow numbers, so "0.1.0-beta.2" becomes "0.1.0" there.
$fileVersion = ($appVersion -split "[-+]")[0]
& $iscc "/DAppVersion=$appVersion" "/DFileVersion=$fileVersion" (Join-Path $PSScriptRoot "hermium.iss")
if ($LASTEXITCODE -ne 0) { throw "Inno Setup could not build the installer." }

Write-Host ""
Write-Host "Done. Bundled FFmpeg $ffmpegBuild (LGPL $lgpl)."
Write-Host "Installer:   $(Join-Path $PSScriptRoot "Output\hermium-$appVersion-setup.exe")"
Write-Host "Source code: $sourceZip (attach it to the GitHub release too)"
