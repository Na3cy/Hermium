# measure-ram.ps1: measures how much memory and processor a clipping app uses while you play.
#
# It works for any app, so Hermium can be compared with others, like Medal, on the same PC.
# It adds up the memory of the app and every program it started, about every 10 milliseconds,
# and at the end prints the average, the highest moment and which programs used it. It counts
# two numbers, both from Task Manager's Details tab:
#
#   In RAM    the "Memory" column: what the app has in RAM right now. Hermium's 150 MB limit
#             is on this number.
#   Reserved  the "Commit size" column: all the memory the app has asked Windows for. Windows
#             keeps it in RAM or, when RAM runs low, in the page file on disk.
#
# It also counts how much of the whole processor they used, on average. 100% would be every core
# all the time, like "CPU" in Task Manager's Details tab. The work of the graphics card isn't in it.
#
# How to use it (docs/ram.md has the full steps):
#
#   1. Start the app and set it to record (for example 1080p, 60 fps).
#   2. Run this, naming the app and the game:
#        .\scripts\measure-ram.ps1 -App hermium -Game VALORANT-Win64-Shipping
#        .\scripts\measure-ram.ps1 -App Medal -Game VALORANT-Win64-Shipping
#   3. Play. It only counts while the game runs, and stops after -Seconds of game time.
#
# Without -Game it counts right away, for example to measure an app while no game runs.
# App and game are the program names from Task Manager's Details tab, without ".exe".

param(
    [Parameter(Mandatory)][string]$App,  # the app to measure, for example hermium or Medal
    [string]$Game = "",                  # count only while this program runs
    [int]$Seconds = 300                  # how long to count
)

$ErrorActionPreference = "Stop"

# The part that measures. PowerShell itself is too slow to look this often.
Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Threading;

public static class RamMeter {
    [StructLayout(LayoutKind.Sequential)]
    struct Memory {
        public uint Size, PageFaults;
        public UIntPtr PeakWorkingSet, WorkingSet, PeakPagedPool, PagedPool, PeakNonPagedPool,
            NonPagedPool, PagefileUsage, PeakPagefileUsage, PrivateUsage, PrivateWorkingSet, SharedCommit;
    }

    class Program {
        public uint Id, Parent;
        public string Name;
        public IntPtr Handle;
        public ulong Worked; // how much it used the processor until the last look, 0 before the first
    }

    [DllImport("ntdll.dll")] static extern int NtQuerySystemInformation(int kind, IntPtr buffer, int size, out int needed);
    [DllImport("kernel32.dll")] static extern IntPtr OpenProcess(uint access, bool inherit, uint processId);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
    [DllImport("psapi.dll")] static extern bool GetProcessMemoryInfo(IntPtr process, out Memory memory, uint size);

    [DllImport("kernel32.dll")] static extern bool QueryProcessCycleTime(IntPtr process, out ulong cycles);

    static Thread finder, meter;
    static volatile bool running;
    public static volatile bool Counting;
    static string app;
    static readonly object guard = new object();
    static readonly Dictionary<uint, Program> family = new Dictionary<uint, Program>();
    static IntPtr buffer = IntPtr.Zero;
    static int bufferSize = 0;

    // What has been counted so far.
    public static long Looks;
    public static double Now, Total, Peak, TotalReserved, PeakReserved;
    public static string PeakParts = "";
    public static double Worked; // seconds of work, all cores together
    public static double Speed;  // how many cycles a core counts in a second
    static readonly Dictionary<string, double> workByName = new Dictionary<string, double>();
    static readonly Dictionary<string, double> byName = new Dictionary<string, double>();

