# check-ram.ps1: makes sure Hermium stays under its memory limit.
#
# It builds Hermium, starts it, and goes through the moments that need the most memory:
#
#   1. starting a recording
#   2. recording for a while
#   3. saving a clip
#   4. shrinking a big, busy clip while it records
#   5. the settings window open while it records
#
# All the time it adds up the memory of Hermium and every program it started, like FFmpeg (the
# number Task Manager shows), about every 2 milliseconds. Some FFmpeg runs last only a fraction
# of a second, so looking once in a while can miss them. If the total goes over the limit at any
# moment, it fails.
#
# Run it from the project folder:  .\scripts\check-ram.ps1
# Without an NVIDIA card, or to test that path anyway:  .\scripts\check-ram.ps1 -Processor
# It shows a tiny blinking square in the corner of your screen, so there is always something to record.
# It needs a real screen and graphics card, so it does not run on GitHub. It takes about 2 minutes.

param(
    [int]$Seconds = 30,    # how long to record before saving a clip
    [int]$LimitMB = 150,   # the most memory Hermium may use
    [switch]$Processor     # hide the NVIDIA card from Hermium, so the processor makes the video
)

$ErrorActionPreference = "Stop"

if (Get-Process hermium -ErrorAction SilentlyContinue) {
    Write-Host "FAIL: Hermium is already running. Quit it first (tray icon, Quit Hermium). Both would want the same hotkeys, so the test can't start a second one." -ForegroundColor Red
    exit 1
}

cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit 1 }
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $PSScriptRoot "..\target" }
$exe = Join-Path $target "release\hermium.exe"

# The part that measures. PowerShell itself is too slow to look every few milliseconds.
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;

public static class HermiumMeter {
    [StructLayout(LayoutKind.Sequential)]
    struct Memory {
        public uint Size, PageFaults;
        public UIntPtr PeakWorkingSet, WorkingSet, PeakPagedPool, PagedPool, PeakNonPagedPool,
            NonPagedPool, PagefileUsage, PeakPagefileUsage, PrivateUsage, PrivateWorkingSet, SharedCommit;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct ThreadEntry {
        public uint Size, Usage, ThreadId, OwnerProcessId;
        public int BasePriority, DeltaPriority;
        public uint Flags;
    }

