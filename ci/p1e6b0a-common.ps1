# Kindora P1E.6B.0A - shared helpers of the agent identity and endurance
# scripts. Dot-sourced; the caller sets $BinDir, $Fixture and $WorkName first.
# Same helpers as ci/p1e6b0-surface-process.ps1 (kept standalone there).
#
# The scripts only touch processes they started (and their surface children,
# identified by executable path inside the test directories), the test service
# and the window those processes own.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
$ErrorActionPreference = 'Stop'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$agentExe = Join-Path $dir 'kindora-agent.exe'
$helper = Join-Path $dir 'kindora-helper.exe'
$control = Join-Path $dir 'kindora-dev-restriction.json'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$db = Join-Path $dataDir 'kindora.db'
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$Fixture = (Resolve-Path $Fixture).Path
$BinDir = (Resolve-Path $BinDir).Path
$work = Join-Path $env:TEMP ("kindora-" + $WorkName + "-" + $PID)
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'
$dirSddl = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)'
$fileSddl = 'O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)'
$windowClass = 'KindoraRestrictionSurfaceDev'
$deadlineMs = 10000
$conhost = Join-Path $env:SystemRoot 'System32\conhost.exe'
$tag = 'p1d-windows-test.1'
$zipName = 'Kindora-P1D-Windows-x64.zip'
$zipSha = '1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9'
$started = New-Object System.Collections.Generic.List[System.Diagnostics.Process]
$measures = New-Object System.Collections.Generic.List[string]
$script:failed = $true
$script:injected = $false

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class KdSurface {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowW(string cls, string title);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] static extern int GetWindowLong(IntPtr h, int index);
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern int GetSystemMetrics(int index);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool FreeConsole();
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool AttachConsole(uint pid);
    [DllImport("kernel32.dll")] static extern IntPtr GetConsoleWindow();
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("kernel32.dll", SetLastError = true)] static extern IntPtr OpenProcess(uint access, bool inherit, uint pid);
    [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool OpenProcessToken(IntPtr p, uint access, out IntPtr token);
    [DllImport("advapi32.dll", SetLastError = true)] static extern bool GetTokenInformation(IntPtr token, int cls, out int info, int len, out int ret);
    [DllImport("ntdll.dll")] static extern int NtSuspendProcess(IntPtr p);
    [DllImport("ntdll.dll")] static extern int NtResumeProcess(IntPtr p);
    [DllImport("user32.dll")] static extern IntPtr SendMessageTimeoutW(IntPtr h, uint m, IntPtr w, IntPtr l, uint flags, uint ms, out IntPtr result);
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(POINT p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr h, uint flags);
    [DllImport("user32.dll")] static extern bool IsHungAppWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool EndTask(IntPtr h, bool shutdown, bool force);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int cx, int cy, uint flags);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] static extern bool SystemParametersInfoW(uint action, uint param, out RECT rect, uint winIni);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(IntPtr h, System.Text.StringBuilder s, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, System.Text.StringBuilder l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageW(IntPtr h, uint m, IntPtr w, string l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowExW(IntPtr parent, IntPtr after, string cls, string title);
    // "left top right bottom" of the window, or "".
    public static string Rect(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return ""; }
        RECT r; GetWindowRect(h, out r);
        return r.Left + " " + r.Top + " " + r.Right + " " + r.Bottom;
    }
    // "left top right bottom" of the PRIMARY monitor's work area (screen minus taskbar).
    public static string WorkArea() {
        RECT r; SystemParametersInfoW(0x0030, 0, out r, 0);
        return r.Left + " " + r.Top + " " + r.Right + " " + r.Bottom;
    }
    // Process id of the top-level window that is on top at a screen point.
    public static uint PidAt(int x, int y) {
        POINT p; p.X = x; p.Y = y;
        IntPtr h = WindowFromPoint(p);
        if (h == IntPtr.Zero) { return 0; }
        IntPtr root = GetAncestor(h, 2);
        uint pid; GetWindowThreadProcessId(root == IntPtr.Zero ? h : root, out pid); return pid;
    }
    // Class name of the top-level window on top at a screen point.
    public static string ClassAt(int x, int y) {
        POINT p; p.X = x; p.Y = y;
        IntPtr h = WindowFromPoint(p);
        if (h == IntPtr.Zero) { return ""; }
        IntPtr root = GetAncestor(h, 2);
        var sb = new System.Text.StringBuilder(256);
        GetClassNameW(root == IntPtr.Zero ? h : root, sb, 256); return sb.ToString();
    }
    public static uint ForegroundPid() {
        IntPtr h = GetForegroundWindow();
        if (h == IntPtr.Zero) { return 0; }
        uint pid; GetWindowThreadProcessId(h, out pid); return pid;
    }
    // What Windows itself says about the window: 1 hung, 0 answering, -1 no window.
    public static int Hung(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return -1; }
        return IsHungAppWindow(h) ? 1 : 0;
    }
    // The system call behind "End task" / closing a not responding window.
    public static bool EndTaskOf(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return false; }
        return EndTask(h, false, true);
    }
    // Moves a main window of another process over a rectangle, above other
    // normal windows, without activating it (HWND_TOP, SWP_NOACTIVATE).
    public static bool PlaceOver(long hwnd, int x, int y, int cx, int cy) {
        return SetWindowPos(new IntPtr(hwnd), IntPtr.Zero, x, y, cx, cy, 0x0010);
    }
    public static bool Foreground(long hwnd) { return SetForegroundWindow(new IntPtr(hwnd)); }
    // Text of the edit control of a classic Notepad window ("" if none).
    public static string EditText(long hwnd) {
        IntPtr e = FindWindowExW(new IntPtr(hwnd), IntPtr.Zero, "Edit", null);
        if (e == IntPtr.Zero) { return null; }
        var sb = new System.Text.StringBuilder(4096);
        SendMessageW(e, 0x000D, new IntPtr(4096), sb); return sb.ToString();
    }
    public static bool SetEditText(long hwnd, string text) {
        IntPtr e = FindWindowExW(new IntPtr(hwnd), IntPtr.Zero, "Edit", null);
        if (e == IntPtr.Zero) { return false; }
        SendMessageW(e, 0x000C, IntPtr.Zero, text); return true;
    }
    // Window handle as a number (0 = no window): the same number = the same window.
    public static long Handle(string cls) { return FindWindowW(cls, null).ToInt64(); }
    // Asks the window's message loop to answer (WM_NULL). Milliseconds it took,
    // or -1 when it did not answer within the timeout (a hung UI thread).
    public static int Responds(string cls, uint timeoutMs) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return -1; }
        var sw = System.Diagnostics.Stopwatch.StartNew();
        IntPtr r;
        IntPtr ok = SendMessageTimeoutW(h, 0, IntPtr.Zero, IntPtr.Zero, 2, timeoutMs, out r);
        return ok == IntPtr.Zero ? -1 : (int)sw.ElapsedMilliseconds;
    }
    // Process id owning the VISIBLE surface window, or 0.
    public static uint VisibleOwner(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero || !IsWindowVisible(h)) { return 0; }
        uint pid; GetWindowThreadProcessId(h, out pid); return pid;
    }
    public static bool Exists(string cls) { return FindWindowW(cls, null) != IntPtr.Zero; }
    // "left top right bottom;..." of EVERY visible window of the class, sorted
    // by position (P1E.6B.2: one window per monitor).
    public static string AllRects(string cls) {
        var rows = new System.Collections.Generic.List<System.Collections.Generic.KeyValuePair<long, string>>();
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowExW(IntPtr.Zero, h, cls, null)) != IntPtr.Zero) {
            if (!IsWindowVisible(h)) { continue; }
            RECT r; GetWindowRect(h, out r);
            rows.Add(new System.Collections.Generic.KeyValuePair<long, string>(((long)r.Left << 20) + r.Top, r.Left + " " + r.Top + " " + r.Right + " " + r.Bottom));
        }
        rows.Sort((a, b) => a.Key.CompareTo(b.Key));
        var parts = new System.Collections.Generic.List<string>();
        foreach (var kv in rows) { parts.Add(kv.Value); }
        return string.Join(";", parts.ToArray());
    }
    // "width height screenW screenH exStyle style isForeground"
    public static string Describe(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return ""; }
        RECT r; GetWindowRect(h, out r);
        return (r.Right - r.Left) + " " + (r.Bottom - r.Top) + " " + GetSystemMetrics(0) + " " + GetSystemMetrics(1) + " " +
            GetWindowLong(h, -20) + " " + GetWindowLong(h, -16) + " " + (GetForegroundWindow() == h ? 1 : 0);
    }
    // What a user does: asks the window to close.
    public static bool PostClose(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero) { return false; }
        return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }
    // Posts WM_CLOSE to the console window of a process (-> CTRL_CLOSE_EVENT).
    public static bool CloseConsoleOf(uint pid) {
        FreeConsole();
        if (!AttachConsole(pid)) { return false; }
        IntPtr h = GetConsoleWindow();
        FreeConsole();
        if (h == IntPtr.Zero) { return false; }
        return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }
    // 1 elevated, 0 not elevated, -1 unknown.
    public static int Elevated(uint pid) {
        IntPtr p = OpenProcess(0x1000, false, pid);
        if (p == IntPtr.Zero) { return -1; }
        IntPtr t;
        if (!OpenProcessToken(p, 8, out t)) { CloseHandle(p); return -1; }
        int e; int n;
        bool ok = GetTokenInformation(t, 20, out e, 4, out n);
        CloseHandle(t); CloseHandle(p);
        return ok ? (e != 0 ? 1 : 0) : -1;
    }
    // Freezes / thaws EVERY thread of one process (a hung process).
    public static bool Suspend(uint pid) {
        IntPtr p = OpenProcess(0x0800, false, pid);
        if (p == IntPtr.Zero) { return false; }
        int s = NtSuspendProcess(p); CloseHandle(p); return s == 0;
    }
    public static bool Resume(uint pid) {
        IntPtr p = OpenProcess(0x0800, false, pid);
        if (p == IntPtr.Zero) { return false; }
        int s = NtResumeProcess(p); CloseHandle(p); return s == 0;
    }
}
'@

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}
function Now-Ms { return [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds() }
function Wait-Until([scriptblock]$cond, [int]$ms, [string]$what, [int]$stepMs = 100) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if (& $cond) { return $sw.ElapsedMilliseconds }
        Start-Sleep -Milliseconds $stepMs
    }
    throw "TIMEOUT ($ms ms): $what"
}
function Measure-Note([string]$text) {
    $measures.Add($text)
    Write-Host "MEASURE: $text"
}
function Get-AgentLog {
    if (Test-Path $agentLog) { return @(Get-Content $agentLog) }
    return @()
}
function Get-Events([string]$kind) {
    return @(Get-AgentLog | Where-Object { $_ -match ("event=screen_time kind=" + $kind + " ") })
}
function Ts([string]$line) {
    if ($line -match '^ts_ms=(\d+) ') { return [int64]$Matches[1] }
    return [int64]0
}
# Last agent event of a kind matching a regex (waits for it).
function Wait-Event([string]$kind, [string]$detailRegex, [int]$ms) {
    $script:hit = @()
    $null = Wait-Until { $script:hit = @(Get-Events $kind | Where-Object { $_ -match $detailRegex }); $script:hit.Count -ge 1 } $ms "$kind /$detailRegex/" 250
    Write-Host ("OK: agent {0}: {1}" -f $kind, $script:hit[-1])
    return $script:hit[-1]
}
function Set-BinPath([string]$flags) {
    $bin = '\"' + $agentExe + '\" service' + $flags
    & sc.exe config $svc binPath= $bin | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc config failed ($LASTEXITCODE)" }
    $qc = sc.exe qc $svc | Out-String
    if (-not $qc.Contains('kindora-agent.exe" service' + $flags)) { throw "binPath not applied: $qc" }
}
function Start-Agent {
    $before = @(Get-AgentLog | Where-Object { $_ -match 'event=listening ' }).Count
    sc.exe start $svc | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc start failed ($LASTEXITCODE)" }
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'service Running' 250
    $null = Wait-Until { @(Get-AgentLog | Where-Object { $_ -match 'event=listening ' }).Count -gt $before } 20000 'pipe listening' 250
    $null = Wait-Until { @(Get-Events 'AGENT_START').Count -gt $script:starts } 20000 'AGENT_START event' 250
    $script:starts = @(Get-Events 'AGENT_START').Count
    $last = @(Get-Events 'AGENT_START')[-1]
    if ($last -notmatch 'persistent=true') { throw "agent store is not persistent: $last" }
}
function Stop-Agent {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    }
}
function Inspect([string]$path) {
    $scratch = Join-Path $work ([Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $scratch | Out-Null
    try {
        foreach ($suffix in @('', '-wal', '-shm')) {
            if (Test-Path -LiteralPath ($path + $suffix)) { Copy-Item -LiteralPath ($path + $suffix) -Destination $scratch }
        }
        $out = (& $Fixture inspect (Join-Path $scratch (Split-Path $path -Leaf)) | Out-String).Trim()
        if ($LASTEXITCODE -ne 0) { throw "inspect failed: $out" }
        return $out
    }
    finally { Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue }
}
function Write-Control([string]$json) {
    [System.IO.File]::WriteAllText($control, $json, (New-Object System.Text.UTF8Encoding($false)))
    $acl = New-Object System.Security.AccessControl.FileSecurity
    $acl.SetSecurityDescriptorSddlForm($fileSddl, $sections)
    [System.IO.File]::SetAccessControl($control, $acl)
}
function Apply-Json([int]$id, [int]$secs) {
    return '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":' + $id + ',"duration_secs":' + $secs + '}'
}
function Release-Json([int]$id) {
    return '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"release","request_id":' + $id + '}'
}
function Invoke-Helper([string]$cmd) {
    $out = (& $helper $cmd | Out-String).Trim()
    return @{ Code = $LASTEXITCODE; Text = $out }
}
function Get-RestrictionState {
    $q = Invoke-Helper 'restriction'
    if ($q.Code -ne 0) { return "ERROR($($q.Code))" }
    return ($q.Text | ConvertFrom-Json).payload.state
}


# ---- the background helper (supervisor) and its surface process ------------
$script:hp = $null
$script:hlog = $null
$script:slog = $null
$stallUi = Join-Path $work 'stall-ui.flag'
# While this file exists the DEV flag watcher thread of the surface process is
# stuck (a slow or frozen file system); the UI must not care.
$stallDiag = Join-Path $work 'stall-diag.flag'
function Get-HelperLog {
    if ($script:hlog -and (Test-Path $script:hlog)) { return @(Get-Content $script:hlog) }
    return @()
}
function Get-ChildLog {
    if ($script:slog -and (Test-Path $script:slog)) { return @(Get-Content $script:slog) }
    return @()
}
# Events of the supervisor (helper log) / of the surface process (its own log).
function Get-Sup([string]$name, [string]$regex = '') {
    return @(Get-HelperLog | Where-Object { $_ -match ("event=" + $name + "( |$)") -and $_ -match $regex })
}
function Get-Surface([string]$name, [string]$regex = '') {
    return @(Get-ChildLog | Where-Object { $_ -match ("event=" + $name + "( |$)") -and $_ -match $regex })
}
function Use-Logs([string]$name) {
    $script:hlog = Join-Path $work "$name.log"
    $script:slog = Join-Path $work "$name.surface.log"
}
# Extra helper arguments of the calling script (for example the full-size flag).
if (-not (Test-Path variable:script:surfaceExtraArgs)) { $script:surfaceExtraArgs = @() }
function Start-SurfaceHelper([string]$name) {
    Use-Logs $name
    $args_ = @('activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"",
        '--dev-restriction-surface', '--dev-surface-stall-ui', "`"$stallUi`"", '--dev-surface-stall-diag', "`"$stallDiag`"") + $script:surfaceExtraArgs
    $script:hp = Start-Process -FilePath $helper -ArgumentList $args_ -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work "$name.stderr.txt")
    $started.Add($script:hp)
    $null = $script:hp.Handle
    $null = Wait-Until { @(Get-Sup 'supervisor_started').Count -ge 1 } 15000 "helper $name started its supervisor"
    Write-Host "helper $name pid=$($script:hp.Id) session=$($script:hp.SessionId) log=$($script:hlog)"
}
# Surface processes of OUR install directory (the script never looks at others).
function Get-SurfaceProcs {
    return @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $helper -and $_.CommandLine -match '\.exe"? +surface( |$)' })
}
# Pid of the surface process the supervisor started last (from its log).
function Get-SurfacePid {
    $l = @(Get-Sup 'surface_process_started')
    if ($l.Count -eq 0) { return [uint32]0 }
    if ($l[-1] -match ' pid=(\d+) ') { return [uint32]$Matches[1] }
    return [uint32]0
}
function Test-Alive([uint32]$id) {
    if ($id -eq 0) { return $false }
    return ($null -ne (Get-Process -Id $id -ErrorAction SilentlyContinue))
}
# True when the surface window is visible AND owned by the surface process our
# supervisor started (never by the helper itself).
function Test-Window {
    $owner = [KdSurface]::VisibleOwner($windowClass)
    return ($owner -ne 0 -and $owner -eq (Get-SurfacePid))
}
function Wait-Window([bool]$want, [int]$ms, [string]$what) {
    return Wait-Until { (Test-Window) -eq $want } $ms $what 50
}
function Assert-NothingFor([int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ([KdSurface]::Exists($windowClass)) { throw "FAILED: $what (a surface window exists)" }
        Start-Sleep -Milliseconds 100
    }
    $procs = @(Get-SurfaceProcs)
    if ($procs.Count -ne 0) { throw "FAILED: $what (surface process pid $($procs[0].ProcessId) exists)" }
    Write-Host "OK: $what (no surface window and no surface process for $ms ms)"
}
function Open-Surface([int]$id, [int]$secs) {
    $shownBefore = @(Get-Surface 'surface_shown').Count
    Write-Control (Apply-Json $id $secs)
    $applied = Wait-Event 'RESTRICTION_APPLIED' "request_id=$id " 20000
    $null = Wait-Window $true 12000 "window opens for request $id"
    $null = Wait-Until { @(Get-Surface 'surface_shown').Count -gt $shownBefore } 5000 'surface_shown logged'
    $shown = @(Get-Surface 'surface_shown')[-1]
    $delay = (Ts $shown) - (Ts $applied)
    Write-Host "OK: window opened for request $id, $delay ms after the agent applied it (surface pid $(Get-SurfacePid)): $shown"
    return $delay
}
# A process that lived at least 10 s counts as stable: the supervisor then
# restarts it after the short delay again.
function Wait-Stable { Start-Sleep -Seconds 11 }
function Get-ScreenTime {
    $q = Invoke-Helper 'screen-time'
    if ($q.Code -ne 0) { throw "screen-time failed ($($q.Code)): $($q.Text)" }
    return ($q.Text | ConvertFrom-Json).payload
}
function Get-TotalSecs($st) {
    return [int64]$st.today.active_secs + [int64]$st.today.idle_secs + [int64]$st.today.locked_secs + [int64]$st.today.suspended_secs + [int64]$st.today.unknown_secs
}
# The helper is still THE reporter and its reports are current.
function Assert-Reporting([string]$when) {
    $st = Get-ScreenTime
    Assert-True ($st.measurement.source -eq 'SESSION_HELPER' -and $st.measurement.reporter.pid -eq $script:hp.Id -and $st.measurement.reporter.kind -eq 'BACKGROUND_MANUAL' -and $st.measurement.last_report_age_ms -lt 5000) "$when`: the agent measures from the background helper (reporter pid $($st.measurement.reporter.pid), last report $($st.measurement.last_report_age_ms) ms ago)"
    return $st
}
function Last-Exit {
    $l = @(Get-HelperLog | Where-Object { $_ -match 'event=(surface_process_exited|surface_process_killed) ' })
    if ($l.Count -eq 0) { return '' }
    return $l[-1]
}
function Sample([string]$label) {
    $h = Get-Process -Id $script:hp.Id
    $procs = @(Get-SurfaceProcs)
    $cws = 0
    if ($procs.Count -ge 1) { $c = Get-Process -Id $procs[0].ProcessId -ErrorAction SilentlyContinue; if ($c) { $cws = $c.WorkingSet64 } }
    $all = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $helper }).Count
    Write-Host ("  sample {0}: helper ws={1} KB private={2} KB handles={3} threads={4}; surface processes={5} ws={6} KB; kindora-helper processes={7}" -f $label, [int]($h.WorkingSet64 / 1024), [int]($h.PrivateMemorySize64 / 1024), $h.HandleCount, $h.Threads.Count, $procs.Count, [int]($cws / 1024), $all)
    return @{ Ws = $h.WorkingSet64; Private = $h.PrivateMemorySize64; Handles = $h.HandleCount; Threads = $h.Threads.Count; Surfaces = $procs.Count; All = $all }
}