    // Every program running, from Windows. The numbers are where Windows puts them in 64-bit
    // programs.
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
            var p = new Program { Id = (uint)Marshal.ReadInt64(entry, 0x50), Parent = (uint)Marshal.ReadInt64(entry, 0x58) };
            IntPtr name = Marshal.ReadIntPtr(entry, 0x40);
            p.Name = name == IntPtr.Zero ? "" : Marshal.PtrToStringUni(name, Marshal.ReadInt16(entry, 0x38) / 2);
            if (p.Name.EndsWith(".exe", StringComparison.OrdinalIgnoreCase)) p.Name = p.Name.Substring(0, p.Name.Length - 4);
            all.Add(p);
            int next = Marshal.ReadInt32(entry, 0);
            if (next == 0) break;
            at += next;
        }
        return all;
    }

    // Keeps the list of the app's programs up to date: every program with the app's name, and
    // every program they started (and their children).
    static void Find() {
        var all = All();
        var ids = new HashSet<uint>();
        foreach (var p in all) if (p.Name.Equals(app, StringComparison.OrdinalIgnoreCase)) ids.Add(p.Id);
        bool grew = true;
        while (grew) {
            grew = false;
            foreach (var p in all) if (ids.Contains(p.Parent) && ids.Add(p.Id)) grew = true;
        }
        lock (guard) {
            foreach (var p in all) {
                if (!ids.Contains(p.Id) || family.ContainsKey(p.Id)) continue;
                p.Handle = OpenProcess(0x1000, false, p.Id); // 0x1000: may read how much memory it uses
                if (p.Handle != IntPtr.Zero) family[p.Id] = p;
            }
            foreach (var id in new List<uint>(family.Keys)) {
                if (ids.Contains(id)) continue;
                CloseHandle(family[id].Handle);
                family.Remove(id);
            }
        }
    }

    // Adds the work a program did since the last look. It counts in cycles, the smallest steps of the
    // processor. Windows' count in seconds misses work that only takes a moment, like making one
    // picture of a video.
    static void CountWork(Program p) {
        ulong now;
        if (!QueryProcessCycleTime(p.Handle, out now)) return;
        if (Counting && p.Worked > 0) {
            double seconds = (now - p.Worked) / Speed, v;
            Worked += seconds;
            workByName[p.Name] = (workByName.TryGetValue(p.Name, out v) ? v : 0) + seconds;
        }
        p.Worked = now;
    }

    // Adds up the memory of all of them: the private working set, the number Task Manager shows.
    static void Look() {
        double sum = 0, reserved = 0;
        var names = new Dictionary<string, double>();
        lock (guard) {
            foreach (var p in family.Values) {
                CountWork(p);
                Memory memory;
                if (!GetProcessMemoryInfo(p.Handle, out memory, (uint)Marshal.SizeOf(typeof(Memory)))) continue;
                double mb = memory.PrivateWorkingSet.ToUInt64() / 1048576.0;
                if (mb < 0.5) continue; // it has ended
                sum += mb;
                reserved += memory.PrivateUsage.ToUInt64() / 1048576.0;
                double v;
                names[p.Name] = (names.TryGetValue(p.Name, out v) ? v : 0) + mb;
            }
            Now = sum;
            if (!Counting || sum == 0) return;
            Looks++;
            Total += sum;
            TotalReserved += reserved;
            if (reserved > PeakReserved) PeakReserved = reserved;
            foreach (var n in names) {
                double v;
                byName[n.Key] = (byName.TryGetValue(n.Key, out v) ? v : 0) + n.Value;
            }
            if (sum > Peak) {
                Peak = sum;
                var text = new List<string>();
                foreach (var n in names) text.Add(n.Key + " " + Math.Round(n.Value));
                PeakParts = string.Join(", ", text);
            }
        }
    }

    public static void Start(string name) {
        if (IntPtr.Size != 8) throw new Exception("Run this in 64-bit PowerShell.");
        app = name;
        // PowerShell keeps this class until its window closes, so start from zero every run.
        lock (guard) {
            foreach (var p in family.Values) CloseHandle(p.Handle);
            family.Clear();
            byName.Clear();
            Looks = 0;
            workByName.Clear();
            Now = Total = Peak = TotalReserved = PeakReserved = Worked = 0;
            PeakParts = "";
            Counting = false;
        }
        running = true;
        Find();
        finder = new Thread(() => { while (running) { Find(); Thread.Sleep(500); } }) { IsBackground = true };
        meter = new Thread(() => { while (running) { Look(); Thread.Sleep(10); } }) { IsBackground = true };
        finder.Start();
        meter.Start();
    }

    public static void Stop() {
        running = false;
        if (finder != null) finder.Join();
        if (meter != null) meter.Join();
    }

    // The average of each program, over the time that was counted.
    public static string Averages() {
        return Looks == 0 ? "" : Parts(byName, Looks, 0);
    }

    // How much of the processor each program used, in percent. `seconds` is how long was counted.
    public static string Work(double seconds) {
        return Parts(workByName, seconds * Environment.ProcessorCount / 100, 2);
    }

    static string Parts(Dictionary<string, double> sums, double divide, int digits) {
        lock (guard) {
            var list = new List<KeyValuePair<string, double>>(sums);
            list.Sort((a, b) => b.Value.CompareTo(a.Value));
            var text = new List<string>();
            foreach (var n in list) text.Add(n.Key + " " + Math.Round(n.Value / divide, digits));
            return string.Join(", ", text);
        }
    }
}
"@