    class Program {
        public uint Id, Parent;
        public long Started;
        public string Name;
        public IntPtr Handle;
    }

    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int kind, IntPtr buffer, int size, out int needed);
    [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint processId);
    [DllImport("kernel32.dll")] static extern bool Thread32First(IntPtr snapshot, ref ThreadEntry entry);
    [DllImport("kernel32.dll")] static extern bool Thread32Next(IntPtr snapshot, ref ThreadEntry entry);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint processId);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr process, out Memory memory, uint size);
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint threadId, uint message, UIntPtr wparam, IntPtr lparam);
    [DllImport("winmm.dll")] static extern uint timeBeginPeriod(uint milliseconds);
    [DllImport("winmm.dll")] static extern uint timeEndPeriod(uint milliseconds);

    static Thread finder, meter;
    static volatile bool running;
    static uint root;
    static readonly object guard = new object();
    static readonly Dictionary<uint, Program> family = new Dictionary<uint, Program>();
    static string moment = "";
    static readonly Dictionary<string, double> peaks = new Dictionary<string, double>();
    static readonly Dictionary<string, string> parts = new Dictionary<string, string>();
    public static long Looks;
    static IntPtr buffer = IntPtr.Zero;
    static int bufferSize = 0;

    // Every program running, from Windows. That takes tens of milliseconds on a busy PC, so it
    // is only used to find Hermium's programs. The numbers are where Windows puts them in
    // 64-bit programs.
    static List<Program> All() {
        int needed;
        while (bufferSize == 0 || NtQuerySystemInformation(5, buffer, bufferSize, out needed) != 0) { // 5: programs
            if (buffer != IntPtr.Zero) Marshal.FreeHGlobal(buffer);
            bufferSize = Math.Max(bufferSize * 2, 4 << 20);
            buffer = Marshal.AllocHGlobal(bufferSize);
        }
        var all = new List<Program>();
        for (long at = buffer.ToInt64(); ; ) {
            var entry = new IntPtr(at);
            var p = new Program { Id = (uint)Marshal.ReadInt64(entry, 0x50), Parent = (uint)Marshal.ReadInt64(entry, 0x58), Started = Marshal.ReadInt64(entry, 0x20) };
            IntPtr name = Marshal.ReadIntPtr(entry, 0x40);
            p.Name = name == IntPtr.Zero ? "" : Marshal.PtrToStringUni(name, Marshal.ReadInt16(entry, 0x38) / 2).Replace(".exe", "");
            all.Add(p);
            int next = Marshal.ReadInt32(entry, 0);
            if (next == 0) break;
            at += next;
        }
        return all;
    }

    // Keeps the list of Hermium and every program it started (and their children) up to date.
    static void Find() {
        var all = All();
        // Windows gives the number of a closed program to a new one. So a program that is older than
        // its parent belongs to a closed program, and not to Hermium.
        var ids = new Dictionary<uint, long>();
        foreach (var p in all) if (p.Id == root) ids[root] = p.Started;
        bool grew = true;
        while (grew) {
            grew = false;
            foreach (var p in all) {
                long parent;
                if (ids.ContainsKey(p.Id) || !ids.TryGetValue(p.Parent, out parent) || p.Started < parent) continue;
                ids[p.Id] = p.Started;
                grew = true;
            }
        }
        lock (guard) {
            foreach (var p in all) {
                if (!ids.ContainsKey(p.Id) || family.ContainsKey(p.Id)) continue;
                p.Handle = OpenProcess(0x1000, false, p.Id); // 0x1000: may read how much memory it uses
                if (p.Handle != IntPtr.Zero) family[p.Id] = p;
            }
            foreach (var id in new List<uint>(family.Keys)) {
                if (ids.ContainsKey(id)) continue;
                CloseHandle(family[id].Handle);
                family.Remove(id);
            }
        }
    }

    // Adds up the memory of all of them: the private working set, the number Task Manager shows.
    static void Look() {
        double total = 0;
        var text = new List<string>();
        lock (guard) {
            foreach (var p in family.Values) {
                Memory memory;
                if (!GetProcessMemoryInfo(p.Handle, out memory, (uint)Marshal.SizeOf(typeof(Memory)))) continue;
                double mb = memory.PrivateWorkingSet.ToUInt64() / 1048576.0;
                if (mb < 0.5) continue; // it has ended
                total += mb;
                text.Add(p.Name + " " + Math.Round(mb));
            }
            double best;
            if (moment != "" && (!peaks.TryGetValue(moment, out best) || total > best)) {
                peaks[moment] = total;
                parts[moment] = string.Join(", ", text);
            }
            Looks++;
        }
    }

    public static void Start(int processId) {
        if (IntPtr.Size != 8) throw new Exception("Run this in 64-bit PowerShell.");
        root = (uint)processId;
        running = true;
        timeBeginPeriod(1); // lets Sleep(1) really wait about 1 ms
        Find();
        finder = new Thread(() => { while (running) Find(); }) { IsBackground = true };
        meter = new Thread(() => { while (running) { Look(); Thread.Sleep(1); } }) { IsBackground = true };
        finder.Start();
        meter.Start();
    }

    // From now on, the numbers count for this moment.
    public static void Moment(string name) { lock (guard) { moment = name; } }

    public static double Peak(string name) { lock (guard) { double v; return peaks.TryGetValue(name, out v) ? v : -1; } }
    public static string Parts(string name) { lock (guard) { string v; return parts.TryGetValue(name, out v) ? v : ""; } }

    public static void Stop() {
        running = false;
        if (finder != null) finder.Join();
        if (meter != null) meter.Join();
        timeEndPeriod(1);
    }

    // Does what a tray menu item does: Hermium's main thread reads these messages.
    // 0x8002 is MENU_CHOSEN in tray.rs, and the actions are the numbers at the top of main.rs.
    public static void Ask(int processId, int action) {
        IntPtr snapshot = CreateToolhelp32Snapshot(4, 0); // 4: threads
        var entry = new ThreadEntry { Size = (uint)Marshal.SizeOf(typeof(ThreadEntry)) };
        for (bool ok = Thread32First(snapshot, ref entry); ok; ok = Thread32Next(snapshot, ref entry))
            if (entry.OwnerProcessId == (uint)processId) PostThreadMessageW(entry.ThreadId, 0x8002, (UIntPtr)action, IntPtr.Zero);
        CloseHandle(snapshot);
    }

    // How many of this program the given one has started, and are still running.
    public static int Children(int processId, string name) {
        int count = 0;
        lock (guard) {
            foreach (var p in family.Values) {
                Memory memory;
                if (p.Parent == (uint)processId && p.Name.Equals(name, StringComparison.OrdinalIgnoreCase) &&
                    GetProcessMemoryInfo(p.Handle, out memory, (uint)Marshal.SizeOf(typeof(Memory))) && memory.PrivateWorkingSet.ToUInt64() > 0) count++;
            }
        }
        return count;
    }
}
"@

