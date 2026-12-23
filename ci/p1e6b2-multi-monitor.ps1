# Kindora P1E.6B.2 - one restriction window PER MONITOR, per-monitor DPI and
# display changes, with a REAL NT AUTHORITY\LocalService agent service, the real
# helper and the real separate surface process.
#
# Every window covers the work area of exactly one monitor. None is topmost,
# none takes the focus, each has a title bar and a close button; no hook, no
# input blocking, no session lock. They exist only behind the separate DEV/CI
# flag --dev-surface-all-monitors. They are NOT a usage restriction.
#
# WHAT IS REAL AND WHAT IS SIMULATED
#   The runner has ONE virtual display. The monitor layout is therefore given
#   to the surface process through the DEV/CI flag --dev-surface-display-file:
#   the "monitors" are parts of the real work area. Windows, processes, the
#   agent, the watchdogs and all timings are real. Real here as well: a change
#   of the work area (SPI_SETWORKAREA) and, when the runner allows it, a change
#   of the display resolution. NOT real: a second physical monitor, plugging
#   and unplugging, a real change of the display scale. Those are listed as
#   NOT RUN and never counted as passed.
#
# Test numbers = the list of the task:
#    1  single-monitor mode still works             2  two monitors
#    3  different DPI scales                         4  monitor added / removed
#    5  primary monitor changed                      6  resolution changed
#    7  windows are repositioned                     8  every window is released
#    9  surface process crashes                     10  agent / helper connection lost
#   11  no false watchdog kills                     12  usage time keeps growing
#
# A separate time-limited process ends every test process even if this script
# hangs: the runner is never left with a window that cannot be removed.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture
)
$WorkName = 'p1e6b2-multi'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
Add-Type -AssemblyName System.Windows.Forms

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class KdMulti {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct DEVMODE {
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmDeviceName;
        public short dmSpecVersion, dmDriverVersion, dmSize, dmDriverExtra;
        public int dmFields, dmPositionX, dmPositionY, dmDisplayOrientation, dmDisplayFixedOutput;
        public short dmColor, dmDuplex, dmYResolution, dmTTOption, dmCollate;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 32)] public string dmFormName;
        public short dmLogPixels;
        public int dmBitsPerPel, dmPelsWidth, dmPelsHeight, dmDisplayFlags, dmDisplayFrequency;
        public int dmICMMethod, dmICMIntent, dmMediaType, dmDitherType, dmReserved1, dmReserved2, dmPanningWidth, dmPanningHeight;
    }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
    [DllImport("user32.dll", SetLastError = true)] static extern bool SystemParametersInfoW(uint action, uint param, ref RECT rect, uint winIni);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern bool EnumDisplaySettingsW(string dev, int mode, ref DEVMODE dm);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int ChangeDisplaySettingsExW(string dev, ref DEVMODE dm, IntPtr hwnd, uint flags, IntPtr lparam);
    // Every top-level window of the class owned by the process, sorted by
    // position: "hwnd left top right bottom visible exStyle style foreground;..."
    public static string Windows(string cls, uint pid) {
        var rows = new List<KeyValuePair<long, string>>();
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowExW(IntPtr.Zero, h, cls, null)) != IntPtr.Zero) {
            uint owner; GetWindowThreadProcessId(h, out owner);
            if (pid != 0 && owner != pid) { continue; }
            RECT r; GetWindowRect(h, out r);
            string row = h.ToInt64() + " " + r.Left + " " + r.Top + " " + r.Right + " " + r.Bottom + " " + (IsWindowVisible(h) ? 1 : 0) + " " +
                GetWindowLong(h, -20) + " " + GetWindowLong(h, -16) + " " + (GetForegroundWindow() == h ? 1 : 0);
            rows.Add(new KeyValuePair<long, string>(((long)r.Left << 20) + r.Top, row));
        }
        rows.Sort((a, b) => a.Key.CompareTo(b.Key));
        var parts = new List<string>();
        foreach (var kv in rows) { parts.Add(kv.Value); }
        return string.Join(";", parts.ToArray());
    }
    public static bool PostCloseTo(long hwnd) { return PostMessage(new IntPtr(hwnd), 0x0010, IntPtr.Zero, IntPtr.Zero); }
    // Milliseconds the window's message loop needed to answer, or -1.
    public static int RespondsTo(long hwnd, uint timeoutMs) {
        var sw = System.Diagnostics.Stopwatch.StartNew();
        IntPtr r;
        IntPtr ok = SendMessageTimeoutW(new IntPtr(hwnd), 0, IntPtr.Zero, IntPtr.Zero, 2, timeoutMs, out r);
        return ok == IntPtr.Zero ? -1 : (int)sw.ElapsedMilliseconds;
    }
    public static int MonitorCount() { return GetSystemMetrics(80); }
    // Sets the work area of the primary monitor and tells every window.
    public static bool SetWorkArea(int l, int t, int r, int b) {
        RECT rc; rc.Left = l; rc.Top = t; rc.Right = r; rc.Bottom = b;
        return SystemParametersInfoW(0x002F, 0, ref rc, 2);
    }
    static DEVMODE NewMode() { var dm = new DEVMODE(); dm.dmSize = (short)Marshal.SizeOf(typeof(DEVMODE)); return dm; }
    // "width height bits frequency" of the current display mode ("" = unknown).
    public static string CurrentMode() {
        var dm = NewMode();
        if (!EnumDisplaySettingsW(null, -1, ref dm)) { return ""; }
        return dm.dmPelsWidth + " " + dm.dmPelsHeight + " " + dm.dmBitsPerPel + " " + dm.dmDisplayFrequency;
    }
    // Distinct "width height" pairs the display driver offers.
    public static string Modes() {
        var seen = new List<string>();
        var dm = NewMode();
        for (int i = 0; EnumDisplaySettingsW(null, i, ref dm); i++) {
            string m = dm.dmPelsWidth + " " + dm.dmPelsHeight;
            if (!seen.Contains(m)) { seen.Add(m); }
        }
        return string.Join(";", seen.ToArray());
    }
    // Switches the display mode for this session only (nothing is saved).
    // 0 = changed; any other value = the driver refused; -99 = no such mode.
    public static int SetMode(int w, int h) {
        var cur = NewMode();
        if (!EnumDisplaySettingsW(null, -1, ref cur)) { return -98; }
        var dm = NewMode();
        var best = NewMode(); bool found = false;
        for (int i = 0; EnumDisplaySettingsW(null, i, ref dm); i++) {
            if (dm.dmPelsWidth != w || dm.dmPelsHeight != h) { continue; }
            if (!found || (dm.dmBitsPerPel == cur.dmBitsPerPel && best.dmBitsPerPel != cur.dmBitsPerPel)) { best = dm; found = true; }
        }
        if (!found) { return -99; }
        return ChangeDisplaySettingsExW(null, ref best, IntPtr.Zero, 0, IntPtr.Zero);
    }
}
'@