function Test-Running($name) { [bool](Get-Process $name -ErrorAction SilentlyContinue) }

if (-not (Test-Running $App)) {
    Write-Host "FAIL: $App is not running. Start it first." -ForegroundColor Red
    exit 1
}

# "~MHz" is the speed at which the processor counts its cycles, also when it runs faster or slower.
[RamMeter]::Speed = 1e6 * (Get-ItemProperty "HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0")."~MHz"
[RamMeter]::Start($App)
$counted = [Diagnostics.Stopwatch]::new()
$said = -1
try {
    if ($Game) { Write-Host "Waiting for $Game to start..." }
    while ($counted.Elapsed.TotalSeconds -lt $Seconds) {
        $playing = (-not $Game) -or (Test-Running $Game)
        if ($playing -and -not $counted.IsRunning) { $counted.Start(); Write-Host "Counting." }
        if (-not $playing -and $counted.IsRunning) { $counted.Stop(); Write-Host "Paused: $Game is not running." }
        [RamMeter]::Counting = $playing
        if (-not (Test-Running $App)) { Write-Host "$App has stopped." -ForegroundColor Yellow; break }
        $mark = [int][Math]::Floor($counted.Elapsed.TotalSeconds / 30)
        if ($counted.IsRunning -and $mark -ne $said) {
            $said = $mark
            "{0:m\:ss}  now {1:N0} MB, highest {2:N0} MB" -f $counted.Elapsed, [RamMeter]::Now, [RamMeter]::Peak | Write-Host
        }
        Start-Sleep -Milliseconds 250
    }
}
finally {
    [RamMeter]::Counting = $false
    [RamMeter]::Stop()
}

if ([RamMeter]::Looks -eq 0) {
    Write-Host "FAIL: nothing was counted." -ForegroundColor Red
    exit 1
}

$average = [RamMeter]::Total / [RamMeter]::Looks
Write-Host ""
Write-Host ("In RAM, {0} over {1:m\:ss}{2}:" -f $App, $counted.Elapsed, $(if ($Game) { " of $Game" } else { "" }))
"  Average  {0,6:N0} MB   ({1})" -f $average, [RamMeter]::Averages() | Write-Host
"  Highest  {0,6:N0} MB   ({1})" -f [RamMeter]::Peak, [RamMeter]::PeakParts | Write-Host
"  Reserved {0,6:N0} MB on average, {1:N0} MB at most" -f ([RamMeter]::TotalReserved / [RamMeter]::Looks), [RamMeter]::PeakReserved | Write-Host
$time = $counted.Elapsed.TotalSeconds
$cpu = [RamMeter]::Worked / $time / [Environment]::ProcessorCount * 100
"  CPU      {0,6:N2} %    ({1})" -f $cpu, [RamMeter]::Work($time) | Write-Host
"  Looks    {0,6:N0}" -f [RamMeter]::Looks | Write-Host