# A tiny square that keeps changing color, in the corner of every screen. Windows only sends new
# pictures when something on the screen changes, so on a still screen nothing would be recorded.
$forms = @("System.Windows.Forms", "System.Drawing")
if ($PSVersionTable.PSVersion.Major -ge 6) {
    # PowerShell 7 keeps some of their parts in separate files.
    $forms += "System.Windows.Forms.Primitives", "System.Drawing.Primitives", "System.ComponentModel.Primitives", "System.Threading.Thread"
}
Add-Type -ReferencedAssemblies $forms -TypeDefinition @"
using System;
using System.Drawing;
using System.Threading;
using System.Windows.Forms;

public class MovingSquare : Form {
    int color;

    // Never takes the focus away from what you are doing, has no button in the taskbar, and stays
    // on top (0x8). In PowerShell 7, "TopMost = true" does nothing for a window like this.
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override CreateParams CreateParams {
        get { var p = base.CreateParams; p.ExStyle |= 0x08000000 | 0x80 | 0x8; return p; }
    }

    MovingSquare(Point corner) {
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.Manual;
        Location = corner;
        Size = new Size(24, 24);
        var timer = new System.Windows.Forms.Timer { Interval = 15 };
        timer.Tick += delegate { color = (color + 16) % 256; BackColor = Color.FromArgb(color, 128, 255 - color); };
        timer.Start();
    }

    // On its own thread, which ends together with this script.
    public static void ShowAll() {
        var thread = new Thread(delegate() {
            foreach (var screen in Screen.AllScreens) new MovingSquare(screen.Bounds.Location).Show();
            Application.Run();
        });
        thread.SetApartmentState(ApartmentState.STA);
        thread.IsBackground = true;
        thread.Start();
    }

    public static void HideAll() { Application.Exit(); }
}
"@

$SAVE_CLIP = 1; $OPEN_SETTINGS = 4; $SHRINK_CLIP = 7 # the same numbers as in main.rs

# Waits until $test is true, at most $timeout seconds. Returns whether it became true.
function Wait-Until([scriptblock]$test, [double]$timeout) {
    $until = (Get-Date).AddSeconds($timeout)
    while ((Get-Date) -lt $until) {
        if (& $test) { return $true }
        Start-Sleep -Milliseconds 50
    }
    return $false
}

