# Kindora P1E.5B - read-only GET_RESTRICTION over the trusted helper, against a
# REAL NT AUTHORITY\LocalService agent service.
#
# What is checked:
#   - no flags            -> DISABLED (not UNAVAILABLE, not FREE)
#   - --dev-restriction   -> FREE
#   - valid DEV request   -> RESTRICTED (reason, remaining time from the agent)
#   - time expired        -> FREE, last release reason "expired" (or
#                            "hard_deadline" with the full duration consumed)
#   - agent restarted     -> new epoch, FREE, previous restriction not shown
#   - agent stopped       -> no connection (helper exit 3, bridge "disconnected")
#   - queries are read-only: no state change, no event, no schema change
#   - unauthorized clients (foreign process, helper copy elsewhere) get nothing
#   - bridge snapshot carries the state; closing the bridge does not stop the
#     agent or the screen time measurement
#   - PUBLISHED P1D agent (old protocol) + new helper -> UNSUPPORTED, no errors
#
# NOT checked here: damaged IPC answers (a real agent cannot be made to send
# them; covered by `cargo test -p windows-session --test restriction_client`,
# which the workflow runs on Windows).
#
# "Restricted" is INTERNAL agent state: no window, no session lock, no input
# interception. Short synthetic DEV durations and an isolated CI database are
# used. The script removes only what it created.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture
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
$work = Join-Path $env:TEMP ("kindora-p1e5b-" + $PID)
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'
$dirSddl = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)'
$fileSddl = 'O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)'
$tag = 'p1d-windows-test.1'
$zipName = 'Kindora-P1D-Windows-x64.zip'
$zipSha = '1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9'
$started = New-Object System.Collections.Generic.List[System.Diagnostics.Process]

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}
function Wait-Until([scriptblock]$cond, [int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if (& $cond) { return $sw.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 250
    }
    throw "TIMEOUT ($ms ms): $what"
}
function Get-AgentLog {
    if (Test-Path $agentLog) { return @(Get-Content $agentLog) }
    return @()
}
function Get-Events([string]$kind) {
    return @(Get-AgentLog | Where-Object { $_ -match ("event=screen_time kind=" + $kind + " ") })
}
function Wait-Event([string]$kind, [string]$detailRegex, [int]$ms) {
    $script:hit = @()
    $elapsed = Wait-Until { $script:hit = @(Get-Events $kind | Where-Object { $_ -match $detailRegex }); $script:hit.Count -ge 1 } $ms "$kind /$detailRegex/"
    Write-Host ("OK: {0} ({1} ms): {2}" -f $kind, $elapsed, $script:hit[-1])
}
function Set-BinPath([string]$flags) {
    # PowerShell 5.1 does not escape embedded quotes for native commands.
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
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'service Running'
    $null = Wait-Until { @(Get-AgentLog | Where-Object { $_ -match 'event=listening ' }).Count -gt $before } 20000 'pipe listening'
    $null = Wait-Until { @(Get-Events 'AGENT_START').Count -gt $script:starts } 20000 'AGENT_START event'
    $script:starts = @(Get-Events 'AGENT_START').Count
    $last = @(Get-Events 'AGENT_START')[-1]
    if ($last -notmatch 'persistent=true') { throw "agent store is not persistent: $last" }
}
function Stop-Agent {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped'
    }
}
# Inspects a COPY of the database (NOTE-012: never open the live file).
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
function Count-Kind([string]$kind) { return @(Get-Events $kind).Count }

