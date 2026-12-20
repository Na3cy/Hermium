# check-ram.ps1: makes sure Hermium stays under its memory limit.
#
# It builds Hermium, runs the replay buffer for a while, and adds up the memory
# that Hermium and its FFmpeg recorder use (the number Task Manager shows).
# If the total is over the limit, it fails.
#
# Run it from the project folder:  .\scripts\check-ram.ps1
# It needs a real screen and graphics card, so it does not run on GitHub.

param(
    [int]$Seconds = 30,    # how long to record before measuring
    [int]$LimitMB = 150    # the most memory Hermium may use
)

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit 1 }

# Use your own settings, but with game detection off, so it records without a game running.
# This happens in a temporary copy; your real settings file is not changed.
$realAppData = $env:APPDATA
$tempAppData = Join-Path ([IO.Path]::GetTempPath()) "hermium-check-ram"
New-Item -ItemType Directory -Force "$tempAppData\Hermium" | Out-Null
$settings = [pscustomobject]@{}
if (Test-Path "$realAppData\Hermium\settings.json") {
    $settings = Get-Content "$realAppData\Hermium\settings.json" -Raw | ConvertFrom-Json
}
$settings | Add-Member -NotePropertyName game_detection -NotePropertyValue $false -Force
$settings | ConvertTo-Json | Set-Content "$tempAppData\Hermium\settings.json" -Encoding utf8
$env:APPDATA = $tempAppData

$hermium = Start-Process -FilePath "$PSScriptRoot\..\target\release\hermium.exe" -PassThru -WindowStyle Hidden
try {
    Write-Host "Recording for $Seconds seconds..."
    Start-Sleep -Seconds $Seconds

    $ids = @($hermium.Id) + @((Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hermium.Id)").ProcessId)
    $isRecording = [bool](Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hermium.Id) AND Name='ffmpeg.exe'")
    $totalMB = 0
    foreach ($id in $ids) {
        $info = Get-CimInstance Win32_PerfFormattedData_PerfProc_Process -Filter "IDProcess=$id"
        $mb = [math]::Round($info.WorkingSetPrivate / 1MB)
        Write-Host ("  {0,-8} {1,4} MB" -f $info.Name, $mb)
        $totalMB += $mb
    }
    Write-Host "Total: $totalMB MB (limit $LimitMB MB)"
}
finally {
    $env:APPDATA = $realAppData
    # Stop FFmpeg first, then Hermium.
    Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hermium.Id)" |
        ForEach-Object { Stop-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    Stop-Process -Id $hermium.Id -ErrorAction SilentlyContinue
}

if (-not $isRecording) {
    Write-Host "FAIL: Hermium was not recording, so nothing was measured. Is another Hermium open?" -ForegroundColor Red
    exit 1
}
if ($totalMB -gt $LimitMB) {
    Write-Host "FAIL: Hermium uses more than $LimitMB MB." -ForegroundColor Red
    exit 1
}
Write-Host "OK: Hermium is under the limit." -ForegroundColor Green