# Everything happens in a temporary folder: your settings are copied, but not changed, and
# your own clips folder is not used. Popups are off, so the test doesn't show them or ding.
$work = Join-Path ([IO.Path]::GetTempPath()) "hermium-check-ram"
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
$clips = Join-Path $work "clips"
New-Item -ItemType Directory -Force "$work\Hermium", "$work\local", $clips | Out-Null
$settings = [pscustomobject]@{}
if (Test-Path "$env:APPDATA\Hermium\settings.json") {
    $settings = Get-Content "$env:APPDATA\Hermium\settings.json" -Raw | ConvertFrom-Json
}
# Record without a game running, save clips here, and shrink to Discord's free size.
$settings | Add-Member -NotePropertyName game_detection -NotePropertyValue $false -Force
$settings | Add-Member -NotePropertyName output_folder -NotePropertyValue $clips -Force
$settings | Add-Member -NotePropertyName upload_limit_mb -NotePropertyValue 20 -Force
$settings | Add-Member -NotePropertyName storage_limit_gb -NotePropertyValue 0 -Force
$settings | Add-Member -NotePropertyName show_popups -NotePropertyValue $false -Force
$settings | ConvertTo-Json | Set-Content "$work\Hermium\settings.json" -Encoding utf8

# A big, busy video to shrink: 30 seconds of 1080p60 noise, about 75 MB. Made before Hermium
# starts, so it doesn't count.
Write-Host "Making a test video to shrink..."
$big = Join-Path $work "big.mp4"
$source = @("-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=60:d=30,noise=alls=40:allf=t", "-f", "lavfi", "-i", "sine=440:d=30")
foreach ($encoder in "h264_nvenc", "h264_mf") {
    & ffmpeg -nostdin -v error -y @source -pix_fmt yuv420p -c:v $encoder -b:v 20M -c:a aac $big 2>$null
    if ($LASTEXITCODE -eq 0) { break }
}
if (-not (Test-Path $big)) {
    Write-Host "FAIL: could not make the test video. Is FFmpeg installed?" -ForegroundColor Red
    exit 1
}