# One helper request. Returns exit code and stdout (one JSON line on success).
function Invoke-Helper([string]$exe, [string]$cmd) {
    $out = (& $exe $cmd | Out-String).Trim()
    return @{ Code = $LASTEXITCODE; Text = $out }
}
# GET_RESTRICTION through the trusted helper. Returns the payload object.
function Get-Restriction {
    $q = Invoke-Helper $helper 'restriction'
    if ($q.Code -ne 0) { throw "helper restriction failed (exit=$($q.Code)): $($q.Text)" }
    $r = $q.Text | ConvertFrom-Json
    if ($r.status -ne 'OK' -or $r.payload.kind -ne 'RESTRICTION') { throw "unexpected answer: $($q.Text)" }
    $script:lastAnswer = $q.Text
    return $r.payload
}
function Wait-Restriction([string]$state, [int]$ms) {
    $script:seen = $null
    # A failed attempt (agent still starting) is retried until the timeout.
    $elapsed = Wait-Until { try { $script:seen = Get-Restriction } catch { return $false }; $script:seen.state -eq $state } $ms "GET_RESTRICTION state $state"
    Write-Host ("OK: GET_RESTRICTION -> {0} ({1} ms): {2}" -f $state, $elapsed, $script:lastAnswer)
    return $script:seen
}
# The answer must never carry paths, file names, SIDs or the DEV file content.
function Assert-NoSensitive([string]$json, [string]$what) {
    Assert-True ($json -notmatch 'S-1-|Program Files|ServiceProfiles|\.json|\.db|kindora-dev|duration_secs|dev_only|\\\\') "$what carries no path, SID, file name or DEV file content"
}

