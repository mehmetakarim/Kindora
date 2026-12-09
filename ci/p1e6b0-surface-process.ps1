# Kindora P1E.6B.0 - the restriction surface as a SEPARATE, killable process,
# supervised from outside by the background helper, with a REAL
# NT AUTHORITY\LocalService agent service.
#
#   kindora-helper activity --dev-restriction-surface   (supervisor; no window)
#     \-- kindora-helper surface                         (one diagnostic window)
#
# The window is still the NORMAL-SIZED diagnostic window of E.6A: not full
# screen, not topmost, never takes focus, blocks nothing, installs no hook and
# can be closed by the user. NOTHING here is a usage restriction.
#
# Scenarios (numbers = test plan of the task):
#    1 separate surface process            10 agent stopped -> gone <= 10 s
#    2 no RESTRICTED at start -> nothing   11 agent restarted -> old proof unused
#    3 valid restriction -> window         12 second surface refused
#    4 restriction ends -> process exits   13 unauthorized start refused
#    5 UI thread frozen -> outer watchdog  14 old agent / new helper
#    6 whole process suspended -> killed   15 single reporter rule intact
#    7 surface crashes -> helper goes on   16 helper restart behaviour
#    8 usage measurement continues         17 memory / CPU / process count
#    9 helper dies or freezes -> no        18 a failing test cleans up
#      orphan window (Job Object)             (-InjectFailure)
#
# The script only touches processes it started (and their surface children,
# identified by parent process id AND executable path inside the test install
# directory) and the window those processes own.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [switch]$InjectFailure,
    [int]$SoakSeconds = 120
)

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
$work = Join-Path $env:TEMP ("kindora-p1e6b0-" + $PID)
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
    // Process id owning the VISIBLE surface window, or 0.
    public static uint VisibleOwner(string cls) {
        IntPtr h = FindWindowW(cls, null);
        if (h == IntPtr.Zero || !IsWindowVisible(h)) { return 0; }
        uint pid; GetWindowThreadProcessId(h, out pid); return pid;
    }
    public static bool Exists(string cls) { return FindWindowW(cls, null) != IntPtr.Zero; }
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
function Start-SurfaceHelper([string]$name) {
    Use-Logs $name
    $args_ = @('activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"",
        '--dev-restriction-surface', '--dev-surface-stall-ui', "`"$stallUi`"")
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

$session = (Get-Process -Id $PID).SessionId
Write-Host "runner: session=$session psversion=$($PSVersionTable.PSVersion) injectFailure=$InjectFailure"
Assert-True ($session -ne 0) 'runner is in an interactive session'

$script:starts = 0
New-Item -ItemType Directory $work -Force | Out-Null
$createdData = -not (Test-Path $dataDir)
Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'
Assert-True (-not [KdSurface]::Exists($windowClass)) 'no surface window exists before the test'

try {
    Write-Host '== Install: secure directory, agent + helper, LocalService service with the DEV restriction feature =='
    New-Item -ItemType Directory $dir | Out-Null
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm($dirSddl, $sections)
    [System.IO.Directory]::SetAccessControl($dir, $dirAcl)
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'

    if (-not $InjectFailure) {
        Write-Host '== 14. PUBLISHED P1D agent (old protocol, console process) + new helper with the surface flag: no surface, reporting works =='
        $zip = Join-Path $work $zipName
        [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
        Invoke-WebRequest -Uri "https://github.com/mehmetakarim/Kindora/releases/download/$tag/$zipName" -OutFile $zip -UseBasicParsing
        Assert-True ((Get-FileHash $zip -Algorithm SHA256).Hash.ToLower() -eq $zipSha) 'release zip SHA-256 matches the recorded value'
        $pkg = Join-Path $work 'p1d'
        Expand-Archive $zip -DestinationPath $pkg -Force
        $oldDir = Join-Path $work 'old-agent'
        New-Item -ItemType Directory $oldDir | Out-Null
        Copy-Item (Join-Path $pkg 'kindora-agent.exe') $oldDir
        Copy-Item (Join-Path $BinDir 'kindora-helper.exe') $oldDir
        $oldHelper = Join-Path $oldDir 'kindora-helper.exe'
        $old = Start-Process -FilePath (Join-Path $oldDir 'kindora-agent.exe') -ArgumentList 'console', '--data-dir', ('"' + (Join-Path $oldDir 'data') + '"') -PassThru -NoNewWindow -RedirectStandardError (Join-Path $oldDir 'agent.log')
        $started.Add($old)
        $null = Wait-Until { & $oldHelper ping | Out-Null; $LASTEXITCODE -eq 0 } 20000 'old agent answers PING' 250
        Use-Logs 'old'
        $oh = Start-Process -FilePath $oldHelper -ArgumentList 'activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"", '--dev-restriction-surface' -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'old.stderr.txt')
        $started.Add($oh)
        # Since P1E.6B.0A the surface roles only trust the Kindora agent SERVICE.
        # This old agent is a console process of the user, so the supervisor
        # does not even ask it (the UNSUPPORTED path with the old agent
        # installed as the service is covered by ci/p1e6b0a-agent-identity.ps1).
        $null = Wait-Until { @(Get-Sup 'agent_server_rejected' 'reason=owner_not_local_service').Count -ge 1 } 20000 'supervisor rejected the console agent of the user (not the LocalService service)'
        $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=untrusted:agent_unverified').Count -ge 1 } 20000 'supervisor verdict is untrusted:agent_unverified'
        $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 30000 'new helper is the active usage reporter of the old agent'
        Start-Sleep -Seconds 5
        Assert-True (-not [KdSurface]::Exists($windowClass)) 'old agent: no surface window'
        Assert-True (@(Get-Sup 'surface_process_started').Count -eq 0) 'old agent: the supervisor started no surface process'
        Assert-True (@(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $oldHelper }).Count -eq 1) 'old agent: exactly one helper process (no surface process)'
        Assert-True (@(Get-HelperLog | Where-Object { $_ -match 'event=connection_lost' }).Count -eq 0) 'old agent: the reporting connection was never lost'
        $ost = ((& $oldHelper 'screen-time' | Out-String).Trim() | ConvertFrom-Json).payload
        Assert-True ($ost.measurement.source -eq 'SESSION_HELPER' -and $ost.measurement.reporter.pid -eq $oh.Id) "old agent measures from the new helper (reporter pid $($ost.measurement.reporter.pid))"
        Stop-Process -Id $oh.Id -Force
        $null = $oh.WaitForExit(5000)
        Stop-Process -Id $old.Id -Force
        $null = $old.WaitForExit(5000)
        Start-Sleep -Milliseconds 500
    }

    Write-Host '== 2. Feature on, agent FREE at start: no surface process, no window =='
    # First start without the feature (creates the schema v1 store), then the
    # documented DEV activation with a verified backup.
    Start-Agent
    Stop-Agent
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Agent
    $null = Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=0' 15000
    $agentProc = Get-CimInstance Win32_Service -Filter "Name='$svc'"
    $agentSession = (Get-Process -Id $agentProc.ProcessId).SessionId
    Assert-True ($agentSession -eq 0) "the LocalService agent runs in session 0 (pid $($agentProc.ProcessId))"
    Start-SurfaceHelper 'h1'
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'helper is the active usage reporter'
    Assert-NothingFor 5000 'FREE at start'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 0) 'the supervisor started no surface process'
    $st0 = Assert-Reporting 'before any surface process'
    $acquired0 = @(Get-Events 'REPORTER_ACQUIRED').Count
    Assert-True ($acquired0 -eq 1) 'exactly one reporter was acquired by the agent so far'

    Write-Host '== 1 + 3 + 15. RESTRICTED: a SEPARATE process shows the window; the helper shows none; single reporter =='
    $d = Open-Surface 42 600
    Measure-Note "open delay (agent RESTRICTION_APPLIED -> surface_shown, includes starting the process): $d ms"
    Assert-True ($d -ge 0 -and $d -lt 6000) "window opened within 6 s of the agent applying the restriction ($d ms)"
    $child = Get-SurfacePid
    $owner = [KdSurface]::VisibleOwner($windowClass)
    $procs = @(Get-SurfaceProcs)
    Assert-True ($procs.Count -eq 1 -and $procs[0].ProcessId -eq $child) "exactly one surface process exists (pid $child)"
    Assert-True ($procs[0].ParentProcessId -eq $script:hp.Id) "its parent is the background helper (pid $($script:hp.Id))"
    Assert-True ($owner -eq $child -and $owner -ne $script:hp.Id) "the window belongs to the surface process, not to the helper (owner pid $owner)"
    $cs = (Get-Process -Id $child).SessionId
    Assert-True ($cs -eq $script:hp.SessionId -and $cs -ne 0) "surface process is in the helper's interactive session ($cs), not in session 0"
    Assert-True (@(Get-Process -Name 'kindora-helper' -ErrorAction SilentlyContinue | Where-Object { $_.SessionId -eq 0 }).Count -eq 0) 'no helper or surface process runs in session 0'
    $eh = [KdSurface]::Elevated([uint32]$script:hp.Id); $ec = [KdSurface]::Elevated($child)
    Assert-True ($eh -ge 0 -and $ec -eq $eh) "surface process has the helper's privilege level, nothing more (elevated: helper=$eh surface=$ec)"
    Assert-True (@(Get-Sup 'surface_process_started')[-1] -match 'hello_sent=true bound_to_supervisor=true') 'the process was handed its handshake and bound to the supervisor (Job Object)'
    $desc = [KdSurface]::Describe($windowClass) -split ' '
    Write-Host "window: size=$($desc[0])x$($desc[1]) screen=$($desc[2])x$($desc[3]) exstyle=0x$('{0:X}' -f [int]$desc[4]) style=0x$('{0:X}' -f [int]$desc[5]) foreground=$($desc[6])"
    Assert-True ([int]$desc[0] -eq 520 -and [int]$desc[1] -eq 300) 'window has its normal fixed size (520x300)'
    Assert-True ([int]$desc[0] -lt [int]$desc[2] -and [int]$desc[1] -lt [int]$desc[3]) 'window does not cover the screen'
    Assert-True (([int]$desc[4] -band 0x8) -eq 0) 'window is NOT topmost'
    Assert-True (([int]$desc[4] -band 0x08000000) -ne 0) 'window never activates (WS_EX_NOACTIVATE)'
    Assert-True (([int]$desc[5] -band 0x00C80000) -eq 0x00C80000) 'window has a caption and a close button'
    Assert-True ([int]$desc[6] -eq 0) 'window did not take the foreground'

    if ($InjectFailure) {
        $script:injected = $true
        throw 'INJECTED FAILURE (scenario 18): a helper, a surface process and a window are alive right now'
    }

    $cpuH0 = (Get-Process -Id $script:hp.Id).TotalProcessorTime.TotalMilliseconds
    $cpuC0 = (Get-Process -Id $child).TotalProcessorTime.TotalMilliseconds
    $t0 = Now-Ms
    Start-Sleep -Seconds 10
    $cpuH = (Get-Process -Id $script:hp.Id).TotalProcessorTime.TotalMilliseconds - $cpuH0
    $cpuC = (Get-Process -Id $child).TotalProcessorTime.TotalMilliseconds - $cpuC0
    $wallMs = (Now-Ms) - $t0
    Measure-Note ("CPU while the window is shown ({0} ms): helper {1} ms = {2} %, surface process {3} ms = {4} % of one core" -f $wallMs, [Math]::Round($cpuH), [Math]::Round(100.0 * $cpuH / $wallMs, 2), [Math]::Round($cpuC), [Math]::Round(100.0 * $cpuC / $wallMs, 2))
    Assert-True ((100.0 * ($cpuH + $cpuC) / $wallMs) -lt 5) 'helper and surface process together stay below 5 % of one core'
    Assert-True ((Test-Window) -and (Get-SurfacePid) -eq $child -and @(Get-Sup 'surface_process_started').Count -eq 1) 'same single process and window after 10 s of the same state'
    $st1 = Assert-Reporting 'while the surface process runs'
    Assert-True ($st1.measurement.reporter.since_ms -eq $st0.measurement.reporter.since_ms -and @(Get-Events 'REPORTER_ACQUIRED').Count -eq $acquired0 -and @(Get-Events 'REPORTER_TAKEOVER').Count -eq 0) 'single reporter rule: the surface process did not become or disturb the reporter'
    Assert-True ($st1.measurement.competing_reports -eq $st0.measurement.competing_reports) "the surface process sent no activity report (competing reports still $($st1.measurement.competing_reports))"
    $rp = @(Get-AgentLog | Where-Object { $_ -match 'event=client_connected ' -and $_ -match (" pid=$child ") })
    Assert-True ($rp.Count -eq 1) 'the agent authorized the surface process with the unchanged helper policy (one connection)'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is RESTRICTED'

    Write-Host '== 4. DEV release -> FREE -> the window closes and the surface process EXITS =='
    Write-Control (Release-Json 43)
    $rel = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $null = Wait-Window $false 8000 'window closes after the DEV release'
    $gone = Wait-Until { -not (Test-Alive $child) } 5000 'surface process exits after the window closed' 50
    $null = Wait-Until { @(Get-Surface 'surface_hidden' 'reason=free').Count -ge 1 } 5000 'surface_hidden reason=free logged'
    $d = (Ts (@(Get-Surface 'surface_hidden')[-1])) - (Ts $rel)
    Measure-Note "close delay (agent RESTRICTION_RELEASED -> surface_hidden): $d ms; process gone $gone ms after the window"
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=0 by=itself') 'the surface process ended by itself with exit code 0 (HIDDEN)'
    Assert-NothingFor 4000 'after the restriction ended'

    Write-Host '== 5. UI thread of the surface process frozen -> the OUTER watchdog removes the window =='
    $null = Open-Surface 44 600
    $child = Get-SurfacePid
    Wait-Stable
    $stA = Assert-Reporting 'before the disturbances'
    $tA = Now-Ms
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    $gone = Wait-Window $false $deadlineMs 'window disappears although the UI thread is frozen'
    Remove-Item $stallUi
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Measure-Note "UI thread frozen -> window gone: $gone ms from creating the stall file (limit $deadlineMs ms), by the outer watchdog"
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=ui_stalled') 'the supervisor killed the process because its UI thread did not respond'
    Assert-True (-not (Test-Alive $child)) "the frozen surface process (pid $child) is gone"
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the agent is still RESTRICTED: killing the surface changed nothing on the agent'
    $back = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Assert-True ((Get-SurfacePid) -ne $child) "a NEW process was started (pid $(Get-SurfacePid)) $back ms later"

    Write-Host '== 6. WHOLE surface process suspended (every thread) -> the outer watchdog terminates it =='
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child suspended"
    $gone = Wait-Until { -not (Test-Alive $child) } $deadlineMs 'suspended surface process is terminated' 50
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'its window is gone with it'
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Measure-Note "whole surface process frozen -> terminated and window gone: $gone ms (limit $deadlineMs ms), by the outer watchdog"
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=heartbeat_lost') 'the supervisor killed the process because its heartbeat stopped'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    $null = Wait-Window $true 20000 'a new surface process shows the still valid restriction'

    Write-Host '== 7 + 8. Surface process crashes -> the helper keeps running and usage time keeps growing =='
    $child = Get-SurfacePid
    Wait-Stable
    # Simulated user input (CI has no keyboard or mouse): a one pixel pointer
    # move and back every 2 s, as in the P1.D tests. Only the background helper
    # can report it; the surface process is killed in the middle.
    Add-Type -Namespace KdCi -Name Input -MemberDefinition '[DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, System.UIntPtr e);'
    $s1 = Get-ScreenTime
    $tU = Now-Ms
    for ($i = 0; $i -lt 14; $i++) {
        [KdCi.Input]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero)
        [KdCi.Input]::mouse_event(1, -1, 0, 0, [UIntPtr]::Zero)
        if ($i -eq 3) {
            Stop-Process -Id $child -Force
            $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 3000 'window gone with the crashed process' 20
            Write-Host "  surface process $child killed from outside (crash) while usage is being measured"
        }
        Start-Sleep -Seconds 2
    }
    $s2 = Get-ScreenTime
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=surface_process_exited ' -and $_ -match (" pid=$child ") }).Count -ge 1 } 5000 'supervisor noticed the crash'
    $crash = @(Get-HelperLog | Where-Object { $_ -match 'event=surface_process_exited ' -and $_ -match (" pid=$child ") })[-1]
    Write-Host "  $crash"
    Assert-True ($crash -match 'by=itself' -and $crash -notmatch 'code=0 ') 'the supervisor recorded an abnormal exit it did not cause'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running after the surface process crashed'
    $a1 = [int64]$s1.today.active_secs; $a2 = [int64]$s2.today.active_secs
    $wall = [Math]::Round(((Now-Ms) - $tU) / 1000)
    Measure-Note "usage time across the surface crash: active $a1 -> $a2 s, total $(Get-TotalSecs $s1) -> $(Get-TotalSecs $s2) s in $wall s of wall time (simulated input)"
    Assert-True ($a2 -ge $a1 + 10) "active usage time kept growing while the surface process was killed and replaced ($a1 -> $a2 s)"
    $null = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    $stB = Assert-Reporting 'after a frozen UI, a frozen process and a crash'
    Assert-True ($stB.measurement.reporter.since_ms -eq $st0.measurement.reporter.since_ms) 'the reporter lease was never lost (same lease since the start)'
    Assert-True ($stB.computed_at_ms -gt $stA.computed_at_ms -and (Get-TotalSecs $stB) -ge (Get-TotalSecs $stA)) "accounted time never shrank across the three failures ($(Get-TotalSecs $stA) s -> $(Get-TotalSecs $stB) s)"
    Assert-True (@(Get-HelperLog | Where-Object { $_ -match 'event=connection_lost' }).Count -eq 0 -and @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -eq 1) 'the reporting connection was never lost or re-established'

    Write-Host '== User closes the window -> not reopened for the same restriction; agent unchanged =='
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::PostClose($windowClass)) 'close request sent to the window (what the close button does)'
    $null = Wait-Until { -not (Test-Alive $child) } 5000 'surface process exits after the user closed the window' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=20 by=itself') 'exit code 20 (DISMISSED)'
    Assert-NothingFor 8000 'the dismissed restriction is not shown again'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the agent is still RESTRICTED: closing the window changed nothing on the agent'

    Write-Host '== 13. Unauthorized start of a surface process is refused (agent RESTRICTED, no surface running) =='
    $rogueLog = Join-Path $work 'rogue.log'
    $rogueIn = Join-Path $work 'rogue-stdin.txt'
    $forged = "hello 0123456789abcdef0123456789abcdef`r`nping 0123456789abcdef0123456789abcdef 1`r`nping 0123456789abcdef0123456789abcdef 2`r`n"
    [System.IO.File]::WriteAllText($rogueIn, $forged, (New-Object System.Text.ASCIIEncoding))
    $rogue = Start-Process -FilePath $helper -ArgumentList 'surface', '--log-file', "`"$rogueLog`"" -PassThru -NoNewWindow -RedirectStandardInput $rogueIn -RedirectStandardOutput (Join-Path $work 'rogue.out.txt') -RedirectStandardError (Join-Path $work 'rogue.err.txt')
    $started.Add($rogue)
    $null = $rogue.Handle
    Assert-True ($rogue.WaitForExit(8000)) 'the unsupervised surface process exits on its own'
    Get-Content $rogueLog | ForEach-Object { Write-Host "  $_" }
    Assert-True ($rogue.ExitCode -eq 23) "exit code 23 (UNSUPERVISED) although a well-formed handshake was fed to it (exit=$($rogue.ExitCode))"
    Assert-True (@(Get-Content $rogueLog | Where-Object { $_ -match 'event=surface_refused reason=parent_is_not_kindora_helper' }).Count -eq 1) 'refused because its parent is not the Kindora helper'
    Assert-True (@(Get-Content $rogueLog | Where-Object { $_ -match 'event=surface_(started|shown)' }).Count -eq 0 -and -not [KdSurface]::Exists($windowClass)) 'it created no window and never queried the agent'
    $bridgeTry = Start-Process -FilePath $helper -ArgumentList 'bridge', '--dev-restriction-surface' -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'bridge.err.txt')
    $null = $bridgeTry.Handle
    Assert-True ($bridgeTry.WaitForExit(5000) -and $bridgeTry.ExitCode -eq 2) 'the desktop bridge still refuses the surface flag (exit 2)'

    Write-Host '== 12. A second surface process / a second supervisor is refused while one runs =='
    # The agent accepts a new restriction only after the current one ended.
    $relBefore = @(Get-Events 'RESTRICTION_RELEASED' | Where-Object { $_ -match 'reason=dev_release' }).Count
    Write-Control (Release-Json 45)
    $null = Wait-Until { @(Get-Events 'RESTRICTION_RELEASED' | Where-Object { $_ -match 'reason=dev_release' }).Count -gt $relBefore } 20000 'agent released request 44' 250
    Start-Sleep -Seconds 2
    $null = Open-Surface 46 600
    $child = Get-SurfacePid
    Write-Host 'OK: the next restriction (request 46) is shown again after the user dismissed request 44'
    $second = Start-Process -FilePath $helper -ArgumentList 'surface', '--log-file', "`"$(Join-Path $work 'second.log')`"" -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'second.err.txt')
    $started.Add($second)
    $null = $second.Handle
    Assert-True ($second.WaitForExit(8000) -and $second.ExitCode -eq 24) "second surface process refused with exit code 24 (ALREADY_RUNNING) (exit=$($second.ExitCode))"
    $secondHelper = Start-Process -FilePath $helper -ArgumentList 'activity', '--launch', 'manual', '--log-file', "`"$(Join-Path $work 'second-helper.log')`"", '--dev-restriction-surface' -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'second-helper.err.txt')
    $started.Add($secondHelper)
    $null = $secondHelper.Handle
    Assert-True ($secondHelper.WaitForExit(8000) -and $secondHelper.ExitCode -eq 0) 'second background helper exits at once (already running)'
    Assert-True (@(Get-Content (Join-Path $work 'second-helper.log') | Where-Object { $_ -match 'event=(supervisor_started|surface_process_started)' }).Count -eq 0) 'the second helper started no supervisor and no surface process'
    $procs = @(Get-SurfaceProcs)
    Assert-True ($procs.Count -eq 1 -and $procs[0].ProcessId -eq $child -and (Test-Window)) "still exactly one surface process (pid $child) and its window"

    Write-Host '== 10. Agent stopped while the window is shown -> gone within 10 s =='
    Wait-Stable
    $t0 = Now-Ms
    sc.exe stop $svc | Out-Null
    $gone = Wait-Window $false $deadlineMs 'window disappears after the agent stopped'
    $null = Wait-Until { -not (Test-Alive $child) } 8000 'surface process is gone after the agent stopped' 50
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the end of the process'
    Write-Host "  $(Last-Exit)"
    $stopTs = Ts (@(Get-Events 'AGENT_STOP')[-1])
    $fromLoss = $t0 + $gone - $stopTs
    Measure-Note "agent stop -> window gone: $fromLoss ms after the agent's AGENT_STOP event, $gone ms after 'sc stop' (limit $deadlineMs ms); $(Last-Exit)"
    Assert-True ($fromLoss -le $deadlineMs) "window gone within 10 s of losing the agent ($fromLoss ms)"
    Assert-NothingFor 5000 'while the agent is down'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running while the agent is down'

    Write-Host '== 11. Agent restarted -> the old proof is not used =='
    $startedBefore = @(Get-Sup 'surface_process_started').Count
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed')[-1] -match 'verdict=free' } 20000 'supervisor saw FREE from the restarted agent'
    Assert-NothingFor 8000 'the restarted agent does not bring the old window back'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq $startedBefore) 'no surface process was started after the restart'
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'agent is FREE (request 46 is not replayed)'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 2 } 30000 'helper reports to the restarted agent'

    Write-Host '== 9a. Helper killed while its surface process is FROZEN -> the Job Object removes the window =='
    $null = Open-Surface 47 600
    $child = Get-SurfacePid
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child suspended (it cannot react to anything itself)"
    $t0 = Now-Ms
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } 5000 'frozen surface process and its window disappear with the killed helper' 20
    Measure-Note "helper killed while the surface process was frozen -> process and window gone: $gone ms (only the Job Object can end a frozen process)"
    Assert-True (@(Get-SurfaceProcs).Count -eq 0) 'no orphan surface process'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is still RESTRICTED (killing the helper changed nothing)'

    Write-Host '== 9b. Helper process FROZEN (not dead) -> the surface process leaves by itself =='
    Start-SurfaceHelper 'h2'
    $null = Wait-Window $true 20000 'the new helper shows the still active restriction'
    $child = Get-SurfacePid
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'helper h2 is the reporter'
    Assert-True ([KdSurface]::Suspend([uint32]$script:hp.Id)) "helper $($script:hp.Id) suspended (the outer watchdog itself is frozen)"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'surface process leaves when its supervisor is silent' 50
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    Measure-Note "helper frozen -> surface process and window gone: $gone ms (limit $deadlineMs ms), by the surface process itself"
    $null = Wait-Until { @(Get-Surface 'surface_child_exit' 'reason=supervisor_silent').Count -ge 1 } 5000 'surface process logged why it left'
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 8000 'the resumed supervisor noticed the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'code=22 ') 'exit code 22 (SUPERVISOR_LOST)'
    $null = Wait-Window $true 20000 'after resuming, the helper shows the still valid restriction again'
    Start-Sleep -Seconds 3
    $null = Assert-Reporting 'after the helper was resumed'
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 -and -not [KdSurface]::Exists($windowClass) } 5000 'no surface left after killing helper h2'

    Write-Host '== 16. Helper closed normally (console close) and started again =='
    Use-Logs 'h3'
    $host_ = Start-Process -FilePath $conhost -ArgumentList "`"$helper`" activity --launch manual --interval-ms 1000 --log-file `"$($script:hlog)`" --dev-restriction-surface" -PassThru
    $started.Add($host_)
    $null = Wait-Until { @(Get-Sup 'supervisor_started').Count -ge 1 } 15000 'helper h3 started its supervisor'
    $h = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $helper -and $_.CommandLine -match ' activity ' })
    Assert-True ($h.Count -eq 1) 'exactly one background helper h3'
    $script:hp = Get-Process -Id $h[0].ProcessId
    $null = Wait-Window $true 20000 'helper h3 shows the active restriction'
    $child = Get-SurfacePid
    Start-Sleep -Seconds 3
    $t0 = Now-Ms
    Assert-True ([KdSurface]::CloseConsoleOf([uint32]$script:hp.Id)) 'console close sent to helper h3'
    Assert-True ($script:hp.WaitForExit(10000)) 'helper h3 exited'
    $null = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } 5000 'surface process and window are gone with the closed helper' 20
    Measure-Note "helper closed normally -> surface process and window gone: $((Now-Ms) - $t0) ms after the console close"
    Start-Sleep -Milliseconds 300
    Get-HelperLog | Where-Object { $_ -match 'event=(surface_process_exited|supervisor_stats|supervisor_stopped|helper_stopped|shutdown_requested)' } | ForEach-Object { Write-Host "  $_" }
    Assert-True (@(Get-Sup 'surface_process_exited' 'reason=stopping').Count -eq 1) 'the supervisor ended its surface process while stopping'
    Assert-True (@(Get-Sup 'supervisor_stopped').Count -eq 1 -and @(Get-HelperLog | Where-Object { $_ -match 'event=helper_stopped' }).Count -eq 1) 'clean helper shutdown logged'
    Assert-True (-not (Test-Path ($script:hlog + '.running'))) 'clean exit marker removed'
    Start-SurfaceHelper 'h4'
    $null = Wait-Window $true 20000 'the restarted helper shows the active restriction again'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'the restarted helper is the reporter'

    Write-Host "== 17. Steady state and repeated restrictions for $SoakSeconds s + 4 cycles: memory, handles, threads, process count =="
    Start-Sleep -Seconds 5
    $first = Sample 'start'
    $end = (Get-Date).AddSeconds($SoakSeconds)
    $n = 0
    while ((Get-Date) -lt $end) {
        Start-Sleep -Seconds 15
        $n++
        $s = Sample "steady-$n"
        Assert-True ($s.Surfaces -eq 1 -and $s.All -eq 2) 'steady: exactly one helper and one surface process'
    }
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 1) 'steady: the same surface process the whole time (no restarts)'
    $id = 48
    for ($c = 1; $c -le 4; $c++) {
        Write-Control (Release-Json $id); $id++
        $null = Wait-Window $false 20000 "cycle ${c}: window closes"
        $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 "cycle ${c}: surface process gone"
        $null = Open-Surface $id 600; $id++
        $s = Sample "cycle-$c"
        Assert-True ($s.Surfaces -eq 1 -and $s.All -eq 2) "cycle ${c}: exactly one helper and one surface process"
    }
    $last = Sample 'end'
    $growWs = [int](($last.Private - $first.Private) / 1024)
    Measure-Note ("soak ({0} s steady + 4 apply/release cycles): helper private memory {1} -> {2} KB ({3} KB), handles {4} -> {5}, threads {6} -> {7}; surface processes started in total {8}" -f $SoakSeconds, [int]($first.Private / 1024), [int]($last.Private / 1024), $growWs, $first.Handles, $last.Handles, $first.Threads, $last.Threads, @(Get-Sup 'surface_process_started').Count)
    Assert-True ($growWs -lt 4096) "helper private memory did not grow by 4 MB or more ($growWs KB)"
    Assert-True (($last.Handles - $first.Handles) -lt 40) "helper handle count stays bounded ($($first.Handles) -> $($last.Handles))"
    Assert-True (($last.Threads - $first.Threads) -le 3) "helper thread count stays bounded ($($first.Threads) -> $($last.Threads))"
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 5) 'one process per shown restriction (1 + 4 cycles), no extra restarts'
    $null = Assert-Reporting 'at the end of the soak'

    Write-Host '== Final state =='
    Remove-Item $control -ErrorAction SilentlyContinue
    $null = Wait-Window $false 20000 'window closes when the DEV file is removed'
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match 'outcome=(TooManyErrors|MessageTooLarge)' }).Count -eq 0) 'no helper connection was closed by the agent for errors'
    Assert-True (@(Get-Events 'RESTRICTION_APPLIED').Count -eq 8) 'exactly eight restrictions were applied (42, 44, 46, 47, 49, 51, 53, 55): no helper or surface process applied any'
    Assert-True (-not [KdSurface]::Exists($windowClass) -and @(Get-SurfaceProcs).Count -eq 0) 'no surface window and no surface process is left'
    $script:failed = $false
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Write-Host '== helper log (last 40 relevant lines) =='
    Get-HelperLog | Where-Object { $_ -match 'supervisor_|surface_|connect|reporter|helper_' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    Write-Host '== surface process log (last 30 lines) =='
    Get-ChildLog | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
    Write-Host '== agent log (last 30 relevant lines) =='
    Get-AgentLog | Where-Object { $_ -match 'RESTRICTION|AGENT_ST|REPORTER|client_|error' } | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
    if (-not $script:injected) { throw }
}
finally {
    $ErrorActionPreference = 'Continue'
    # Suspended processes cannot be killed by some tools: thaw ours first.
    foreach ($p in $started) { if (-not $p.HasExited) { $null = [KdSurface]::Resume([uint32]$p.Id); Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    # Helpers started through conhost and surface processes are not in the
    # list; only processes whose executable is inside the test directories.
    Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe' OR Name='kindora-agent.exe'" | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($dir) -or $_.ExecutablePath.StartsWith($work)) -and $_.SessionId -ne 0 } | ForEach-Object { $null = [KdSurface]::Resume([uint32]$_.ProcessId); Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    $s = Get-Service $svc -ErrorAction SilentlyContinue
    if ($s) {
        if ($s.Status -ne 'Stopped') { sc.exe stop $svc | Out-Null; Start-Sleep -Seconds 3 }
        sc.exe delete $svc | Out-Null
    }
    Start-Sleep -Milliseconds 800
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
    if ($createdData -and (Test-Path $dataDir)) { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue }
    if (Test-Path $agentLog) { Remove-Item -Force $agentLog -ErrorAction SilentlyContinue }
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
    $leftProcs = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe' OR Name='kindora-agent.exe'" | Where-Object { $_.ExecutablePath -and ($_.ExecutablePath.StartsWith($dir) -or $_.ExecutablePath.StartsWith($work)) }).Count
    $script:clean = ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) -and (-not (Test-Path $dir)) -and (-not (Test-Path $work)) -and (-not [KdSurface]::Exists($windowClass)) -and ($leftProcs -eq 0)
    Write-Host ("cleanup: service present={0} install dir present={1} temp dir present={2} surface window present={3} test processes still running={4} clean={5}" -f ($null -ne (Get-Service $svc -ErrorAction SilentlyContinue)), (Test-Path $dir), (Test-Path $work), [KdSurface]::Exists($windowClass), $leftProcs, $script:clean)
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
if ($InjectFailure) {
    # Scenario 18: the injected failure must have happened AND left nothing behind.
    if ($script:injected -and $script:clean) { Write-Host 'RESULT: injected failure was cleaned up completely'; exit 77 }
    Write-Host "RESULT: injected=$($script:injected) clean=$($script:clean)"
    exit 1
}
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
