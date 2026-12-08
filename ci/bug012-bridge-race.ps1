# Kindora BUG-012 - deterministic reproduction of the screen time start race
# on real Windows, and verification of the fix.
#
# The new agent is started with --dev-engine-start-gate: its screen time engine
# does not publish a status until the gate file exists, so GET_SCREEN_TIME
# returns UNAVAILABLE for as long as the test wants (no timing assumptions).
#
#   Part 1 (reproduction): the PUBLISHED P1D helper (p1d-windows-test.1) runs
#     as the desktop bridge against that agent. After the gate opens, its
#     snapshots must STILL carry no screen time: the old helper treats
#     UNAVAILABLE as "unsupported" for the whole connection (BUG-012).
#   Part 2 (fix): the new helper in the same situation shows screen time on
#     the SAME connection, repeated -Rounds times.
#
# OBS-013 - measurement validity. The old helper only keeps UNAVAILABLE for
# the lifetime of ONE connection: if it reconnects (for any reason) it asks
# again and legitimately shows screen time. Such an attempt says nothing about
# the bug or the fix, so every attempt is classified from connection evidence
# (bridge "link connected" events AND the agent's own client_connected lines):
#
#   VALID   - the helper used exactly one connection for the whole attempt.
#   INVALID - more than one connection (or too few samples): the attempt is
#             repeated, at most -MaxInvalid times per part.
#   Reproduction PASS: a VALID old-helper attempt with 0 screen time snapshots.
#   Fix PASS: a VALID new-helper attempt with screen time, -Rounds times.
#   A VALID attempt with the wrong outcome is FAIL. Running out of retries is
#   INCONCLUSIVE. Neither is ever reported as PASS; both end with exit code 1.
#   The two parts are judged independently of each other.
#
#   Part 0 (-DemonstrateReconnect) shows the mechanism on real processes: the
#   old helper is frozen until the agent drops its idle connection; after it
#   reconnects it DOES show screen time. That attempt must be classified
#   INVALID. It is a check of the harness and of the OBS-013 explanation, not
#   of the product, and does not count towards Part 1.
#
# Only processes started by this script are stopped; its temp files are removed.
# Kept ASCII-only for Windows PowerShell 5.1.

param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [int]$Rounds = 5,
    [int]$MaxInvalid = 3,
    [switch]$DemonstrateReconnect,
    [string]$SummaryFile = ''
)

$ErrorActionPreference = 'Stop'
$tag = 'p1d-windows-test.1'
$zipName = 'Kindora-P1D-Windows-x64.zip'
$zipSha = '1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9'
$summary = New-Object System.Collections.Generic.List[string]
$started = New-Object System.Collections.Generic.List[System.Diagnostics.Process]

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}

$bin = (Resolve-Path $BinDir).Path
$work = Join-Path $env:RUNNER_TEMP 'bug012'
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $work | Out-Null

# Only used by Part 0: freeze and thaw a process started by this script.
Add-Type -Namespace Kindora -Name Native -MemberDefinition @'
[DllImport("ntdll.dll")] public static extern int NtSuspendProcess(System.IntPtr process);
[DllImport("ntdll.dll")] public static extern int NtResumeProcess(System.IntPtr process);
'@
$forcedIdleTimeoutMs = 5000
$forcedFreezeMs = 9000

function Start-Agent([string]$dir, [string]$gate, [string]$data, [int]$idleTimeoutMs = 0) {
    $extra = @()
    if ($idleTimeoutMs -gt 0) { $extra = @('--idle-timeout-ms', "$idleTimeoutMs") }
    $p = Start-Process -FilePath (Join-Path $dir 'kindora-agent.exe') -ArgumentList (@('console', '--data-dir', "`"$data`"", '--dev-engine-start-gate', "`"$gate`"") + $extra) -PassThru -NoNewWindow -RedirectStandardError (Join-Path $dir 'agent.log')
    $started.Add($p)
    return $p
}

function Start-Bridge([string]$dir) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = Join-Path $dir 'kindora-helper.exe'
    $psi.Arguments = 'bridge'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    # The bridge logs link transitions (with the reason) on stderr; it is read
    # to the end after the process exits and printed as evidence.
    $script:bridgeErr = $p.StandardError.ReadToEndAsync()
    $started.Add($p)
    return $p
}

# Reads bridge stdout lines for up to $ms or until $until returns true.
# One pending ReadLineAsync is kept across calls.
$script:pending = $null
function Read-Bridge($bridge, [int]$ms, [scriptblock]$until) {
    $lines = New-Object System.Collections.Generic.List[string]
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ($null -eq $script:pending) { $script:pending = $bridge.StandardOutput.ReadLineAsync() }
        $left = [Math]::Max(1, $ms - [int]$sw.ElapsedMilliseconds)
        if (-not $script:pending.Wait([Math]::Min($left, 500))) { continue }
        $l = $script:pending.Result
        $script:pending = $null
        if ($null -eq $l) { break }
        $lines.Add($l)
        if ($until -and (& $until $lines)) { break }
    }
    return , $lines
}