Add-Type -Namespace KdCi -Name Input -MemberDefinition '[DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, System.UIntPtr e);'
# Simulated user input (CI has no keyboard or mouse): one pixel and back.
function Send-Input {
    [KdCi.Input]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero)
    [KdCi.Input]::mouse_event(1, -1, 0, 0, [UIntPtr]::Zero)
}
# Time-limited OUTSIDE cleanup: a separate process that, after $minutes, thaws
# and ends every process started from the test directories - even when this
# script is stuck or was killed. No test may leave a window behind for good.
function Start-SafetyNet([int]$minutes) {
    $body = @"
Start-Sleep -Seconds $($minutes * 60)
Add-Type -Namespace KdNet -Name Nt -MemberDefinition '[DllImport("ntdll.dll")] public static extern int NtResumeProcess(System.IntPtr p); [DllImport("kernel32.dll")] public static extern System.IntPtr OpenProcess(uint a, bool i, uint pid);'
Get-CimInstance Win32_Process | Where-Object { `$_.ExecutablePath -and (`$_.ExecutablePath.StartsWith('$dir') -or `$_.ExecutablePath.StartsWith('$work')) -and `$_.SessionId -ne 0 } | ForEach-Object {
    `$h = [KdNet.Nt]::OpenProcess(0x0800, `$false, [uint32]`$_.ProcessId); if (`$h -ne [IntPtr]::Zero) { `$null = [KdNet.Nt]::NtResumeProcess(`$h) }
    Stop-Process -Id `$_.ProcessId -Force -ErrorAction SilentlyContinue
}
"@
    $file = Join-Path $env:TEMP ("kindora-safety-net-" + $PID + ".ps1")
    Set-Content -Path $file -Value $body -Encoding ASCII
    $script:safetyNet = Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$file`"" -PassThru -WindowStyle Hidden
    $script:safetyNetFile = $file
    Write-Host "safety net: process $($script:safetyNet.Id) ends every test process after $minutes min at the latest"
}
function Stop-SafetyNet {
    if ($script:safetyNet -and -not $script:safetyNet.HasExited) { Stop-Process -Id $script:safetyNet.Id -Force -ErrorAction SilentlyContinue }
    if ($script:safetyNetFile) { Remove-Item $script:safetyNetFile -Force -ErrorAction SilentlyContinue }
}
# Simulated user input for the whole run (CI has no keyboard or mouse): usage
# time is classified from input. A separate process moves the pointer one pixel
# and back every 2 s.
function Start-InputPump {
    $pump = 'Add-Type -Namespace KdCi -Name Pump -MemberDefinition ''[DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, System.UIntPtr e);''; while ($true) { [KdCi.Pump]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero); [KdCi.Pump]::mouse_event(1, -1, 0, 0, [UIntPtr]::Zero); Start-Sleep -Seconds 2 }'
    $pumpFile = Join-Path $work 'input-pump.ps1'
    Set-Content -Path $pumpFile -Value $pump -Encoding ASCII
    $p = Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$pumpFile`"" -PassThru -WindowStyle Hidden
    $started.Add($p)
}
function Get-AgentPid {
    return [uint32](Get-CimInstance Win32_Service -Filter "Name='$svc'").ProcessId
}
function Install-Kindora {
    $session = (Get-Process -Id $PID).SessionId
    Write-Host "runner: session=$session psversion=$($PSVersionTable.PSVersion)"
    Assert-True ($session -ne 0) 'runner is in an interactive session'
    $script:starts = 0
    New-Item -ItemType Directory $work -Force | Out-Null
    $script:createdData = -not (Test-Path $dataDir)
    Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
    Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'no surface window exists before the test'
    New-Item -ItemType Directory $dir | Out-Null
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm($dirSddl, $sections)
    [System.IO.Directory]::SetAccessControl($dir, $dirAcl)
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'
    # First start without the feature (creates the schema v1 store), then the
    # documented DEV activation with a verified backup.
    Start-Agent
    Stop-Agent
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Agent
    $null = Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=0' 15000
    $agentSession = (Get-Process -Id (Get-AgentPid)).SessionId
    Assert-True ($agentSession -eq 0) "the LocalService agent runs in session 0 (pid $(Get-AgentPid))"
}
function Show-Logs {
    Write-Host '== helper log (last 40 relevant lines) =='
    Get-HelperLog | Where-Object { $_ -match 'supervisor_|surface_|connect|reporter|helper_|agent_server' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    Write-Host '== surface process log (last 30 lines) =='
    Get-ChildLog | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
    Write-Host '== agent log (last 30 relevant lines) =='
    Get-AgentLog | Where-Object { $_ -match 'RESTRICTION|AGENT_ST|REPORTER|client_|error|agent_' } | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
}
# Removes everything the script created. $extra: more cleanup of the caller.
function Remove-Kindora([scriptblock]$extra = $null) {
    $ErrorActionPreference = 'Continue'
    if ($extra) { try { & $extra } catch { Write-Host "cleanup: $_" } }
    # Suspended processes cannot be killed by some tools: thaw ours first.
    foreach ($p in $started) { if (-not $p.HasExited) { $null = [KdSurface]::Resume([uint32]$p.Id); Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($dir) -or $_.ExecutablePath.StartsWith($work)) -and $_.SessionId -ne 0 } | ForEach-Object { $null = [KdSurface]::Resume([uint32]$_.ProcessId); Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    $s = Get-Service $svc -ErrorAction SilentlyContinue
    if ($s) {
        if ($s.Status -ne 'Stopped') { sc.exe stop $svc | Out-Null; Start-Sleep -Seconds 3 }
        sc.exe delete $svc | Out-Null
    }
    Start-Sleep -Milliseconds 800
    Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($dir) -or $_.ExecutablePath.StartsWith($work)) } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 500
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
    if ($script:createdData -and (Test-Path $dataDir)) { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue }
    if (Test-Path $agentLog) { Remove-Item -Force $agentLog -ErrorAction SilentlyContinue }
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
    $leftProcs = @(Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($dir) -or $_.ExecutablePath.StartsWith($work)) }).Count
    $script:clean = ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) -and (-not (Test-Path $dir)) -and (-not (Test-Path $work)) -and (-not [KdSurface]::Exists($windowClass)) -and ($leftProcs -eq 0)
    Write-Host ("cleanup: service present={0} install dir present={1} temp dir present={2} surface window present={3} test processes still running={4} clean={5}" -f ($null -ne (Get-Service $svc -ErrorAction SilentlyContinue)), (Test-Path $dir), (Test-Path $work), [KdSurface]::Exists($windowClass), $leftProcs, $script:clean)
}