function Usage-Begin { return @{ St = (Get-ScreenTime); At = (Now-Ms) } }
function Usage-End($b, [string]$label, [bool]$strict) {
    $st = Get-ScreenTime
    $wall = [int][Math]::Round(((Now-Ms) - $b.At) / 1000)
    $grew = (Get-TotalSecs $st) - (Get-TotalSecs $b.St)
    $active = [int64]$st.today.active_secs - [int64]$b.St.today.active_secs
    Measure-Note "usage time, ${label}: all states +$grew s (active +$active s) in $wall s of wall time; reporter pid $($st.measurement.reporter.pid), last report $($st.measurement.last_report_age_ms) ms ago"
    if ($strict -and $grew -ge 0) {
        Assert-True ([Math]::Abs($grew - $wall) -le 5) "${label}: accounted time matches the clock ($grew s of $wall s)"
        Assert-True ($st.measurement.reporter.pid -eq $script:hp.Id -and $st.measurement.reporter.since_ms -eq $b.St.measurement.reporter.since_ms) "${label}: the helper is still the single reporter with the same lease"
    }
}
function Spawn-Count { return @(Get-Sup 'surface_process_started').Count }
function Kill-Count { return @(Get-Sup 'surface_process_killed').Count }
function Exit-Count { return @(Get-HelperLog | Where-Object { $_ -match 'event=(surface_process_exited|surface_process_killed) ' }).Count }
function Parse-Rect([string]$r) {
    $p = $r.Split(' ') | ForEach-Object { [int]$_ }
    return @{ L = $p[0]; T = $p[1]; R = $p[2]; B = $p[3]; W = $p[2] - $p[0]; H = $p[3] - $p[1] }
}
function Rect-Text($r) { return "$($r.L),$($r.T) $($r.W)x$($r.H)" }
# A part of a rectangle: from/to in percent of its width.
function Slice($a, [int]$from, [int]$to) {
    $l = $a.L + [int][Math]::Floor($a.W * $from / 100)
    $r = $a.L + [int][Math]::Floor($a.W * $to / 100)
    return @{ L = $l; T = $a.T; R = $r; B = $a.B; W = $r - $l; H = $a.H }
}
function Shrink($a, [int]$top, [int]$bottom) {
    return @{ L = $a.L; T = $a.T + $top; R = $a.R; B = $a.B - $bottom; W = $a.W; H = $a.H - $top - $bottom }
}
# The windows of the surface process our supervisor started.
function Get-Wins {
    $child = Get-SurfacePid
    if ($child -eq 0) { return @() }
    $text = [KdMulti]::Windows($windowClass, $child)
    if ($text -eq '') { return @() }
    return @($text.Split(';') | ForEach-Object {
            $p = $_.Split(' ')
            @{ H = [int64]$p[0]; L = [int]$p[1]; T = [int]$p[2]; R = [int]$p[3]; B = [int]$p[4]; W = [int]$p[3] - [int]$p[1]; Ht = [int]$p[4] - [int]$p[2]; Vis = $p[5]; Ex = [int]$p[6]; Style = [int]$p[7]; Fg = $p[8] }
        })
}
function Wins-Text { return (@(Get-Wins | ForEach-Object { "$($_.L),$($_.T) $($_.W)x$($_.Ht)" }) -join ' | ') }
# True when the visible windows are exactly these rectangles (left to right).
function Test-Layout($rects) {
    $w = @(Get-Wins)
    if ($w.Count -ne @($rects).Count) { return $false }
    $want = @($rects | Sort-Object { $_.L }, { $_.T })
    for ($i = 0; $i -lt $w.Count; $i++) {
        if ($w[$i].Vis -ne '1' -or $w[$i].L -ne $want[$i].L -or $w[$i].T -ne $want[$i].T -or $w[$i].R -ne $want[$i].R -or $w[$i].B -ne $want[$i].B) { return $false }
    }
    return $true
}
function Wait-Layout($rects, [string]$what, [int]$ms = 8000) {
    try { return Wait-Until { Test-Layout $rects } $ms $what 25 }
    catch { Write-Host "  windows now: $(Wins-Text)"; throw }
}
function Assert-Harmless([string]$when) {
    foreach ($w in @(Get-Wins)) {
        Assert-True (($w.Ex -band 0x8) -eq 0) "${when}: window at $($w.L),$($w.T) is not topmost (exStyle=0x$($w.Ex.ToString('x')))"
        Assert-True (($w.Ex -band 0x08000000) -ne 0 -and $w.Fg -eq '0') "${when}: window at $($w.L),$($w.T) cannot take the focus and is not the foreground window"
        Assert-True (($w.Style -band 0x00C00000) -eq 0x00C00000 -and ($w.Style -band 0x00080000) -ne 0 -and ($w.Style -band 0x80000000) -eq 0) "${when}: window at $($w.L),$($w.T) has a title bar and a close button (style=0x$($w.Style.ToString('x')))"
        Assert-True ([KdMulti]::RespondsTo($w.H, 1000) -ge 0) "${when}: the message loop of the window at $($w.L),$($w.T) answers"
    }
}
# Monitor layout of the simulation: rows of @{ Name; Rect; Dpi; Primary }.
$displays = Join-Path $work 'displays.txt'
function Write-Displays($rows) {
    $lines = @()
    if (@($rows).Count -eq 0) { $lines += 'none' }
    foreach ($m in @($rows)) {
        $line = "$($m.Name) $($m.Rect.L) $($m.Rect.T) $($m.Rect.W) $($m.Rect.H) $($m.Dpi)"
        if ($m.Primary) { $line += ' primary' }
        $lines += $line
    }
    $tmp = "$displays.tmp"
    [System.IO.File]::WriteAllText($tmp, (($lines -join "`n") + "`n"), (New-Object System.Text.ASCIIEncoding))
    for ($i = 0; $i -lt 50; $i++) {
        try { Move-Item -Path $tmp -Destination $displays -Force -ErrorAction Stop; return }
        catch { Start-Sleep -Milliseconds 20 }
    }
    throw 'could not write the display file'
}
function Mon([string]$name, $rect, [int]$dpi, [bool]$primary) { return @{ Name = $name; Rect = $rect; Dpi = $dpi; Primary = $primary } }
function Layout-Lines { return @(Get-Surface 'surface_layout') }
# The layout lines are written by another thread shortly after the windows moved.
function Wait-LayoutLine([string]$regex, [string]$what) {
    $null = Wait-Until { @(Layout-Lines).Count -ge 1 -and @(Layout-Lines)[-1] -match $regex } 5000 $what 50
    return @(Layout-Lines)[-1]
}
function Helper-Exit([string[]]$helperArgs, [string]$name) {
    $p = Start-Process -FilePath $helper -ArgumentList $helperArgs -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work "$name.err.txt") -RedirectStandardOutput (Join-Path $work "$name.out.txt")
    $started.Add($p)
    $null = $p.Handle
    if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force; return -999 }
    return $p.ExitCode
}