function Count-Match($lines, [string]$regex) { return @($lines | Where-Object { $_ -match $regex }).Count }

$snapNoSt = '"type":"snapshot"(?!.*"screen_time")'
$snapSt = '"type":"snapshot".*"screen_time":\{'
$connected = '"type":"link","state":"connected"'

$timeoutGatedMs = 40000

# One attempt: agent with a closed gate, bridge connects, gate opens. Returns
# the observations; it does not judge them (see Get-Verdict).
# $forceReconnect (Part 0 only): after the gate opens the helper is frozen for
# longer than the agent's (shortened) idle timeout, so the agent closes the
# connection and the helper has to reconnect.
function Invoke-Scenario([string]$dir, [string]$label, [int]$afterGateMs, [bool]$forceReconnect = $false) {
    $gate = Join-Path $dir 'engine.gate'
    $data = Join-Path $dir 'data'
    Remove-Item $gate, $data -Recurse -Force -ErrorAction SilentlyContinue
    $script:pending = $null
    $script:bridgeErr = $null
    $r = @{ Shown = 0; AfterSnaps = 0; Gated = 0; EarlyShown = 0; Connections = 0; AgentConnections = -1; Ms = 0; Evidence = @() }
    $idle = 0
    if ($forceReconnect) { $idle = $forcedIdleTimeoutMs }
    $agent = Start-Agent $dir $gate $data $idle
    $bridge = Start-Bridge $dir
    try {
        $all = New-Object System.Collections.Generic.List[string]
        $before = Read-Bridge $bridge $timeoutGatedMs { param($ls) (Count-Match $ls $snapNoSt) -ge 3 }
        $all.AddRange($before)
        $r.Gated = Count-Match $before $snapNoSt
        $r.EarlyShown = Count-Match $before $snapSt
        Set-Content -Path $gate -Value 'go' -Encoding ASCII
        if ($forceReconnect) {
            $null = [Kindora.Native]::NtSuspendProcess($bridge.Handle)
            Start-Sleep -Milliseconds $forcedFreezeMs
            $null = [Kindora.Native]::NtResumeProcess($bridge.Handle)
            Write-Host "[$label] helper was frozen for $forcedFreezeMs ms (agent idle timeout $forcedIdleTimeoutMs ms)"
        }
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $after = Read-Bridge $bridge $afterGateMs { param($ls) (Count-Match $ls $snapSt) -ge 1 }
        $all.AddRange($after)
        $r.Shown = Count-Match $after $snapSt
        $r.AfterSnaps = Count-Match $after '"type":"snapshot"'
        $r.Connections = Count-Match $all $connected
        $r.Ms = $sw.ElapsedMilliseconds
    }
    finally {
        try { $bridge.StandardInput.Close() } catch { }
        if (-not $bridge.WaitForExit(5000)) { Stop-Process -Id $bridge.Id -Force -ErrorAction SilentlyContinue; $null = $bridge.WaitForExit(5000) }
        if (-not $agent.HasExited) { Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue; $null = $agent.WaitForExit(5000) }
        # Connection evidence, independent of what the helper reports about itself.
        $ev = New-Object System.Collections.Generic.List[string]
        $agentLog = Join-Path $dir 'agent.log'
        if (Test-Path $agentLog) {
            $lines = @(Get-Content $agentLog)
            $r.AgentConnections = @($lines | Where-Object { $_ -match 'event=client_connected ' }).Count
            foreach ($l in @($lines | Where-Object { $_ -match 'event=(client_connected|client_disconnected|connection_rejected|screen_time_start_released) ' })) { $ev.Add("agent: $l") }
        }
        if ($null -ne $script:bridgeErr -and $script:bridgeErr.Wait(3000)) {
            foreach ($l in @($script:bridgeErr.Result -split "`r?`n" | Where-Object { $_ -match 'event=bridge_' })) { $ev.Add("helper: $l") }
        }
        $r.Evidence = $ev.ToArray()
    }
    Write-Host ("[{0}] timeouts: gated<={1} ms, after gate<={2} ms | gated snapshots={3} early screen time={4} | after gate: snapshots={5} with_screen_time={6} in {7} ms | connections: helper={8} agent={9}" -f $label, $timeoutGatedMs, $afterGateMs, $r.Gated, $r.EarlyShown, $r.AfterSnaps, $r.Shown, $r.Ms, $r.Connections, $r.AgentConnections)
    foreach ($l in $r.Evidence) { Write-Host "    $l" }
    return $r
}

