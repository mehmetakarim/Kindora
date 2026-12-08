# Kindora P1E.6A - restriction surface LIFECYCLE and fail-open, with a REAL
# NT AUTHORITY\LocalService agent service and the real background helper
# (kindora-helper activity --dev-restriction-surface).
#
# Since P1E.6B.0 the window lives in a SEPARATE process (kindora-helper
# surface) that the background helper starts and supervises; the helper itself
# creates no window. The lifecycle scenarios below are unchanged; where the
# process model changed the expectation, the comment says so. The process
# model itself is tested by ci/p1e6b0-surface-process.ps1.
#
# The surface in this phase is a NORMAL-SIZED diagnostic window: not full
# screen, not topmost, never takes focus, blocks nothing, installs no hook and
# can be closed by the user. The script only looks at the window owned by the
# surface process that the helper it started created (window class AND owning
# process id). It touches no other window or process.
#
# Scenarios (numbers = test plan of the task):
#    1 no window at start            11 DEV file removed -> closes
#    2 RESTRICTED -> window opens    12 time expired -> closes
#    3 FREE (DEV release) -> closes  13 helper closed normally -> no window
#    4 DISABLED -> no window         14 helper killed -> no window
#    7 agent stopped -> gone <=10 s  15 no repeated window creation
#    8 agent restarted -> old state  16 UI thread stalled -> outer watchdog
#      not used                      17 query thread stalled -> measured
#                                    18 background usage reporting unaffected
# Not here (a real agent cannot produce them): 5 UNAVAILABLE, 6 UNSUPPORTED,
# 9 stale snapshot, 10 damaged answer - covered with the real window and a
# scripted source by `cargo test -p windows-session --test surface_window`,
# which the workflow runs on Windows.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [string]$SummaryFile = ''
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
$work = Join-Path $env:TEMP ("kindora-p1e6a-" + $PID)
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'
$dirSddl = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)'
$fileSddl = 'O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)'
$windowClass = 'KindoraRestrictionSurfaceDev'
$deadlineMs = 10000
$conhost = Join-Path $env:SystemRoot 'System32\conhost.exe'
$started = New-Object System.Collections.Generic.List[System.Diagnostics.Process]
$measures = New-Object System.Collections.Generic.List[string]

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
    public static IntPtr Find(string cls) { return FindWindowW(cls, null); }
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
    // Posts WM_CLOSE to the console window of a process (-> CTRL_CLOSE_EVENT).
    public static bool CloseConsoleOf(uint pid) {
        FreeConsole();
        if (!AttachConsole(pid)) { return false; }
        IntPtr h = GetConsoleWindow();
        FreeConsole();
        if (h == IntPtr.Zero) { return false; }
        return PostMessage(h, 0x0010, IntPtr.Zero, IntPtr.Zero);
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

# ---- the background helper with the DEV surface ----------------------------
$script:hp = $null
$script:hlog = $null
$script:slog = $null
$stallUi = Join-Path $work 'stall-ui.flag'
$stallQuery = Join-Path $work 'stall-query.flag'
function Get-HelperLog {
    if ($script:hlog -and (Test-Path $script:hlog)) { return @(Get-Content $script:hlog) }
    return @()
}
function Get-ChildLog {
    if ($script:slog -and (Test-Path $script:slog)) { return @(Get-Content $script:slog) }
    return @()
}
# Events of the surface process (its own log, appended by every process the
# supervisor starts) / of the supervisor (helper log).
function Get-Surface([string]$name, [string]$regex = '') {
    return @(Get-ChildLog | Where-Object { $_ -match ("event=" + $name + "( |$)") -and $_ -match $regex })
}
function Get-Sup([string]$name, [string]$regex = '') {
    return @(Get-HelperLog | Where-Object { $_ -match ("event=" + $name + "( |$)") -and $_ -match $regex })
}
function Use-Logs([string]$name) {
    $script:hlog = Join-Path $work "$name.log"
    $script:slog = Join-Path $work "$name.surface.log"
}
function Start-SurfaceHelper([string]$name) {
    Use-Logs $name
    $args_ = @('activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"",
        '--dev-restriction-surface', '--dev-surface-stall-ui', "`"$stallUi`"", '--dev-surface-stall-query', "`"$stallQuery`"")
    $script:hp = Start-Process -FilePath $helper -ArgumentList $args_ -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work "$name.stderr.txt")
    $started.Add($script:hp)
    # Keeps the process handle so that ExitCode is available after it exits.
    $null = $script:hp.Handle
    $null = Wait-Until { @(Get-Sup 'supervisor_started').Count -ge 1 } 15000 "helper $name started its supervisor"
    Write-Host "helper $name pid=$($script:hp.Id) log=$($script:hlog)"
}
# Pid of the surface process the supervisor started last (from its log).
function Get-SurfacePid {
    $l = @(Get-Sup 'surface_process_started')
    if ($l.Count -eq 0) { return [uint32]0 }
    if ($l[-1] -match ' pid=(\d+) ') { return [uint32]$Matches[1] }
    return [uint32]0
}
# True when the surface window is visible and owned by the surface process OUR
# helper started.
function Test-Window {
    if ($null -eq $script:hp) { return $false }
    $owner = [KdSurface]::VisibleOwner($windowClass)
    return ($owner -ne 0 -and $owner -eq (Get-SurfacePid))
}
function Wait-Window([bool]$want, [int]$ms, [string]$what) {
    return Wait-Until { (Test-Window) -eq $want } $ms $what 50
}
function Assert-NoWindowFor([int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ([KdSurface]::Exists($windowClass)) { throw "FAILED: $what (a surface window exists)" }
        Start-Sleep -Milliseconds 100
    }
    Write-Host "OK: $what (no surface window for $ms ms)"
}
# Applies a DEV restriction and waits for the window. Returns delays in ms.
function Open-Surface([int]$id, [int]$secs) {
    $shownBefore = @(Get-Surface 'surface_shown').Count
    Write-Control (Apply-Json $id $secs)
    $applied = Wait-Event 'RESTRICTION_APPLIED' "request_id=$id " 20000
    $null = Wait-Window $true 12000 "window opens for request $id"
    $null = Wait-Until { @(Get-Surface 'surface_shown').Count -gt $shownBefore } 5000 'surface_shown logged'
    $shown = @(Get-Surface 'surface_shown')[-1]
    $delay = (Ts $shown) - (Ts $applied)
    Write-Host "OK: window opened for request $id, $delay ms after the agent applied it: $shown"
    return $delay
}
function Last-Hidden { return @(Get-Surface 'surface_hidden')[-1] }

$session = (Get-Process -Id $PID).SessionId
Write-Host "runner: session=$session psversion=$($PSVersionTable.PSVersion)"
Assert-True ($session -ne 0) 'runner is in an interactive session (a window can be created and the helper is authorized)'

$script:starts = 0
New-Item -ItemType Directory $work -Force | Out-Null
$createdData = -not (Test-Path $dataDir)
Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'
Assert-True (-not [KdSurface]::Exists($windowClass)) 'no surface window exists before the test'

try {
    Write-Host '== Install: secure directory, agent + helper, LocalService service, NO flags =='
    New-Item -ItemType Directory $dir | Out-Null
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm($dirSddl, $sections)
    [System.IO.Directory]::SetAccessControl($dir, $dirAcl)
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'

    Write-Host '== A. Default helper (no surface flag): P1.D behaviour, never a window =='
    Start-Agent
    $plainLog = Join-Path $work 'plain.log'
    $plain = Start-Process -FilePath $helper -ArgumentList 'activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$plainLog`"" -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'plain.stderr.txt')
    $started.Add($plain)
    $null = Wait-Until { (Test-Path $plainLog) -and @(Get-Content $plainLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'default helper is the active reporter'
    Assert-NoWindowFor 3000 'default helper creates no window'
    Assert-True (@(Get-Content $plainLog | Where-Object { $_ -match 'event=(surface_|supervisor_)' }).Count -eq 0) 'default helper logs no surface or supervisor activity at all'
    Stop-Process -Id $plain.Id -Force
    $null = $plain.WaitForExit(5000)

    Write-Host '== 4 + 18. Surface helper against an agent WITHOUT the feature: DISABLED, no window, reporting unaffected =='
    Start-SurfaceHelper 'h1'
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=disabled').Count -ge 1 } 15000 'supervisor saw DISABLED'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'surface helper is the active usage reporter'
    Assert-NoWindowFor 4000 'DISABLED never opens a window'
    $st = (Invoke-Helper 'screen-time').Text | ConvertFrom-Json
    Assert-True ($st.payload.measurement.source -eq 'SESSION_HELPER' -and $st.payload.measurement.reporter.kind -eq 'BACKGROUND_MANUAL' -and $st.payload.measurement.reporter.pid -eq $script:hp.Id) "agent measures from the background helper (reporter pid $($st.payload.measurement.reporter.pid))"

    Write-Host '== 1. Feature on, FREE: still no window =='
    Stop-Agent
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Agent
    $null = Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=0' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE after the agent restart'
    Assert-NoWindowFor 4000 'FREE never opens a window'
    Assert-True (@(Get-Surface 'surface_shown').Count -eq 0 -and @(Get-Sup 'surface_process_started').Count -eq 0) 'no window and no surface process was ever created so far'

    Write-Host '== 2 + 15. RESTRICTED: the window opens once; it is a harmless diagnostic window =='
    $d = Open-Surface 42 600
    Measure-Note "open delay (agent RESTRICTION_APPLIED -> surface_shown): $d ms"
    Assert-True ($d -ge 0 -and $d -lt 6000) "window opened within 6 s of the agent applying the restriction, process start included ($d ms)"
    $desc = [KdSurface]::Describe($windowClass) -split ' '
    Write-Host "window: size=$($desc[0])x$($desc[1]) screen=$($desc[2])x$($desc[3]) exstyle=0x$('{0:X}' -f [int]$desc[4]) style=0x$('{0:X}' -f [int]$desc[5]) foreground=$($desc[6])"
    Assert-True ([int]$desc[0] -eq 520 -and [int]$desc[1] -eq 300) 'window has its normal fixed size (520x300)'
    Assert-True ([int]$desc[0] -lt [int]$desc[2] -and [int]$desc[1] -lt [int]$desc[3]) 'window does not cover the screen'
    Assert-True (([int]$desc[4] -band 0x8) -eq 0) 'window is NOT topmost'
    Assert-True (([int]$desc[4] -band 0x08000000) -ne 0) 'window never activates (WS_EX_NOACTIVATE)'
    Assert-True (([int]$desc[5] -band 0x00C80000) -eq 0x00C80000) 'window has a caption and a close button'
    Assert-True ([int]$desc[6] -eq 0) 'window did not take the foreground'
    # CPU and query rate while the window is shown and nothing changes.
    $surfacePid = Get-SurfacePid
    $cpu0 = (Get-Process -Id $script:hp.Id).TotalProcessorTime.TotalMilliseconds + (Get-Process -Id $surfacePid).TotalProcessorTime.TotalMilliseconds
    $t0 = Now-Ms
    Start-Sleep -Seconds 10
    $cpu1 = (Get-Process -Id $script:hp.Id).TotalProcessorTime.TotalMilliseconds + (Get-Process -Id $surfacePid).TotalProcessorTime.TotalMilliseconds
    $wallMs = (Now-Ms) - $t0
    $cpuPct = [Math]::Round(100.0 * ($cpu1 - $cpu0) / $wallMs, 2)
    Measure-Note "helper + surface process CPU while the window is shown: $([Math]::Round($cpu1 - $cpu0)) ms over $wallMs ms = $cpuPct % of one core"
    Assert-True ($cpuPct -lt 5) "helper and surface process CPU stays low while showing the window ($cpuPct %)"
    Assert-True (Test-Window) 'window is still shown after 10 s of the same state'
    Assert-True (@(Get-Surface 'surface_shown').Count -eq 1 -and @(Get-Surface 'surface_shown')[-1] -match 'windows_created=1' -and @(Get-Sup 'surface_process_started').Count -eq 1) 'exactly one window in exactly one surface process was created for the unchanged state'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is RESTRICTED'

    Write-Host '== 3. DEV release -> FREE -> the window closes =='
    Write-Control (Release-Json 43)
    $rel = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $null = Wait-Window $false 8000 'window closes after the DEV release'
    $null = Wait-Until { @(Get-Surface 'surface_hidden' 'reason=free').Count -ge 1 } 5000 'surface_hidden reason=free logged'
    $d = (Ts (Last-Hidden)) - (Ts $rel)
    Measure-Note "close delay (agent RESTRICTION_RELEASED dev_release -> surface_hidden): $d ms"
    Assert-True ($d -ge 0 -and $d -lt 3000) "window closed within 3 s of the release ($d ms)"
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'the window was destroyed, not merely hidden'

    Write-Host '== 12. Time expired -> the window closes =='
    $null = Open-Surface 44 12
    $rel = Wait-Event 'RESTRICTION_RELEASED' 'reason=expired' 30000
    $null = Wait-Window $false 8000 'window closes when the time expired'
    $null = Wait-Until { @(Get-Surface 'surface_hidden').Count -ge 2 } 5000 'surface_hidden logged'
    $d = (Ts (Last-Hidden)) - (Ts $rel)
    Measure-Note "close delay (agent RESTRICTION_RELEASED expired -> surface_hidden): $d ms"
    Assert-True ($d -lt 3000) "window closed within 3 s of the expiry ($d ms)"
    Assert-NoWindowFor 7000 'the unchanged DEV file does not reopen the window'

    Write-Host '== 11. DEV file removed -> the window closes =='
    $null = Open-Surface 45 600
    Remove-Item $control
    $rel = Wait-Event 'RESTRICTION_CONTROL_REMOVED' '.' 20000
    $null = Wait-Window $false 8000 'window closes after the DEV file was removed'
    $null = Wait-Until { @(Get-Surface 'surface_hidden').Count -ge 3 } 5000 'surface_hidden logged'
    $d = (Ts (Last-Hidden)) - (Ts $rel)
    Measure-Note "close delay (agent RESTRICTION_CONTROL_REMOVED -> surface_hidden): $d ms"
    Assert-True ($d -lt 3000) "window closed within 3 s of the removal ($d ms)"

    Write-Host '== 7. Agent stopped while the window is shown -> gone within 10 s =='
    $null = Open-Surface 46 600
    $t0 = Now-Ms
    sc.exe stop $svc | Out-Null
    $gone = Wait-Window $false $deadlineMs 'window disappears after the agent stopped'
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    $null = Wait-Until { @(Get-Surface 'surface_hidden').Count -ge 4 } 5000 'surface_hidden logged'
    Write-Host "  $(Last-Hidden)"
    # Reference for "connection lost": the agent's own AGENT_STOP event, which
    # is logged before it closes its connections (conservative).
    $stopTs = Ts (@(Get-Events 'AGENT_STOP')[-1])
    $fromLoss = $t0 + $gone - $stopTs
    Measure-Note "agent stop -> window gone: $fromLoss ms after the agent's AGENT_STOP event, $gone ms after 'sc stop' was issued (limit $deadlineMs ms)"
    Assert-True ($fromLoss -le $deadlineMs) "window gone within 10 s of losing the agent ($fromLoss ms)"
    Assert-True ((Last-Hidden) -match 'reason=disconnected') 'the window closed because the connection was lost'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    Assert-True (@(Get-Surface 'surface_watchdog' 'action=terminate').Count -eq 0 -and @(Get-Sup 'surface_process_killed' 'reason=(heartbeat_lost|ui_stalled|bad_heartbeat)').Count -eq 0) 'no watchdog had to act: the surface process closed its window itself'
    Assert-NoWindowFor 4000 'no window while the agent is down'

    Write-Host '== 8. Agent restarted -> the old state is not used =='
    $shown = @(Get-Surface 'surface_shown').Count
    $freeBefore = @(Get-Sup 'supervisor_observed' 'verdict=free').Count
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -gt $freeBefore } 20000 'supervisor saw FREE from the restarted agent'
    Assert-NoWindowFor 8000 'the restarted agent does not bring the old window back'
    Assert-True (@(Get-Surface 'surface_shown').Count -eq $shown) 'no window was created after the restart'
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'agent is FREE (request 46 is not replayed)'

    Write-Host '== 17. Query thread stalled while RESTRICTED -> the window closes (fail-open) =='
    $null = Open-Surface 47 600
    $t0 = Now-Ms
    Set-Content -Path $stallQuery -Value 'stall' -Encoding ASCII
    $gone = Wait-Window $false $deadlineMs 'window disappears when the query loop stalls'
    $null = Wait-Until { @(Get-Surface 'surface_hidden' 'reason=proof_expired').Count -ge 1 } 5000 'surface_hidden reason=proof_expired logged'
    Measure-Note "query thread stalled -> window gone: $gone ms from creating the stall file (limit $deadlineMs ms; UI closes on proof age, no watchdog)"
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the agent is still RESTRICTED: closing the window did not change the agent state'
    Assert-True (-not $script:hp.HasExited -and @(Get-Surface 'surface_watchdog' 'action=terminate').Count -eq 0) 'helper kept running, the in-process watchdog did not have to act'
    Remove-Item $stallQuery
    $null = Wait-Window $true 20000 'window returns once fresh snapshots arrive again'
    Write-Host 'OK: window returned after the query loop recovered'

    # Query load. The supervisor polls for the whole life of the helper; a
    # surface process only while it runs (the longest-lived one is used).
    $null = Wait-Until { @(Get-Sup 'supervisor_stats').Count -ge 1 } 35000 'supervisor logged its counters' 500
    $supStats = @(Get-Sup 'supervisor_stats')[-1]
    Assert-True ($supStats -match 'polls=(\d+) .*uptime_ms=(\d+)') "supervisor counters: $supStats"
    $rate = [Math]::Round(1000.0 * [int]$Matches[1] / [int]$Matches[2], 2)
    Measure-Note "supervisor query loop (helper h1): $($Matches[1]) polls in $($Matches[2]) ms = $rate per second"
    Assert-True ($rate -le 1.1) "supervisor query rate stays at about one per second, also across agent restarts ($rate/s)"
    $best = $null; $bestUp = 0
    foreach ($l in @(Get-Surface 'surface_stats')) { if ($l -match 'uptime_ms=(\d+)' -and [int]$Matches[1] -gt $bestUp) { $bestUp = [int]$Matches[1]; $best = $l } }
    Assert-True ($best -match 'polls=(\d+) replies=(\d+) rtt_avg_us=(\d+) rtt_max_us=(\d+) .*uptime_ms=(\d+)' -and $bestUp -ge 8000) "longest-lived surface process logged its counters: $best"
    $rate = [Math]::Round(1000.0 * [int]$Matches[1] / [int]$Matches[5], 2)
    Measure-Note "surface process query loop: $($Matches[1]) polls in $($Matches[5]) ms = $rate per second; GET_RESTRICTION round trip avg $($Matches[3]) us, max $($Matches[4]) us over $($Matches[2]) replies"
    Assert-True ($rate -le 1.2) "surface process query rate stays at about one per second ($rate/s)"

    Write-Host '== 16. UI thread stalled -> the window is removed although the UI thread cannot act (P1E.6B.0: by the OUTER watchdog; the helper keeps running) =='
    $stalledPid = Get-SurfacePid
    Start-Sleep -Seconds 11
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    $gone = Wait-Window $false $deadlineMs 'window disappears although the UI thread is stalled'
    Remove-Item $stallUi
    $null = Wait-Until { @(Get-Sup 'surface_process_killed' "pid=$stalledPid ").Count -ge 1 } 5000 'supervisor logged the kill'
    Get-Sup 'surface_process_killed' | ForEach-Object { Write-Host "  $_" }
    Measure-Note "UI thread stalled -> window gone: $gone ms from creating the stall file (limit $deadlineMs ms), by the outer watchdog ending the surface process"
    Assert-True (@(Get-Sup 'surface_process_killed' "pid=$stalledPid reason=ui_stalled").Count -eq 1) 'the supervisor ended the surface process because its UI thread did not respond'
    Assert-True (-not $script:hp.HasExited) 'the helper (usage reporter) keeps running; only the surface process ended'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the agent is still RESTRICTED'
    $null = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'no surface window after stopping helper h1' 20
    Stop-Agent

    Write-Host '== 14. Helper killed while the window is shown -> no window is left =='
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    Start-SurfaceHelper 'h2'
    $null = Open-Surface 48 600
    $t0 = Now-Ms
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $gone = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'window disappears with the killed helper' 20
    Measure-Note "helper killed -> window gone: $gone ms"

    Write-Host '== 13. Helper closed normally (console close) while the window is shown -> no window is left =='
    Use-Logs 'h3'
    $host_ = Start-Process -FilePath $conhost -ArgumentList "`"$helper`" activity --launch manual --interval-ms 1000 --log-file `"$($script:hlog)`" --dev-restriction-surface" -PassThru
    $started.Add($host_)
    $null = Wait-Until { @(Get-Sup 'supervisor_started').Count -ge 1 } 15000 'helper h3 started its supervisor'
    $h = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.CommandLine -match ' activity ' -and $_.CommandLine -match 'h3\.log' })
    Assert-True ($h.Count -eq 1) 'exactly one helper h3 process'
    $script:hp = Get-Process -Id $h[0].ProcessId
    # Request 48 is still active on the agent: the new helper shows it.
    $null = Wait-Window $true 10000 'helper h3 shows the active restriction'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is still RESTRICTED (killing a helper changed nothing)'
    Start-Sleep -Seconds 12
    Assert-True (Test-Window) 'window still shown before the helper is closed'
    $t0 = Now-Ms
    Assert-True ([KdSurface]::CloseConsoleOf([uint32]$script:hp.Id)) 'console close sent to helper h3'
    Assert-True ($script:hp.WaitForExit(10000)) 'helper h3 exited'
    $gone = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'window disappears with the closed helper' 20
    Start-Sleep -Milliseconds 300
    Get-HelperLog | Where-Object { $_ -match 'event=(surface_process_exited|supervisor_stats|supervisor_stopped|helper_stopped|shutdown_requested)' } | ForEach-Object { Write-Host "  $_" }
    Measure-Note "helper closed normally -> window gone: $((Now-Ms) - $t0) ms after the console close"
    Assert-True (@(Get-Sup 'surface_process_exited' 'reason=stopping').Count -eq 1) 'the helper ended its surface process itself while stopping'
    Assert-True (@(Get-Sup 'supervisor_stopped').Count -eq 1 -and @(Get-HelperLog | Where-Object { $_ -match 'event=helper_stopped' }).Count -eq 1) 'clean helper shutdown logged'
    Assert-True (-not (Test-Path ($script:hlog + '.running'))) 'clean exit marker removed'
    $stats = @(Get-Sup 'supervisor_stats')[-1]
    if ($stats -match 'polls=(\d+) .*uptime_ms=(\d+)') {
        $rate = [Math]::Round(1000.0 * [int]$Matches[1] / [int]$Matches[2], 2)
        Measure-Note "supervisor query loop (helper h3): $($Matches[1]) polls in $($Matches[2]) ms = $rate per second"
        Assert-True ($rate -le 1.15) "query rate stays at about one per second ($rate/s)"
    } else { throw "FAILED: no supervisor_stats line: $stats" }
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is still RESTRICTED after the helper closed'

    Write-Host '== Final state =='
    Remove-Item $control -ErrorAction SilentlyContinue
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match 'outcome=TooManyErrors' }).Count -eq 0) 'no helper connection was closed for too many errors'
    Assert-True (@(Get-Events 'RESTRICTION_APPLIED').Count -eq 6) 'exactly six restrictions were applied (42, 44, 45, 46, 47, 48): the surface applied none'
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'no surface window is left at the end'
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Write-Host '== helper log (surface, last 40) =='
    Get-HelperLog | Where-Object { $_ -match 'supervisor_|surface_|connect|reporter|helper_' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    Write-Host '== surface process log (last 30) =='
    Get-ChildLog | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
    Write-Host '== agent log (last 40 relevant lines) =='
    Get-AgentLog | Where-Object { $_ -match 'RESTRICTION|AGENT_ST|error' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    throw
}
finally {
    $ErrorActionPreference = 'Continue'
    foreach ($p in $started) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    # Helpers started through conhost are children of conhost; only OUR helpers
    # (path inside the test install directory) are stopped.
    Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $helper } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
    $s = Get-Service $svc -ErrorAction SilentlyContinue
    if ($s) {
        if ($s.Status -ne 'Stopped') { sc.exe stop $svc | Out-Null; Start-Sleep -Seconds 3 }
        sc.exe delete $svc | Out-Null
    }
    Start-Sleep -Milliseconds 500
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
    if ($createdData -and (Test-Path $dataDir)) { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue }
    if (Test-Path $agentLog) { Remove-Item -Force $agentLog -ErrorAction SilentlyContinue }
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
    Write-Host ("cleanup: service present={0} install dir present={1} temp dir present={2} surface window present={3} our helpers still running={4}" -f ($null -ne (Get-Service $svc -ErrorAction SilentlyContinue)), (Test-Path $dir), (Test-Path $work), [KdSurface]::Exists($windowClass), @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.ExecutablePath -eq $helper }).Count)
}
if ($SummaryFile) { $measures | Add-Content -Path $SummaryFile -Encoding ASCII }
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
exit 0