$notRun = New-Object System.Collections.Generic.List[string]
$modeBefore = ''
$areaBefore = $null
try {
    Start-SafetyNet 40
    Write-Host '== Install =='
    Install-Kindora
    Start-InputPump
    $area = Parse-Rect ([KdSurface]::WorkArea())
    $areaBefore = $area
    $modeBefore = [KdMulti]::CurrentMode()
    $realCount = [KdMulti]::MonitorCount()
    $desc0 = "primary work area $(Rect-Text $area); real monitors: $realCount; display mode: $modeBefore; modes offered: $([KdMulti]::Modes())"
    Write-Host "runner: $desc0"
    Measure-Note "runner: $desc0"
    $a = Slice $area 0 60
    $b = Slice $area 60 100
    $two = @((Mon 'SIM1' $a 120 $true), (Mon 'SIM2' $b 96 $false))

    Write-Host '== The new flags are refused everywhere except activity + --dev-restriction-surface =='
    $c = Helper-Exit @('activity', '--launch', 'manual', '--dev-surface-all-monitors') 'flag-alone'
    Assert-True ($c -eq 2) "activity with --dev-surface-all-monitors but without --dev-restriction-surface is refused (exit $c)"
    $c = Helper-Exit @('activity', '--launch', 'manual', '--dev-surface-display-file', "`"$displays`"") 'file-alone'
    Assert-True ($c -eq 2) "activity with --dev-surface-display-file but without --dev-restriction-surface is refused (exit $c)"
    $c = Helper-Exit @('bridge', '--dev-surface-all-monitors') 'flag-bridge'
    Assert-True ($c -eq 2) "the desktop bridge refuses the all-monitors flag (exit $c)"

    Write-Host '== 1. Single-monitor mode (--dev-surface-full-size) on two monitors: ONE window, on the primary monitor =='
    Write-Displays $two
    $script:surfaceExtraArgs = @('--dev-surface-full-size', '--dev-surface-display-file', "`"$displays`"")
    Start-SurfaceHelper 'single'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the helper as its reporter' 250
    $null = Open-Surface 500 900
    $null = Wait-Layout @($a) 'single-monitor mode: one window on the primary monitor'
    Assert-Harmless 'single-monitor mode'
    Assert-True (@(Get-Surface 'surface_started')[-1] -match ' windows=full_primary ') 'the surface process reports windows=full_primary'
    Write-Displays @((Mon 'SIM1' $a 120 $false), (Mon 'SIM2' $b 96 $true))
    $null = Wait-Layout @($b) 'single-monitor mode: the window follows the new primary monitor'
    Assert-True (@(Get-Wins).Count -eq 1) 'still exactly one window'
    Write-Control (Release-Json 501)
    $null = Wait-Window $false 20000 'single-monitor window closes on release'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Stop-Process -Id $script:hp.Id -Force; $null = $script:hp.WaitForExit(5000)
    Measure-Note '1: --dev-surface-full-size with two (simulated) monitors showed one window, on the primary monitor, and moved it when the primary monitor changed'

    Write-Host '== 2 + 3. --dev-surface-all-monitors: one window per monitor, each on its own work area, different DPI =='
    Write-Displays $two
    $script:surfaceExtraArgs = @('--dev-surface-all-monitors', '--dev-surface-display-file', "`"$displays`"")
    Start-SurfaceHelper 'multi'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the helper as its reporter' 250
    $fgBefore = [KdSurface]::ForegroundPid()
    $delay = Open-Surface 502 1800
    $child = Get-SurfacePid
    $null = Wait-Layout @($a, $b) 'two windows, one per monitor'
    Assert-Harmless 'two monitors'
    $w = @(Get-Wins)
    Assert-True ($w[0].R -le $w[1].L) "the windows do not overlap ($(Wins-Text))"
    Assert-True ([KdSurface]::ForegroundPid() -ne $child) "the windows did not take the foreground (foreground pid before $fgBefore, now $([KdSurface]::ForegroundPid()))"
    $shown = @(Get-Surface 'surface_shown')[-1]
    Write-Host "  $shown"
    Assert-True ($shown -match ' windows=2 ' -and $shown -match ' mode=all_monitors ' -and $shown -match ' source=simulated ') 'the surface process reports two windows in all-monitors mode'
    Assert-True ($shown -match 'layout=SIM1:[-0-9,x]+@120;SIM2:[-0-9,x]+@96') 'each window carries the DPI of its monitor (120 = 125 %, 96 = 100 %)'
    $startLine = @(Get-Surface 'surface_started')[-1]
    Assert-True ($startLine -match ' dpi_awareness=per_monitor_v2 ') "the surface process is per-monitor DPI aware ($startLine)"
    Measure-Note "2/3: two windows opened $delay ms after the agent applied the restriction: $(Wins-Text); $shown"
    $notRun.Add('a second physical monitor (the layout was simulated inside the single display of the runner)')
    $notRun.Add('a real display scale of 125 % / 150 % and readable text at those scales (the DPI values were simulated; the runner draws at 100 %)')

    Write-Host '== 4. A monitor is removed and added again: no restart, nothing left behind =='
    Wait-Stable
    $usage = Usage-Begin
    $spawned = Spawn-Count; $exits = Exit-Count; $kills = Kill-Count
    $firstHandle = $w[0].H
    $t0 = Now-Ms
    Write-Displays @((Mon 'SIM1' $area 120 $true))
    $null = Wait-Layout @($area) 'the window of the removed monitor is gone; the other covers its monitor'
    $gone = (Now-Ms) - $t0
    Assert-True (@(Get-Wins)[0].H -eq $firstHandle) 'the remaining window is the same window (moved, not recreated)'
    $t0 = Now-Ms
    Write-Displays $two
    $null = Wait-Layout @($a, $b) 'the second monitor is back: two windows again'
    $back = (Now-Ms) - $t0
    Assert-True (@(Get-Wins)[0].H -eq $firstHandle -and (Get-SurfacePid) -eq $child -and (Spawn-Count) -eq $spawned) "same surface process ($child), no restart"
    Measure-Note "4: monitor removed -> its window gone after $gone ms; monitor added -> window shown after $back ms; surface process $child kept running"
    $notRun.Add('unplugging and plugging a real monitor cable / dock')

    Write-Host '== 5. The primary monitor changes =='
    $t0 = Now-Ms
    Write-Displays @((Mon 'SIM2' $a 96 $true), (Mon 'SIM1' $b 120 $false))
    $null = Wait-Until { (Test-Layout @($a, $b)) -and @(Get-Wins)[1].H -eq $firstHandle } 8000 'the windows followed their monitors after the primary monitor changed' 25
    Measure-Note "5: primary monitor changed -> windows followed their monitors after $((Now-Ms) - $t0) ms: $(Wins-Text)"
    Write-Displays $two
    $null = Wait-Until { (Test-Layout @($a, $b)) -and @(Get-Wins)[0].H -eq $firstHandle } 8000 'back to the first layout' 25
    $notRun.Add('changing the main display in Windows Settings with two real monitors')

    Write-Host '== 6 + 7 (simulated). Resolution, scale and taskbar size change: the windows are repositioned =='
    $a2 = Shrink (Slice $area 0 70) 0 40
    $b2 = Shrink (Slice $area 70 100) 24 0
    $t0 = Now-Ms
    Write-Displays @((Mon 'SIM1' $a2 144 $true), (Mon 'SIM2' $b2 120 $false))
    $null = Wait-Layout @($a2, $b2) 'windows follow the new work areas'
    $moved = (Now-Ms) - $t0
    Assert-Harmless 'after the layout change'
    $line = Wait-LayoutLine '@144;' 'surface_layout logged'
    Write-Host "  $line"
    Assert-True ($line -match ' moved=2 ' -and $line -match 'SIM1:[-0-9,x]+@144;SIM2:[-0-9,x]+@120') 'both windows were moved and carry the new DPI (144 = 150 %, 120 = 125 %)'
    Assert-True ((Get-SurfacePid) -eq $child -and (Spawn-Count) -eq $spawned) 'same surface process, no restart'
    Measure-Note "6/7 (simulated resolution + scale + work area): windows repositioned after $moved ms: $(Wins-Text)"

    Write-Host '== 7 (real). The work area of the real monitor changes (what a taskbar of another size does) =='
    Remove-Item $displays
    $null = Wait-Layout @($area) 'without the simulation file the real monitor is used: one window on its work area'
    $line = Wait-LayoutLine ' source=windows ' 'the layout now comes from Windows'
    Write-Host "  $line"
    $smaller = Shrink $area 0 60
    $t0 = Now-Ms
    if ([KdMulti]::SetWorkArea($smaller.L, $smaller.T, $smaller.R, $smaller.B) -and ([KdSurface]::WorkArea()) -eq "$($smaller.L) $($smaller.T) $($smaller.R) $($smaller.B)") {
        $null = Wait-Layout @($smaller) 'the window follows the smaller real work area'
        $moved = (Now-Ms) - $t0
        $line = Wait-LayoutLine ("layout=DISPLAY\d+:$($smaller.L),$($smaller.T),$($smaller.W)x$($smaller.H)@") 'the new work area is in the layout log'
        Write-Host "  $line"
        Assert-True ($line -match ' reason=(setting_change|display_change) ') 'the change was noticed through the Windows notification, not by the periodic check'
        Assert-True ([KdMulti]::SetWorkArea($area.L, $area.T, $area.R, $area.B)) 'work area restored'
        $null = Wait-Layout @($area) 'the window follows the restored work area'
        Measure-Note "7 (REAL work area change, WM_SETTINGCHANGE): window repositioned after $moved ms; $line"
    }
    else {
        $notRun.Add("a real change of the work area (SPI_SETWORKAREA was not accepted by the runner; work area now $([KdSurface]::WorkArea()))")
    }
    $notRun.Add('moving or resizing the real taskbar, an auto-hidden taskbar, a taskbar on each of two monitors')

    Write-Host '== 6 (real). The resolution of the real display changes =='
    $cur = $modeBefore.Split(' ')
    $other = @([KdMulti]::Modes().Split(';') | Where-Object { $_ -ne '' -and $_ -ne "$($cur[0]) $($cur[1])" } | ForEach-Object { $p = $_.Split(' '); @{ W = [int]$p[0]; H = [int]$p[1] } } | Where-Object { $_.W -ge 800 -and $_.H -ge 600 })
    $changed = $false
    if ($modeBefore -ne '' -and $other.Count -ge 1) {
        $target = $other[0]
        $t0 = Now-Ms
        $rc = [KdMulti]::SetMode($target.W, $target.H)
        if ($rc -eq 0) {
            $changed = $true
            $null = Wait-Until { ([KdMulti]::CurrentMode()).StartsWith("$($target.W) $($target.H) ") } 5000 'the display reports the new mode'
            Start-Sleep -Milliseconds 300
            $newArea = Parse-Rect ([KdSurface]::WorkArea())
            $null = Wait-Layout @($newArea) "the window follows the new resolution $($target.W)x$($target.H)" 10000
            $moved = (Now-Ms) - $t0
            $line = Wait-LayoutLine ("layout=DISPLAY\d+:$($newArea.L),$($newArea.T),$($newArea.W)x$($newArea.H)@") 'the new resolution is in the layout log'
            Write-Host "  $line"
            Assert-True ($line -match ' reason=(display_change|setting_change|dpi_change) ') 'the change was noticed through the Windows notification, not by the periodic check'
            Assert-Harmless 'after the real resolution change'
            Assert-True ((Get-SurfacePid) -eq $child -and (Spawn-Count) -eq $spawned) 'same surface process, no restart'
            Measure-Note "6 (REAL resolution change $($cur[0])x$($cur[1]) -> $($target.W)x$($target.H), WM_DISPLAYCHANGE): window covers the new work area $(Rect-Text $newArea) after $moved ms; $line"
            $back = [KdMulti]::SetMode([int]$cur[0], [int]$cur[1])
            Assert-True ($back -eq 0) "display mode restored (code $back)"
            Start-Sleep -Milliseconds 500
            $area2 = Parse-Rect ([KdSurface]::WorkArea())
            $null = Wait-Layout @($area2) 'the window follows the restored resolution' 10000
            Assert-True ($area2.W -eq $area.W -and $area2.H -eq $area.H) "the work area is as before ($(Rect-Text $area2))"
        }
        else {
            $notRun.Add("a real resolution change (the display driver of the runner refused $($target.W)x$($target.H), code $rc)")
        }
    }
    else {
        $notRun.Add("a real resolution change (the runner offers no other display mode: $([KdMulti]::Modes()))")
    }
    Write-Displays $two
    $null = Wait-Layout @($a, $b) 'simulation back: two windows'

    Write-Host '== 11 + 12. No false watchdog kill and unbroken usage time across all layout changes =='
    for ($i = 0; $i -lt 10; $i++) {
        $cut = 30 + ($i % 4) * 10
        $x = Slice $area 0 $cut; $y = Slice $area $cut 100
        $dpi = @(96, 120, 144)[$i % 3]
        Write-Displays @((Mon 'SIM1' $x $dpi $true), (Mon 'SIM2' $y 96 $false))
        $null = Wait-Layout @($x, $y) "layout change $i"
    }
    Write-Displays $two
    $null = Wait-Layout @($a, $b) 'first layout again'
    # The surface process writes its counters every 30 s.
    $statsBefore = @(Get-Surface 'surface_stats').Count
    $null = Wait-Until { @(Get-Surface 'surface_stats').Count -gt $statsBefore } 45000 'the surface process logged its counters' 500
    $stats = @(Get-Surface 'surface_stats')[-1]
    Write-Host "  $stats"
    Assert-True ((Get-SurfacePid) -eq $child -and (Spawn-Count) -eq $spawned -and (Exit-Count) -eq $exits -and (Kill-Count) -eq $kills) "the same surface process ($child) lived through every layout change: no exit, no kill"
    Assert-True (@(Get-Surface 'surface_watchdog').Count -eq 0) 'the inner watchdog of the surface process never acted'
    Assert-True ($stats -match 'ui_gaps_le250_le500_le1000_le3000_gt3000=\d+/\d+/\d+/0/0 ') 'no UI step gap above 1 s'
    Assert-True ($stats -match ' open_windows=2 ' -and $stats -match ' windows_created=1 ' -and $stats -match ' windows_closed=0 ') 'one surface, two windows, never closed'
    $changes = 0; if ($stats -match ' layout_changes=(\d+) ') { $changes = [int]$Matches[1] }
    Assert-True ($changes -ge 20) "the layout was changed $changes times in this surface process"
    Measure-Note "11: $changes layout changes in one surface process (pid $child): 0 exits, 0 kills, 0 watchdog actions; $stats"
    Usage-End $usage 'all layout changes (monitor removed/added, primary, resolution, scale, work area)' $true

    Write-Host '== 8a. The user closes ONE of the two windows -> both are gone, not reopened for the same restriction =='
    $spawned = Spawn-Count
    $w = @(Get-Wins)
    $t0 = Now-Ms
    Assert-True ([KdMulti]::PostCloseTo($w[1].H)) 'close request sent to the window on the second monitor (what its close button does)'
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'every window is gone after the user closed one' 20
    $gone = (Now-Ms) - $t0
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=20 by=itself') 'exit code 20 (DISMISSED)'
    Assert-NothingFor 8000 'the dismissed restriction is not shown again on any monitor'
    Assert-True ((Spawn-Count) -eq $spawned -and (Get-RestrictionState) -eq 'RESTRICTED') 'no new surface process; the agent is still RESTRICTED'
    Measure-Note "8a (user closed one of two windows): every window gone after $gone ms; not shown again for 8 s"
    Write-Control (Release-Json 503)
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'agent released request 502' 250
    Start-Sleep -Seconds 2

    Write-Host '== 8b. The restriction ends by itself (time over) -> every window is removed =='
    $null = Open-Surface 504 20
    $null = Wait-Layout @($a, $b) 'two windows for the short restriction'
    $ap = @(Get-Events 'RESTRICTION_APPLIED' | Where-Object { $_ -match 'request_id=504 ' })[-1]
    $deadline = [int64]0
    if ($ap -match 'hard_deadline_wall_ms=(\d+)') { $deadline = [int64]$Matches[1] }
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 40000 'every window closes when the time is over' 50
    $goneAt = Now-Ms
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 10000 'agent is FREE' 250
    Measure-Note "8b (two windows, time over -> FREE): all windows gone $($goneAt - $deadline) ms after the deadline of the restriction"
    Assert-True (($goneAt - $deadline) -le $deadlineMs) 'removed within 10 s of the end of the restriction'
    Assert-NothingFor 6000 'after the restriction ended'

    Write-Host '== 8c. DEV release -> every window is removed and does not come back =='
    $null = Open-Surface 505 900
    $null = Wait-Layout @($a, $b) 'two windows'
    Wait-Stable
    $u = Usage-Begin
    $spawned = Spawn-Count
    $t0 = Now-Ms
    Write-Control (Release-Json 506)
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 20000 'every window closes on release' 50
    $gone = (Now-Ms) - $t0
    Measure-Note "8c (two windows, DEV release): all windows gone $gone ms after writing the release file (the agent polls the file every 5 s)"
    Assert-True ($gone -le $deadlineMs) 'removed within 10 s of the release'
    Assert-NothingFor 8000 'after the release'
    Assert-True ((Spawn-Count) -eq $spawned) 'no surface process was started after the release'
    Usage-End $u 'DEV release with two windows' $true

    Write-Host '== UI really stalled while two windows are shown -> the outer watchdog removes both =='
    $null = Open-Surface 507 900
    $null = Wait-Layout @($a, $b) 'two windows'
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $w = @(Get-Wins)
    $t0 = Now-Ms
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    Start-Sleep -Milliseconds 600
    $hung0 = [KdMulti]::RespondsTo($w[0].H, 500); $hung1 = [KdMulti]::RespondsTo($w[1].H, 500)
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } $deadlineMs 'both windows disappear although their UI thread is stalled' 50
    $gone = (Now-Ms) - $t0
    while (((Now-Ms) - $t0) -lt 4000) { Start-Sleep -Milliseconds 50 }
    Remove-Item $stallUi
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Assert-True ($hung0 -lt 0 -and $hung1 -lt 0) 'the stall is real: neither window answered'
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=ui_stalled') 'killed because the UI thread did not respond'
    Assert-True ($gone -ge 3000 -and $gone -le $deadlineMs) "removed after the unchanged 3 s threshold and within the limit ($gone ms)"
    $back = Wait-Until { Test-Layout @($a, $b) } 20000 'a new surface process shows the still valid restriction on both monitors' 50
    Measure-Note "UI stalled 4 s with two windows: both gone $gone ms after the stall began (threshold 3000 ms); shown again on both monitors after $back ms more"
    Usage-End $u 'UI stall with two windows' $true

    Write-Host '== Every thread of the surface process frozen (two windows) -> the supervisor removes it =='
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child suspended"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'frozen surface process and both windows are gone' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=heartbeat_lost') 'killed because the heartbeat stopped'
    Measure-Note "whole surface process frozen with two windows: both gone after $gone ms (limit $deadlineMs ms)"
    $null = Wait-Until { Test-Layout @($a, $b) } 20000 'a new surface process shows both windows' 50

    Write-Host '== 9 + 12. The surface process crashes -> both windows gone, shown again, usage time keeps growing =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    Start-Sleep -Seconds 4
    $t0 = Now-Ms
    Stop-Process -Id $child -Force
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 3000 'both windows gone with the crashed process' 20
    $gone = (Now-Ms) - $t0
    $back = Wait-Until { Test-Layout @($a, $b) } 20000 'a new surface process shows both windows' 50
    Start-Sleep -Seconds 6
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    Measure-Note "9 (surface process crashed with two windows): windows gone after $gone ms; both shown again after $back ms more"
    Usage-End $u 'surface process crashed and was replaced' $true

    Write-Host '== 10a. Agent stopped -> every window is removed; agent restarted -> the old state is not used =='
    $child = Get-SurfacePid
    Wait-Stable
    $t0 = Now-Ms
    sc.exe stop $svc | Out-Null
    $gone = Wait-Until { -not [KdSurface]::Exists($windowClass) } $deadlineMs 'every window disappears after the agent stopped' 50
    $null = Wait-Until { -not (Test-Alive $child) } 8000 'surface process gone after the agent stopped' 50
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    $fromLoss = $t0 + $gone - (Ts (@(Get-Events 'AGENT_STOP')[-1]))
    Assert-True ($fromLoss -le $deadlineMs) "removed within 10 s of losing the agent ($fromLoss ms)"
    Assert-NothingFor 5000 'while the agent is down'
    $spawned = Spawn-Count
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed')[-1] -match 'verdict=free' } 20000 'supervisor saw FREE from the restarted agent'
    Assert-NothingFor 8000 'the restarted agent does not bring the old windows back'
    Assert-True ((Spawn-Count) -eq $spawned -and (Get-RestrictionState) -eq 'FREE') 'no surface process after the restart; the agent is FREE'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 30000 'the restarted agent shows the helper as its reporter' 250
    Measure-Note "10a (two windows, agent stopped): all windows gone $fromLoss ms after the agent's AGENT_STOP event; after the restart nothing was shown for 8 s"

    Write-Host '== 10b. Supervisor (helper) FROZEN -> the surface process leaves by itself, with both windows =='
    $null = Open-Surface 508 900
    $null = Wait-Layout @($a, $b) 'two windows'
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend([uint32]$script:hp.Id)) "helper $($script:hp.Id) suspended"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'surface process leaves when its supervisor is silent' 50
    Start-Sleep -Seconds 2
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 8000 'the resumed supervisor noticed the exit'
    Assert-True ((Last-Exit) -match 'code=22 ') 'exit code 22 (SUPERVISOR_LOST)'
    $back = Wait-Until { Test-Layout @($a, $b) } 20000 'after resuming, the helper shows both windows again' 50
    Measure-Note "10b (two windows, supervisor frozen): both gone after $gone ms (limit $deadlineMs ms), by the surface process itself; shown again $back ms after the resume"

    Write-Host '== 10c. Supervisor (helper) ended -> the Job Object removes every window =='
    $child = Get-SurfacePid
    Wait-Stable
    $t0 = Now-Ms
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $null = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } 5000 'surface process and both windows disappear with the ended helper' 20
    $gone = (Now-Ms) - $t0
    Assert-True (@(Get-SurfaceProcs).Count -eq 0) 'no orphan surface process'
    Assert-NothingFor 6000 'without a helper'
    Measure-Note "10c (two windows, supervisor ended): surface process and both windows gone after $gone ms (Job Object)"

    Write-Host '== Final state =='
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True (-not [KdSurface]::Exists($windowClass) -and @(Get-SurfaceProcs).Count -eq 0) 'no surface window and no surface process is left'
    Assert-True ([KdMulti]::CurrentMode() -eq $modeBefore -and ([KdSurface]::WorkArea()) -eq "$($area.L) $($area.T) $($area.R) $($area.B)") 'display mode and work area of the runner are as before'
    $notRun.Add('both the supervisor and the surface process frozen while several windows are shown (see ci/p1e6b1-recovery-gate.ps1 for one window)')
    $notRun.Add('Ctrl+Alt+Del, Alt+Tab, Task Manager and the close button used by a person with windows on two real monitors')
    $notRun.Add('sign-out / switch user / lock / sleep / remote desktop with windows on two monitors')
    $notRun.Add('full-screen applications, a monitor in portrait orientation, monitors above/below each other, more than two real monitors')
    $notRun.Add('a real console session on real hardware (Lenovo: 2560x1600 at 125 % + 1920x1080 at 100 %)')
    $script:failed = $false
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Show-Logs
    throw
}
finally {
    Remove-Item $stallUi, $stallDiag, $displays -ErrorAction SilentlyContinue
    # The runner's display is put back even after a failed run.
    if ($modeBefore -ne '' -and [KdMulti]::CurrentMode() -ne $modeBefore) {
        $m = $modeBefore.Split(' ')
        $null = [KdMulti]::SetMode([int]$m[0], [int]$m[1])
    }
    if ($areaBefore) { $null = [KdMulti]::SetWorkArea($areaBefore.L, $areaBefore.T, $areaBefore.R, $areaBefore.B) }
    Remove-Kindora
    Stop-SafetyNet
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
Write-Host '== NOT RUN (not verifiable on CI; never counted as passed) =='
$notRun | ForEach-Object { Write-Host "NOT RUN: $_" }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