# Classifies one attempt. $expectShown: $false for the old helper (the bug
# must show), $true for the fixed helper.
function Get-Verdict($r, [bool]$expectShown) {
    if ($r.Connections -ne 1 -or $r.AgentConnections -ne 1) {
        return @{ Verdict = 'INVALID'; Why = "helper used more than one connection (helper=$($r.Connections) agent=$($r.AgentConnections)); a new connection asks again, so the attempt proves nothing" }
    }
    if ($r.Gated -lt 3) { return @{ Verdict = 'INVALID'; Why = "only $($r.Gated) snapshots while the engine was gated (timeout)" } }
    if ($r.EarlyShown -ne 0) { return @{ Verdict = 'FAIL'; Why = 'screen time was shown before the gate opened' } }
    if ($expectShown) {
        if ($r.Shown -ge 1) { return @{ Verdict = 'PASS'; Why = "screen time on the same connection after $($r.Ms) ms" } }
        return @{ Verdict = 'FAIL'; Why = "no screen time on the same connection ($($r.AfterSnaps) snapshots)" }
    }
    if ($r.Shown -ge 1) { return @{ Verdict = 'FAIL'; Why = 'the old helper showed screen time on the SAME connection: the reproduction premise does not hold' } }
    if ($r.AfterSnaps -lt 3) { return @{ Verdict = 'INVALID'; Why = "only $($r.AfterSnaps) snapshots after the gate opened (timeout)" } }
    return @{ Verdict = 'PASS'; Why = "$($r.AfterSnaps) snapshots after the gate opened, 0 with screen time, one connection" }
}

# Repeats attempts until $need valid PASS results. Returns PASS, FAIL or
# INCONCLUSIVE (retry limit reached) - never PASS by default.
function Invoke-Part([string]$dir, [string]$label, [bool]$expectShown, [int]$need, [int]$afterGateMs) {
    $passed = 0; $invalid = 0; $attempt = 0
    $times = New-Object System.Collections.Generic.List[int]
    $result = 'INCONCLUSIVE'
    while ($true) {
        $attempt++
        $r = Invoke-Scenario $dir "$label attempt $attempt" $afterGateMs
        $v = Get-Verdict $r $expectShown
        Write-Host ("{0}: [{1} attempt {2}] {3}" -f $v.Verdict, $label, $attempt, $v.Why)
        if ($v.Verdict -eq 'FAIL') { $result = 'FAIL'; break }
        if ($v.Verdict -eq 'INVALID') {
            $invalid++
            if ($invalid -gt $MaxInvalid) { $result = 'INCONCLUSIVE'; break }
            continue
        }
        $passed++
        $times.Add([int]$r.Ms)
        if ($passed -ge $need) { $result = 'PASS'; break }
    }
    return @{ Result = $result; Passed = $passed; Invalid = $invalid; Attempts = $attempt; Times = $times; Why = $v.Why }
}

# Self-check of the classification on recorded/synthetic observations, so the
# rules are exercised on every run even when no attempt happens to be invalid.
# The first case is the OBS-013 failure (run 47957945351, attempt 1).
function Test-Verdict([string]$name, $obs, [bool]$expectShown, [string]$want) {
    $base = @{ Shown = 0; AfterSnaps = 9; Gated = 3; EarlyShown = 0; Connections = 1; AgentConnections = 1; Ms = 0 }
    foreach ($k in $obs.Keys) { $base[$k] = $obs[$k] }
    $got = (Get-Verdict $base $expectShown).Verdict
    if ($got -ne $want) { throw "FAILED: classification self-check '$name': expected $want, got $got" }
    Write-Host "OK: classification self-check: $name -> $got"
}
Test-Verdict 'old helper reconnected and then showed screen time (OBS-013)' @{ Shown = 1; Connections = 2; AgentConnections = 2 } $false 'INVALID'
Test-Verdict 'old helper, one connection, never shows screen time' @{ } $false 'PASS'
Test-Verdict 'old helper shows screen time on the same connection' @{ Shown = 1 } $false 'FAIL'
Test-Verdict 'old helper, too few samples after the gate' @{ AfterSnaps = 1 } $false 'INVALID'
Test-Verdict 'agent saw two connections although the helper reported one' @{ AgentConnections = 2 } $false 'INVALID'
Test-Verdict 'fixed helper recovers on the same connection' @{ Shown = 1 } $true 'PASS'
Test-Verdict 'fixed helper never recovers on one connection' @{ } $true 'FAIL'
Test-Verdict 'fixed helper recovered only after reconnecting' @{ Shown = 1; Connections = 2; AgentConnections = 2 } $true 'INVALID'
Test-Verdict 'agent log missing' @{ AgentConnections = -1 } $true 'INVALID'