# Hermium gets the temporary folders, so a second copy of its buffer and log never mixes with yours.
$oldAppData, $oldLocalAppData, $oldCuda = $env:APPDATA, $env:LOCALAPPDATA, $env:CUDA_VISIBLE_DEVICES
$env:APPDATA = $work
$env:LOCALAPPDATA = Join-Path $work "local"
if ($Processor) { $env:CUDA_VISIBLE_DEVICES = "-1" } # NVIDIA's encoder then finds no card
$moments = @()
$problems = @()
# At every start, Hermium adds, changes or removes its entry in the list of apps that start with
# Windows. The test copy would point it at this build, or remove it, so it is put back afterwards.
$runKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run"
$startup = (Get-ItemProperty $runKey -Name Hermium -ErrorAction SilentlyContinue).Hermium
try {
    $hermium = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden
} finally {
    $env:APPDATA, $env:LOCALAPPDATA, $env:CUDA_VISIBLE_DEVICES = $oldAppData, $oldLocalAppData, $oldCuda
}
$id = $hermium.Id
$buffer = Join-Path $work "local\Hermium\buffer\segments.txt"
$log = Join-Path $work "local\Hermium\hermium.log"
try {
    [MovingSquare]::ShowAll()
    [HermiumMeter]::Start($id)

    $moments += "Starting a recording"
    [HermiumMeter]::Moment($moments[-1])
    if (-not (Wait-Until { Test-Path $buffer } 30)) { throw "Hermium did not start recording." }

    $moments += "Recording"
    [HermiumMeter]::Moment($moments[-1])
    Write-Host "Recording for $Seconds seconds..."
    Start-Sleep -Seconds $Seconds
    if ($hermium.HasExited) { throw "Hermium stopped while recording." }

    $moments += "Saving a clip"
    [HermiumMeter]::Moment($moments[-1])
    [HermiumMeter]::Ask($id, $SAVE_CLIP)
    if (-not (Wait-Until { (Get-ChildItem $clips -Recurse -Filter *.mp4).Count -ge 1 -and [HermiumMeter]::Children($id, "ffmpeg") -eq 1 } 30)) {
        throw "No clip was saved."
    }

    $moments += "Shrinking a clip while recording"
    [HermiumMeter]::Moment($moments[-1])
    $copy = Join-Path $clips "clip-9999999999.mp4"
    Copy-Item $big $copy
    (Get-Item $copy).LastWriteTime = Get-Date # the newest clip, so it is the one that is shrunk
    [HermiumMeter]::Ask($id, $SHRINK_CLIP)
    # Shrinking can take a few tries, so wait for the line in the log that says it is done, and
    # for its FFmpeg to be gone, so it doesn't count for the next moment.
    $done = { (Test-Path $log) -and (Select-String -Path $log -Pattern "Ready to share:|is already under|Not shrunk:" -Quiet) }
    if (-not (Wait-Until { (& $done) -and [HermiumMeter]::Children($id, "ffmpeg") -eq 1 } 180)) {
        throw "Shrinking the clip did not end."
    }
    if (Select-String -Path $log -Pattern "Not shrunk:" -Quiet) { throw "The clip was not shrunk." }

    $moments += "Settings window open while recording"
    [HermiumMeter]::Moment($moments[-1])
    [HermiumMeter]::Ask($id, $OPEN_SETTINGS)
    $window = $null
    $opened = Wait-Until {
        $script:window = Get-CimInstance Win32_Process -Filter "ParentProcessId=$id AND Name='hermium.exe'" |
            ForEach-Object { Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue } |
            Where-Object { $_.MainWindowTitle -eq "Hermium settings" }
        [bool]$script:window
    } 15
    if (-not $opened) { throw "The settings window did not open." }
    Start-Sleep -Seconds 3 # long enough for it to settle and give memory back
    $window.CloseMainWindow() | Out-Null
    [HermiumMeter]::Moment("")
    if ($hermium.HasExited) { throw "Hermium stopped." }
} catch {
    $problems += $_.Exception.Message
} finally {
    [HermiumMeter]::Stop()
    [MovingSquare]::HideAll()
    # Stop FFmpeg first, then Hermium.
    Get-CimInstance Win32_Process -Filter "ParentProcessId=$id" |
        ForEach-Object { Stop-Process -Id $_.ProcessId -ErrorAction SilentlyContinue }
    Stop-Process -Id $id -ErrorAction SilentlyContinue
    $hermium.WaitForExit(5000) | Out-Null
    if ($null -eq $startup) {
        Remove-ItemProperty $runKey -Name Hermium -ErrorAction SilentlyContinue
    } else {
        Set-ItemProperty $runKey -Name Hermium -Value $startup
    }
}

Write-Host ""
Write-Host ("Highest memory of Hermium and everything it started ({0:N0} looks):" -f [HermiumMeter]::Looks)
$highest = 0
foreach ($moment in $moments) {
    $mb = [HermiumMeter]::Peak($moment)
    if ($mb -lt 0) { continue }
    $highest = [math]::Max($highest, $mb)
    $color = if ($mb -gt $LimitMB) { "Red" } else { "Gray" }
    Write-Host ("  {0,-38} {1,4:N0} MB   ({2})" -f $moment, $mb, [HermiumMeter]::Parts($moment)) -ForegroundColor $color
}
Write-Host ("Highest: {0:N0} MB (limit {1} MB)" -f $highest, $LimitMB)

if ($problems) {
    if (Test-Path $log) { Write-Host "`nThe end of Hermium's log:"; Get-Content $log -Tail 15 }
    Write-Host "FAIL: $($problems -join ' ')" -ForegroundColor Red
    exit 1
}
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
if ($highest -gt $LimitMB) {
    Write-Host "FAIL: Hermium uses more than $LimitMB MB." -ForegroundColor Red
    exit 1
}
Write-Host "OK: Hermium is under the limit." -ForegroundColor Green
