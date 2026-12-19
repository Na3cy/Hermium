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

$hermium = Start-Process -FilePath "$PSScriptRoot\..\target\release\hermium.exe" -PassThru -WindowStyle Hidden
try {
    Write-Host "Recording for $Seconds seconds..."
    Start-Sleep -Seconds $Seconds

    $ids = @($hermium.Id) + @((Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hermium.Id)").ProcessId)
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
    # Stop FFmpeg first, then Hermium.
    Get-CimInstance Win32_Process -Filter "ParentProcessId=$($hermium.Id)" |
        ForEach-Object { Stop-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    Stop-Process -Id $hermium.Id -ErrorAction SilentlyContinue
}

if ($totalMB -gt $LimitMB) {
    Write-Host "FAIL: Hermium uses more than $LimitMB MB." -ForegroundColor Red
    exit 1
}
Write-Host "OK: Hermium is under the limit." -ForegroundColor Green