# ---- desktop bridge (kindora-helper bridge) ---------------------------------
# The bridge's stdout and stderr are drained CONTINUOUSLY by .NET into queues.
# A reader that pauses lets the pipe fill up; the bridge then blocks on write,
# stops polling (the agent drops it after its idle timeout) and cannot notice
# stdin closing. That is a property of the test harness, not of the product:
# the desktop app reads without pausing.
Add-Type -TypeDefinition @'
using System.Collections.Concurrent;
using System.Diagnostics;
public sealed class KindoraLineSink {
    public readonly ConcurrentQueue<string> Lines = new ConcurrentQueue<string>();
    public readonly ConcurrentQueue<string> Errors = new ConcurrentQueue<string>();
    public void Attach(Process p) {
        p.OutputDataReceived += (s, e) => { if (e.Data != null) Lines.Enqueue(e.Data); };
        p.ErrorDataReceived += (s, e) => { if (e.Data != null) Errors.Enqueue(e.Data); };
        p.BeginOutputReadLine();
        p.BeginErrorReadLine();
    }
}
'@
$script:bridge = $null
$script:sink = $null
function Start-Bridge([string]$exe) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $psi.Arguments = 'bridge'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $script:bridge = [System.Diagnostics.Process]::Start($psi)
    $script:sink = New-Object KindoraLineSink
    $script:sink.Attach($script:bridge)
    $started.Add($script:bridge)
}
# Next stdout line, or $null after $ms.
function Read-BridgeLine([int]$ms) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $line = $null
    while ($true) {
        if ($script:sink.Lines.TryDequeue([ref]$line)) { return $line }
        if ($sw.ElapsedMilliseconds -ge $ms) { return $null }
        Start-Sleep -Milliseconds 50
    }
}
# Drops lines that were produced before the next action.
function Clear-Bridge {
    $line = $null
    while ($script:sink.Lines.TryDequeue([ref]$line)) { }
}
function Read-BridgeUntil([string]$regex, [int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $n = 0
    while ($sw.ElapsedMilliseconds -lt $ms) {
        $l = Read-BridgeLine ([Math]::Max(1, [Math]::Min(1000, $ms - [int]$sw.ElapsedMilliseconds)))
        if ($null -eq $l) { continue }
        $n++
        if ($l -match $regex) {
            Write-Host ("OK: bridge {0} ({1} ms, {2} lines)" -f $what, $sw.ElapsedMilliseconds, $n)
            return $l
        }
    }
    throw "TIMEOUT ($ms ms): bridge $what /$regex/"
}
# Closes stdin and waits for the bridge to exit on its own. Returns $true when
# it did (within 5 s); prints the link/restriction transitions it logged.
function Stop-Bridge {
    $b = $script:bridge
    if ($null -eq $b) { return $true }
    try { $b.StandardInput.Close() } catch { }
    $clean = $b.WaitForExit(5000)
    if (-not $clean) { Stop-Process -Id $b.Id -Force -ErrorAction SilentlyContinue; $null = $b.WaitForExit(5000) }
    Start-Sleep -Milliseconds 200
    $line = $null
    while ($script:sink.Errors.TryDequeue([ref]$line)) { if ($line -match 'event=bridge_') { Write-Host "    helper: $line" } }
    $script:bridge = $null
    return $clean
}
function Get-ScreenTime {
    $q = Invoke-Helper $helper 'screen-time'
    if ($q.Code -ne 0) { throw "helper screen-time failed (exit=$($q.Code)): $($q.Text)" }
    return ($q.Text | ConvertFrom-Json).payload
}
function Get-TotalSecs($st) {
    return [int64]$st.today.active_secs + [int64]$st.today.idle_secs + [int64]$st.today.locked_secs + [int64]$st.today.suspended_secs + [int64]$st.today.unknown_secs
}

$snapRestriction = '"type":"snapshot".*"restriction":\{[^}]*"state":"'
$session = (Get-Process -Id $PID).SessionId
Write-Host "runner: session=$session psversion=$($PSVersionTable.PSVersion)"
# The agent only accepts helpers from an interactive session; in session 0 the
# authorized path cannot be exercised, so nothing could be claimed.
Assert-True ($session -ne 0) 'runner is in an interactive session (authorized helper path can be tested)'

$script:starts = 0
New-Item -ItemType Directory $work -Force | Out-Null
$createdData = -not (Test-Path $dataDir)
Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'

try {
    Write-Host '== Install: secure directory, agent + helper, LocalService service, NO flags =='
    New-Item -ItemType Directory $dir | Out-Null
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm($dirSddl, $sections)
    [System.IO.Directory]::SetAccessControl($dir, $dirAcl)
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'
    $account = (Get-CimInstance Win32_Service -Filter "Name='$svc'").StartName
    Assert-True ($account -eq 'NT AUTHORITY\LocalService') "service account is LocalService ($account)"

    Write-Host '== 1. Agent WITHOUT flags -> DISABLED =='
    # A valid, secure apply request is present; without the flag it is ignored.
    Write-Control (Apply-Json 5 600)
    Start-Agent
    $r = Wait-Restriction 'DISABLED' 20000
    Assert-True ($r.detail -eq 'not_enabled') 'DISABLED detail is not_enabled'
    Assert-True ($r.snapshot_version -eq 1) 'snapshot_version is 1'
    Assert-True ($null -eq $r.active) 'no active restriction is reported'
    Assert-NoSensitive $script:lastAnswer 'DISABLED answer'
    Start-Bridge $helper
    $line = Read-BridgeUntil ($snapRestriction + 'DISABLED"') 20000 'snapshot carries DISABLED'
    Assert-True ($line -match '"run_mode":"SERVICE"') 'bridge talks to the LocalService agent'
    Assert-True ($line -match '"screen_time":\{') 'the same snapshot still carries screen time'
    # The bridge accepts no request that could change the restriction.
    foreach ($op in @('{"op":"apply_restriction"}', '{"op":"release_restriction"}', '{"op":"refresh","restriction":"release"}')) {
        $script:bridge.StandardInput.WriteLine($op)
        $script:bridge.StandardInput.Flush()
        $null = Read-BridgeUntil '"type":"request_rejected"' 8000 "rejects $op"
    }
    Assert-True (Stop-Bridge) 'bridge exits cleanly when stdin closes'
    Start-Sleep -Seconds 2
    Stop-Agent
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'kind=(RESTRICTION|DB_BACKUP|DB_MIGRAT)' }).Count -eq 0) 'queries on a flagless agent create no restriction, backup or migration event'
    Assert-True ((Inspect $db) -match 'user_version=1 integrity=ok') 'database stays schema v1 (GET_RESTRICTION does not migrate)'
    Remove-Item $control

    Write-Host '== 2. Agent stopped -> no connection =='
    $q = Invoke-Helper $helper 'restriction'
    Write-Host "helper restriction while stopped: exit=$($q.Code) $($q.Text)"
    Assert-True ($q.Code -eq 3) 'no agent: helper reports a connection error (exit 3), not a state'
    Assert-True ($q.Text -eq '') 'no agent: no answer is printed'

    Write-Host '== 3. --dev-restriction (with migration) -> FREE =='
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Bridge $helper
    $null = Read-BridgeUntil '"type":"link","state":"disconnected"' 15000 'reports disconnected while the agent is stopped'
    Start-Agent
    Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=0 ledger_readable=true' 15000
    $free = Wait-Restriction 'FREE' 20000
    Assert-True ($null -eq $free.active) 'FREE has no active restriction'
    Assert-True ($null -eq $free.last_release_reason) 'no previous release yet'
    Assert-True ($free.agent_epoch -match '^[0-9a-f]{8}$') "agent epoch tag present ($($free.agent_epoch))"
    $epoch1 = $free.agent_epoch
    $full = @(Get-Events 'RESTRICTION_ENABLED')[-1]
    Assert-True ($full -match ('epoch=' + $epoch1 + '[0-9a-f]{8} ')) 'the tag is only the upper half of the agent epoch'
    $null = Read-BridgeUntil '"type":"link","state":"connected"' 30000 'connects once the agent runs'
    $null = Read-BridgeUntil ($snapRestriction + 'FREE"') 20000 'snapshot carries FREE'

    Write-Host '== 4. Valid DEV request -> RESTRICTED (internal state only) =='
    Clear-Bridge
    Write-Control (Apply-Json 42 40)
    Wait-Event 'RESTRICTION_APPLIED' 'request_id=42 secs=40' 20000
    $a = Wait-Restriction 'RESTRICTED' 10000
    Assert-True ($a.active.reason -eq 'dev_file') 'active reason is dev_file'
    Assert-True ($a.active.request_id -eq 42) 'request id is shown for debugging'
    Assert-True ($a.active.remaining_ms -gt 0 -and $a.active.remaining_ms -le 40000) "remaining time comes from the agent ($($a.active.remaining_ms) ms)"
    Assert-True ($a.active.hard_deadline_ms -ge $a.computed_at_ms -and ($a.active.hard_deadline_ms - $a.computed_at_ms) -le 41000) 'absolute deadline is at most the requested duration away'
    Assert-True ($null -eq $a.last_release_reason) 'no release reason is attached to the first restriction'
    Assert-NoSensitive $script:lastAnswer 'RESTRICTED answer'
    $null = Read-BridgeUntil ($snapRestriction + 'RESTRICTED"') 15000 'snapshot carries RESTRICTED'

    Write-Host '== 5. Read-only: many queries change nothing =='
    $applied = Count-Kind 'RESTRICTION_APPLIED'
    $released = Count-Kind 'RESTRICTION_RELEASED'
    $processed = Count-Kind 'RESTRICTION_REQUEST_PROCESSED'
    for ($i = 0; $i -lt 15; $i++) { $b = Get-Restriction }
    Assert-True ($b.state -eq 'RESTRICTED' -and $b.active.request_id -eq 42) 'still the same restriction after 15 queries'
    Assert-True ($b.active.remaining_ms -lt $a.active.remaining_ms) "remaining time only decreases ($($a.active.remaining_ms) -> $($b.active.remaining_ms) ms)"
    Assert-True ($b.active.hard_deadline_ms -eq $a.active.hard_deadline_ms) 'queries do not move the deadline'
    Assert-True ((Count-Kind 'RESTRICTION_APPLIED') -eq $applied -and (Count-Kind 'RESTRICTION_RELEASED') -eq $released -and (Count-Kind 'RESTRICTION_REQUEST_PROCESSED') -eq $processed) 'queries produced no apply, release or request event'

    Write-Host '== 6. Unauthorized clients get nothing =='
    $otherDir = Join-Path $work 'elsewhere'
    New-Item -ItemType Directory $otherDir | Out-Null
    Copy-Item $helper $otherDir
    $q = Invoke-Helper (Join-Path $otherDir 'kindora-helper.exe') 'restriction'
    Write-Host "copied helper restriction: exit=$($q.Code) '$($q.Text)'"
    Assert-True ($q.Code -eq 3 -and $q.Text -eq '') 'helper copy in another directory is rejected and prints no state'
    $null = Wait-Until { @(Get-AgentLog | Where-Object { $_ -match 'event=client_disconnected .*outcome=Unauthorized\(ExeDirMismatch\)' }).Count -ge 1 } 10000 'agent logged Unauthorized(ExeDirMismatch)'
    Write-Host 'OK: agent logged Unauthorized(ExeDirMismatch)'
    # A foreign process (this powershell.exe) sends a well-formed GET_RESTRICTION frame.
    $c = New-Object System.IO.Pipes.NamedPipeClientStream('.', 'kindora-agent-v1', [System.IO.Pipes.PipeDirection]::InOut)
    $answer = ''
    try {
        $c.Connect(5000)
        $body = [Text.Encoding]::UTF8.GetBytes('{"protocol_version":1,"message_id":"ci-foreign-1","command":"GET_RESTRICTION","timestamp_ms":1}')
        try {
            $c.Write([BitConverter]::GetBytes([uint32]$body.Length), 0, 4)
            $c.Write($body, 0, $body.Length)
            $c.Flush()
        } catch { Write-Host "    (write refused: $($_.Exception.Message))" }
        $buf = New-Object byte[] 4096
        $read = $c.ReadAsync($buf, 0, $buf.Length)
        if ($read.Wait(5000) -and $read.Result -gt 4) { $answer = [Text.Encoding]::UTF8.GetString($buf, 4, $read.Result - 4) }
    } catch { Write-Host "    (pipe closed by the agent: $($_.Exception.Message))" }
    finally { $c.Dispose() }
    Write-Host "foreign client answer: '$answer'"
    Assert-True ($answer -notmatch '"payload"|RESTRICTED|"state"') 'foreign client receives no restriction state'
    if ($answer) { Assert-True ($answer -match '"error_code":"UNAUTHORIZED"') 'foreign client is answered with UNAUTHORIZED only' }
    $null = Wait-Until { @(Get-AgentLog | Where-Object { $_ -match "event=client_disconnected pid=$PID .*outcome=Unauthorized\(" -and $_ -match 'requests=0 ' }).Count -ge 1 } 10000 'agent logged the foreign client as unauthorized with 0 requests'
    Write-Host 'OK: agent served 0 requests of the foreign client'
    Assert-True ((Get-Restriction).state -eq 'RESTRICTED') 'unauthorized attempts did not change the state'

    Write-Host '== 7. Time expired -> FREE =='
    Clear-Bridge
    $f = Wait-Restriction 'FREE' 70000
    # The deadline is "applied + duration": consumption is measured with the
    # monotonic clock, the deadline with the wall clock. When the two reach it
    # 1 ms apart the restriction ends ON TIME but is labelled hard_deadline
    # (OBS-015). That label is accepted only for a fully consumed duration.
    $rel = @(Get-Events 'RESTRICTION_RELEASED')[-1]
    Write-Host "  $rel"
    Assert-True ($f.last_release_reason -eq 'expired' -or ($f.last_release_reason -eq 'hard_deadline' -and $rel -match 'reason=hard_deadline consumed_ms=39[5-9]\d\d\D')) "the restriction ended because its 40 s were used up (reason $($f.last_release_reason))"
    Assert-True ($null -eq $f.active) 'no active restriction after expiry'
    Assert-True ($f.agent_epoch -eq $epoch1) 'same agent epoch'
    Wait-Event 'RESTRICTION_RELEASED' 'reason=expired' 5000
    $null = Read-BridgeUntil ($snapRestriction + 'FREE"') 15000 'snapshot carries FREE again'
    Start-Sleep -Seconds 8
    Assert-True ((Get-Restriction).state -eq 'FREE') 'the unchanged DEV file does not restrict again'

    Write-Host '== 8. New restriction, then agent restart -> new epoch, FREE =='
    Write-Control (Apply-Json 43 600)
    $n = Wait-Restriction 'RESTRICTED' 20000
    Assert-True ($n.active.request_id -eq 43 -and $n.active.reason -eq 'dev_file') 'second restriction is active'
    Assert-True ($n.last_release_reason -eq 'expired') 'the previous release reason stays a separate field'
    Clear-Bridge
    Stop-Agent
    $null = Read-BridgeUntil '"type":"link","state":"disconnected"' 20000 'notices the agent stopped'
    $quiet = 0
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt 5000) { $l = Read-BridgeLine 500; if ($null -ne $l -and $l -match '"type":"snapshot"') { $quiet++ } }
    Assert-True ($quiet -eq 0) 'no snapshot (and so no stale RESTRICTED) is sent while the agent is down'
    $q = Invoke-Helper $helper 'restriction'
    Assert-True ($q.Code -eq 3) 'agent down: connection error, not a state'
    Start-Agent
    Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $x = Wait-Restriction 'FREE' 20000
    Assert-True ($x.last_release_reason -eq 'epoch_changed') 'previous restriction ended with epoch_changed'
    Assert-True ($x.agent_epoch -match '^[0-9a-f]{8}$' -and $x.agent_epoch -ne $epoch1) "new agent epoch ($epoch1 -> $($x.agent_epoch))"
    $null = Read-BridgeUntil '"type":"link","state":"connected"' 40000 'reconnects to the restarted agent'
    $line = Read-BridgeUntil ($snapRestriction + '[A-Z]+"') 20000 'first snapshot after the restart'
    Assert-True ($line -notmatch ($snapRestriction + 'RESTRICTED"')) 'the restarted agent is never shown as RESTRICTED'
    Start-Sleep -Seconds 8
    Assert-True ((Get-Restriction).state -eq 'FREE') 'the old request is not applied by the restarted agent'
    Assert-True ((Count-Kind 'RESTRICTION_APPLIED') -eq 2) 'exactly two restrictions were ever applied (42, 43)'

    Write-Host '== 9. Bridge closes: agent and screen time measurement continue =='
    Assert-True (Stop-Bridge) 'bridge exits cleanly'
    Start-Sleep -Seconds 1
    Assert-True ((Get-Service $svc).Status -eq 'Running') 'agent service still running after the bridge closed'
    $s1 = Get-ScreenTime
    Start-Sleep -Seconds 3
    # The agent still accepts a measurement after the bridge (its reporter) left.
    $q = Invoke-Helper $helper 'report-activity'
    Write-Host "report-activity after the bridge closed: exit=$($q.Code) $($q.Text)"
    Assert-True ($q.Code -eq 0 -and $q.Text -match '"kind":"ACTIVITY_ACK","applied":true') 'agent accepts an activity report after the bridge closed'
    Start-Sleep -Seconds 2
    $s2 = Get-ScreenTime
    Assert-True ($s2.computed_at_ms -gt $s1.computed_at_ms) "screen time engine keeps computing ($($s1.computed_at_ms) -> $($s2.computed_at_ms))"
    Assert-True ($s2.measurement.source -eq 'SESSION_HELPER' -and $s2.measurement.last_report_age_ms -lt 15000) "the report is the engine's current measurement (age $($s2.measurement.last_report_age_ms) ms)"
    # Time is attributed lazily (input-boundary model), so the totals need not
    # grow within a few seconds; they must never shrink.
    Assert-True ((Get-TotalSecs $s2) -ge (Get-TotalSecs $s1)) "accounted time does not shrink ($(Get-TotalSecs $s1) -> $(Get-TotalSecs $s2) s)"
    Assert-True ($s2.storage.persistent -eq $true -and $s2.storage.schema_version -eq 2) 'usage store is persistent on schema v2'
    $h = Invoke-Helper $helper 'health'
    Assert-True ($h.Code -eq 0 -and $h.Text -match '"name":"screen_time_engine","ok":true' -and $h.Text -match '"name":"local_storage","ok":true') 'health: screen time engine and local storage are OK'
    Assert-True ((Get-Restriction).state -eq 'FREE') 'state unchanged'

    Write-Host '== 10. Final state of the service =='
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True ($final -match 'last_request_id=43 restricted=false') 'final state free, replay mark kept'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    $budget = @(Get-AgentLog | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match 'kindora-helper.exe' -and $_ -match 'outcome=TooManyErrors' }).Count
    Assert-True ($budget -eq 0) 'no helper connection was closed for too many errors'

    Write-Host '== 11. PUBLISHED P1D agent (old protocol) + new helper -> UNSUPPORTED =='
    # The service is stopped: all agents share one pipe name.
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
    $oldLog = Join-Path $oldDir 'agent.log'
    $old = Start-Process -FilePath (Join-Path $oldDir 'kindora-agent.exe') -ArgumentList 'console', '--data-dir', ('"' + (Join-Path $oldDir 'data') + '"') -PassThru -NoNewWindow -RedirectStandardError $oldLog
    $started.Add($old)
    $null = Wait-Until { (Invoke-Helper $oldHelper 'ping').Code -eq 0 } 20000 'old agent answers PING'
    # Engine ready first, so the only error the old agent can count is the unknown command.
    $null = Wait-Until { (Invoke-Helper $oldHelper 'screen-time').Code -eq 0 } 20000 'old agent screen time engine ready'
    $q = Invoke-Helper $oldHelper 'restriction'
    Write-Host "old agent, helper restriction: exit=$($q.Code) $($q.Text)"
    Assert-True ($q.Code -eq 1 -and $q.Text -match '"error_code":"UNKNOWN_COMMAND"') 'old agent answers GET_RESTRICTION with UNKNOWN_COMMAND'
    Start-Bridge $oldHelper
    $null = Read-BridgeUntil '"type":"link","state":"connected"' 20000 'connects to the old agent'
    $line = Read-BridgeUntil ($snapRestriction + 'UNSUPPORTED"') 20000 'snapshot carries UNSUPPORTED'
    $null = Read-BridgeUntil '"type":"snapshot".*"screen_time":\{' 30000 'old agent screen time is still shown'
    $extra = 0; $links = 0; $bad = 0
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt 12000) {
        $l = Read-BridgeLine 500
        if ($null -eq $l) { continue }
        if ($l -match '"type":"link"') { $links++ }
        if ($l -match '"type":"snapshot"') { $extra++; if ($l -notmatch ($snapRestriction + 'UNSUPPORTED"')) { $bad++ } }
    }
    Assert-True ($extra -ge 4 -and $bad -eq 0) "UNSUPPORTED is stable over $extra more snapshots"
    Assert-True ($links -eq 0) 'no reconnect while talking to the old agent'
    Assert-True (Stop-Bridge) 'bridge exits cleanly'
    Start-Sleep -Seconds 1
    Stop-Process -Id $old.Id -Force
    $null = $old.WaitForExit(5000)
    $bridgeConn = @(Get-Content $oldLog | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match 'requests=\d{2,} ' })
    $bridgeConn | ForEach-Object { Write-Host "    old agent: $_" }
    Assert-True ($bridgeConn.Count -eq 1 -and $bridgeConn[0] -match 'errors=1 ') 'the old agent saw exactly one unknown command on the bridge connection'
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Write-Host '== agent log (last 60 relevant lines) =='
    Get-AgentLog | Where-Object { $_ -match 'RESTRICTION|DB_|AGENT_ST|client_|error' } | Select-Object -Last 60 | ForEach-Object { Write-Host $_ }
    throw
}
finally {
    $ErrorActionPreference = 'Continue'
    try { $null = Stop-Bridge } catch { }
    foreach ($p in $started) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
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
    Write-Host ("cleanup: service present={0} install dir present={1} temp dir present={2} processes still running={3}" -f ($null -ne (Get-Service $svc -ErrorAction SilentlyContinue)), (Test-Path $dir), (Test-Path $work), @($started | Where-Object { -not $_.HasExited }).Count)
}
exit 0