$repro = @{ Result = 'NOT RUN' }
$fix = @{ Result = 'NOT RUN' }
$failure = $null
try {
    Write-Host '== Part 1: published P1D helper (old code) against the gated agent =='
    $zip = Join-Path $work $zipName
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri "https://github.com/mehmetakarim/Kindora/releases/download/$tag/$zipName" -OutFile $zip -UseBasicParsing
    Assert-True ((Get-FileHash $zip -Algorithm SHA256).Hash.ToLower() -eq $zipSha) 'release zip SHA-256 matches the recorded value'
    $pkg = Join-Path $work 'p1d'
    Expand-Archive $zip -DestinationPath $pkg -Force
    # The agent only accepts kindora-helper.exe from its own directory.
    $oldDir = Join-Path $work 'old-helper'
    New-Item -ItemType Directory $oldDir | Out-Null
    Copy-Item (Join-Path $bin 'kindora-agent.exe') $oldDir
    Copy-Item (Join-Path $pkg 'kindora-helper.exe') $oldDir
    if ($DemonstrateReconnect) {
        Write-Host '== Part 0: harness check - a reconnected old helper shows screen time and is INVALID =='
        $r = Invoke-Scenario $oldDir 'old helper, forced reconnect' 20000 $true
        $v = Get-Verdict $r $false
        Write-Host ("{0}: [old helper, forced reconnect] {1}" -f $v.Verdict, $v.Why)
        Assert-True ($r.Connections -ge 2 -and $r.AgentConnections -ge 2) "the frozen helper had to reconnect (helper=$($r.Connections) agent=$($r.AgentConnections))"
        Assert-True (@($r.Evidence | Where-Object { $_ -match 'outcome=IdleTimeout' }).Count -ge 1) 'the agent closed the first connection for idleness'
        Assert-True ($r.Shown -ge 1) 'OBS-013 mechanism confirmed: after reconnecting, the OLD helper shows screen time'
        Assert-True ($v.Verdict -eq 'INVALID') 'such an attempt is classified INVALID (neither PASS nor FAIL)'
        $summary.Add("OBS013 mechanism (forced reconnect of the published $tag helper): connections=$($r.Connections), screen time shown=$($r.Shown) -> classified INVALID")
    }
    $repro = Invoke-Part $oldDir 'old helper' $false 1 20000
    $summary.Add("BUG012 reproduction (published $tag helper): $($repro.Result) - attempts=$($repro.Attempts) invalid(reconnected/timeout)=$($repro.Invalid) - $($repro.Why)")

    # Part 2 is judged on its own: it runs whatever Part 1 concluded.
    Write-Host "== Part 2: fixed helper, $Rounds valid rounds =="
    $newDir = Join-Path $work 'new-helper'
    New-Item -ItemType Directory $newDir | Out-Null
    Copy-Item (Join-Path $bin 'kindora-agent.exe'), (Join-Path $bin 'kindora-helper.exe') $newDir
    $fix = Invoke-Part $newDir 'fixed helper' $true $Rounds 30000
    $summary.Add("BUG012 fix: $($fix.Result) - $($fix.Passed)/$Rounds valid rounds show screen time on the same connection; attempts=$($fix.Attempts) invalid=$($fix.Invalid); ms after engine start: $($fix.Times -join ', ')")
}
catch {
    $failure = "$_"
    Write-Host "ERROR: $failure"
}
finally {
    $ErrorActionPreference = 'Continue'
    foreach ($p in $started) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
    Start-Sleep -Milliseconds 500
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host ("cleanup: processes started={0} still running={1} temp dir removed={2}" -f $started.Count, @($started | Where-Object { -not $_.HasExited }).Count, (-not (Test-Path $work)))
}

if ($SummaryFile) { $summary | Add-Content -Path $SummaryFile -Encoding ASCII }
$summary | ForEach-Object { Write-Host $_ }
Write-Host ("RESULT: reproduction={0} fix={1}" -f $repro.Result, $fix.Result)
if ($null -ne $failure -or $repro.Result -ne 'PASS' -or $fix.Result -ne 'PASS') {
    Write-Host 'RESULT: NOT PASS (FAIL or INCONCLUSIVE is never counted as PASS)'
    exit 1
}
exit 0
