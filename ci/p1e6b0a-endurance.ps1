# Kindora P1E.6B.0A - endurance run of the separate restriction surface process
# with a REAL NT AUTHORITY\LocalService agent service (default 60 minutes).
#
# One background helper (activity + supervisor) runs the whole time. The
# restriction is applied and released in cycles; simulated user input keeps
# usage time growing. Measured and asserted:
#   - agent connections of the helper (must stay 2: reporter + supervisor)
#   - spontaneous disconnects, MessageTooLarge / protocol errors (must be 0)
#   - the window opening or closing when it should not (must be 0)
#   - agent and helper CPU, private memory, handles, threads
#   - number of surface processes (1 while restricted, 0 while free)
#   - watchdog false positives (must be 0)
#   - usage time growing without a gap
#
# The window is still the NORMAL-SIZED diagnostic window: not full screen, not
# topmost, blocks nothing. NOTHING here is a usage restriction.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [int]$Minutes = 60,
    # P1E.6B.1: run with the full-size window (--dev-surface-full-size).
    [switch]$FullSize,
    # P1E.6B.2: one window per monitor (--dev-surface-all-monitors) on two
    # SIMULATED monitors (parts of the runner's single display, 125 % + 100 %).
    # In every cycle one monitor is removed and added again.
    [switch]$AllMonitors
)
$WorkName = 'p1e6b0a-soak'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
if ($FullSize) { $script:surfaceExtraArgs = @('--dev-surface-full-size') }
$displays = Join-Path $work 'displays.txt'
if ($AllMonitors) { $script:surfaceExtraArgs = @('--dev-surface-all-monitors', '--dev-surface-display-file', "`"$displays`"") }
$sizeMode = $(if ($FullSize -or $AllMonitors) { 'full' } else { 'normal' })
$script:layoutA = ''
$script:layoutB = ''
$script:wantRects = ''
# Two simulated monitors: 60 % of the work area at 125 %, 40 % at 100 %.
function Set-Displays([bool]$both) {
    $p = ([KdSurface]::WorkArea()).Split(' ') | ForEach-Object { [int]$_ }
    $l = $p[0]; $t = $p[1]; $r = $p[2]; $b = $p[3]
    $cut = $l + [int][Math]::Floor(($r - $l) * 60 / 100)
    if ($both) {
        $text = "SIM1 $l $t $($cut - $l) $($b - $t) 120 primary`nSIM2 $cut $t $($r - $cut) $($b - $t) 96`n"
        $script:wantRects = "$l $t $cut $b;$cut $t $r $b"
    }
    else {
        $text = "SIM1 $l $t $($r - $l) $($b - $t) 120 primary`n"
        $script:wantRects = "$l $t $r $b"
    }
    $tmp = "$displays.tmp"
    [System.IO.File]::WriteAllText($tmp, $text, (New-Object System.Text.ASCIIEncoding))
    for ($i = 0; $i -lt 50; $i++) {
        try { Move-Item -Path $tmp -Destination $displays -Force -ErrorAction Stop; return }
        catch { Start-Sleep -Milliseconds 20 }
    }
    throw 'could not write the display file'
}

# Cycle: restricted, then free. Short runs (script check) use short cycles.
if ($Minutes -ge 10) { $restrictedSecs = 240; $freeSecs = 60 } else { $restrictedSecs = 45; $freeSecs = 15 }
$cycles = [int][Math]::Floor(($Minutes * 60) / ($restrictedSecs + $freeSecs))
if ($cycles -lt 1) { $cycles = 1 }
$hardLimitMs = ([int64]$Minutes * 60 + 900) * 1000
$rows = New-Object System.Collections.Generic.List[object]
$script:dayResets = 0
$script:prevTotal = [int64]-1
$script:prevActive = [int64]-1
$script:prevAt = [int64]0
$script:gaps = 0
$script:wrongWindow = 0
$script:wrongSize = 0
$script:layoutChanges = 0

function Proc-Stats([uint32]$id) {
    $p = Get-Process -Id $id
    return @{ Cpu = $p.TotalProcessorTime.TotalSeconds; Private = $p.PrivateMemorySize64; Handles = $p.HandleCount; Threads = $p.Threads.Count }
}
# One measurement row. $wantWindow: the window must (not) be visible now.
function Take-Sample([string]$phase, [bool]$wantWindow) {
    $a = Proc-Stats (Get-AgentPid)
    $h = Proc-Stats ([uint32]$script:hp.Id)
    $surfaces = @(Get-SurfaceProcs).Count
    $visible = Test-Window
    $st = Get-ScreenTime
    $total = Get-TotalSecs $st
    $active = [int64]$st.today.active_secs
    $now = Now-Ms
    if ($visible -ne $wantWindow -or $surfaces -ne $(if ($wantWindow) { 1 } else { 0 })) {
        $script:wrongWindow++
        Write-Host "  UNEXPECTED: phase=$phase window visible=$visible (wanted $wantWindow) surface processes=$surfaces"
    }
    if ($script:prevTotal -ge 0) {
        $dt = [int](($now - $script:prevAt) / 1000)
        if ($total -lt $script:prevTotal) {
            # Local day changed during the run: today's totals start again.
            $script:dayResets++
            Write-Host "  note: today's totals restarted ($($script:prevTotal) -> $total); day=$($st.today.day)"
        }
        else {
            $grew = $total - $script:prevTotal
            if ($grew -lt ($dt - 5) -or $grew -gt ($dt + 5)) {
                $script:gaps++
                Write-Host "  UNEXPECTED: usage time grew $grew s in $dt s"
            }
        }
    }
    $script:prevTotal = $total; $script:prevActive = $active; $script:prevAt = $now
    $row = [pscustomobject]@{
        Sec = [int]($sw.ElapsedMilliseconds / 1000); Phase = $phase
        AgentCpu = [Math]::Round($a.Cpu, 2); AgentPrivKb = [int]($a.Private / 1024); AgentHandles = $a.Handles; AgentThreads = $a.Threads
        HelperCpu = [Math]::Round($h.Cpu, 2); HelperPrivKb = [int]($h.Private / 1024); HelperHandles = $h.Handles; HelperThreads = $h.Threads
        Surfaces = $surfaces; Window = $visible; ActiveSecs = $active; TotalSecs = $total
        ReporterPid = $st.measurement.reporter.pid; ReportAgeMs = $st.measurement.last_report_age_ms
    }
    $rows.Add($row)
    Write-Host ("  t={0,5}s {1,-10} agent cpu={2}s priv={3}KB h={4} th={5} | helper cpu={6}s priv={7}KB h={8} th={9} | surfaces={10} window={11} | active={12}s total={13}s report_age={14}ms" -f $row.Sec, $phase, $row.AgentCpu, $row.AgentPrivKb, $row.AgentHandles, $row.AgentThreads, $row.HelperCpu, $row.HelperPrivKb, $row.HelperHandles, $row.HelperThreads, $surfaces, $visible, $active, $total, $row.ReportAgeMs)
    if ($st.measurement.reporter.pid -ne $script:hp.Id) { throw "FAILED: the reporter is not the background helper (pid $($st.measurement.reporter.pid))" }
}
# Waits $secs seconds with simulated input every 2 s and a sample every 30 s.
function Hold([string]$phase, [bool]$wantWindow, [int]$secs) {
    $end = $sw.ElapsedMilliseconds + ([int64]$secs * 1000)
    $nextSample = $sw.ElapsedMilliseconds + 30000
    while ($sw.ElapsedMilliseconds -lt $end) {
        if ($sw.ElapsedMilliseconds -gt $hardLimitMs) { throw "FAILED: hard time limit reached" }
        Send-Input
        if ($script:hp.HasExited) { throw "FAILED: the helper exited (code $($script:hp.ExitCode))" }
        if ($sw.ElapsedMilliseconds -ge $nextSample) { Take-Sample $phase $wantWindow; $nextSample += 30000 }
        Start-Sleep -Seconds 2
    }
}

# Result checks do not stop at the first failure: every measurement is printed.
$script:checkFailures = New-Object System.Collections.Generic.List[string]
function Check($cond, [string]$msg) {
    if ($cond) { Write-Host "OK: $msg" } else { Write-Host "CHECK FAILED: $msg"; $script:checkFailures.Add($msg) }
}

$sw = [Diagnostics.Stopwatch]::StartNew()
try {
    Start-SafetyNet ($Minutes + 20)
    Write-Host "== Install (window size: $sizeMode; planned: $Minutes min = $cycles cycles of $restrictedSecs s restricted + $freeSecs s free) =="
    Install-Kindora
    if ($AllMonitors) { Set-Displays $true }
    $agentPid = Get-AgentPid
    Start-SurfaceHelper 'soak'
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$agentPid( |$)").Count -ge 1 } 20000 "supervisor verified the agent service (pid $agentPid)"
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'helper is the active usage reporter'
    # The agent publishes the reporter with its next engine tick.
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 15000 'the agent shows the helper as its reporter' 250
    $st0 = Assert-Reporting 'at the start'
    $sw.Restart()
    Take-Sample 'start' $false
    $first = $rows[0]

    $id = 100
    $openDelays = New-Object System.Collections.Generic.List[int]
    for ($c = 1; $c -le $cycles; $c++) {
        Write-Host "== cycle $c of $cycles =="
        $openDelays.Add([int](Open-Surface $id 600)); $id++
        if ($AllMonitors) {
            # One monitor removed, then added again, in the same surface process.
            $null = Wait-Until { [KdSurface]::AllRects($windowClass) -eq $script:wantRects } 8000 "cycle ${c}: one window per monitor" 50
            $shownPid = Get-SurfacePid
            Set-Displays $false
            $null = Wait-Until { [KdSurface]::AllRects($windowClass) -eq $script:wantRects } 8000 "cycle ${c}: monitor removed -> one window" 50
            Set-Displays $true
            $null = Wait-Until { [KdSurface]::AllRects($windowClass) -eq $script:wantRects } 8000 "cycle ${c}: monitor added -> two windows" 50
            Assert-True ((Get-SurfacePid) -eq $shownPid) "cycle ${c}: the layout changed without a new surface process"
            $script:layoutChanges += 2
        }
        Hold "restricted" $true $restrictedSecs
        Assert-True (Test-Window) "cycle ${c}: the window is still shown at the end of the restricted phase"
        if ($FullSize -and [KdSurface]::Rect($windowClass) -ne [KdSurface]::WorkArea()) { $script:wrongSize++; Write-Host "  UNEXPECTED: window rect $([KdSurface]::Rect($windowClass)) is not the work area $([KdSurface]::WorkArea())" }
        if ($AllMonitors -and [KdSurface]::AllRects($windowClass) -ne $script:wantRects) { $script:wrongSize++; Write-Host "  UNEXPECTED: windows $([KdSurface]::AllRects($windowClass)) are not the monitors $($script:wantRects)" }
        Write-Control (Release-Json $id); $id++
        $null = Wait-Window $false 20000 "cycle ${c}: window closes on release"
        $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 "cycle ${c}: surface process gone"
        Hold "free" $false $freeSecs
        Assert-True (-not [KdSurface]::Exists($windowClass)) "cycle ${c}: no window at the end of the free phase"
    }
    Take-Sample 'end' $false
    $last = $rows[$rows.Count - 1]
    $elapsed = [int]($sw.ElapsedMilliseconds / 1000)
    Write-Host "== Results after $elapsed s =="

    # Baseline for growth: after the first cycle (warm-up) when the run is long.
    $base = $first
    if ($Minutes -ge 10) { $base = @($rows | Where-Object { $_.Sec -ge 300 })[0] }
    $stEnd = Assert-Reporting 'at the end'

    # --- connections --------------------------------------------------------
    $log = Get-AgentLog
    $connHelper = @($log | Where-Object { $_ -match 'event=client_connected ' -and $_ -match (" pid=$($script:hp.Id) ") }).Count
    $connAll = @($log | Where-Object { $_ -match 'event=client_connected ' }).Count
    $discHelper = @($log | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match (" pid=$($script:hp.Id) ") }).Count
    $badOutcome = @($log | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -match 'outcome=(TooManyErrors|MessageTooLarge)' })
    $withErrors = @($log | Where-Object { $_ -match 'event=client_disconnected ' -and $_ -notmatch ' errors=0 ' })
    $childVerified = @(Get-Surface 'agent_server_verified').Count
    Measure-Note "agent connections: $connAll in total; from the helper process $connHelper (reporter + supervisor), from surface processes $childVerified (one each), the rest are the script's own one-shot queries"
    Check ($connHelper -eq 2) "the helper connected exactly twice in $elapsed s (reporter + supervisor): no reconnect"
    Check ($discHelper -eq 0) 'the agent never closed or lost a helper connection'
    Check (@(Get-HelperLog | Where-Object { $_ -match 'event=connection_lost' }).Count -eq 0) 'helper: the reporting connection was never lost'
    Check (@(Get-HelperLog | Where-Object { $_ -match 'event=connected ' }).Count -eq 1) 'helper: the reporter connected once'
    Check (@(Get-Sup 'agent_server_verified').Count -eq 1 -and @(Get-Sup 'agent_server_rejected').Count -eq 0) 'supervisor: one verified connection, no rejection'
    Check ($childVerified -eq @(Get-Sup 'surface_process_started').Count -and @(Get-Surface 'agent_server_rejected').Count -eq 0) "surface processes: one verified connection per process ($childVerified), no rejection or reconnect"
    Check ($badOutcome.Count -eq 0) 'no connection ended with MessageTooLarge or TooManyErrors'
    Check ($withErrors.Count -eq 0) 'no connection had a protocol error (errors=0 on every connection)'
    Check (@(Get-HelperLog | Where-Object { $_ -match 'protocol' }).Count -eq 0 -and @(Get-ChildLog | Where-Object { $_ -match 'protocol' }).Count -eq 0) 'no protocol error in the helper or surface logs'

    # --- window and surface processes --------------------------------------
    $startedCount = @(Get-Sup 'surface_process_started').Count
    $killed = @(Get-Sup 'surface_process_killed').Count
    $exitedClean = @(Get-Sup 'surface_process_exited' ' code=0 ').Count
    $shown = @(Get-Surface 'surface_shown').Count
    $watchdog = @(Get-Surface 'surface_watchdog').Count
    $silent = @(Get-Surface 'supervisor_silent').Count
    Measure-Note "surface: $startedCount processes started for $cycles restrictions, $exitedClean exited by themselves with code 0, $killed killed by the outer watchdog, $shown times shown, in-process watchdog events $watchdog, unexpected window states at samples $($script:wrongWindow)"
    Check ($startedCount -eq $cycles -and $shown -eq $cycles) 'one surface process and one window per restriction: nothing opened or closed needlessly'
    Check ($exitedClean -eq $cycles) 'every surface process exited by itself with code 0 (restriction ended)'
    Check ($killed -eq 0 -and $watchdog -eq 0 -and $silent -eq 0) 'no watchdog fired (no false positive)'
    Check (@(Get-Sup 'surface_process_start_failed').Count -eq 0) 'no surface process failed to start'
    Check ($script:wrongWindow -eq 0) 'the window state was as expected at every sample'
    $sizeShown = @(Get-Surface 'surface_shown' " size=$sizeMode( |`$)").Count
    Measure-Note "window size: $sizeMode; shown with that size $sizeShown times; work area $([KdSurface]::WorkArea()); wrong size at the end of a restricted phase: $($script:wrongSize)"
    if ($AllMonitors) {
        $logged = @(Get-Surface 'surface_layout').Count
        Measure-Note "all-monitors mode on two SIMULATED monitors ($($script:wantRects)): $($script:layoutChanges) layout changes requested, $logged logged by the surface processes"
        Check ($logged -eq $script:layoutChanges) "every layout change was applied exactly once ($logged of $($script:layoutChanges))"
    }
    Check ($sizeShown -eq $shown -and $script:wrongSize -eq 0) "every window had the $sizeMode size"
    $sorted = @($openDelays | Sort-Object)
    Measure-Note "open delay over $($sorted.Count) restrictions: min $($sorted[0]) ms, median $($sorted[[int]($sorted.Count / 2)]) ms, max $($sorted[-1]) ms"

    # --- usage time ---------------------------------------------------------
    $acq = @(Get-Events 'REPORTER_ACQUIRED').Count; $rel = @(Get-Events 'REPORTER_RELEASED').Count; $tak = @(Get-Events 'REPORTER_TAKEOVER').Count
    Check ($acq -eq 1 -and $rel -eq 0 -and $tak -eq 0) "single reporter the whole time (acquired $acq, released $rel, takeover $tak)"
    Check ($stEnd.measurement.reporter.since_ms -eq $st0.measurement.reporter.since_ms) 'the reporter lease was never lost (same lease since the start)'
    Check ($script:gaps -eq 0) 'usage time grew with the clock between all samples (no gap, no double counting)'
    Check ($script:dayResets -le 1) "at most one day change during the run ($($script:dayResets))"
    if ($script:dayResets -eq 0) {
        $activeGrew = $last.ActiveSecs - $first.ActiveSecs; $totalGrew = $last.TotalSecs - $first.TotalSecs
        Measure-Note "usage time: active +$activeGrew s, all states +$totalGrew s in $elapsed s"
        Check ([Math]::Abs($totalGrew - $elapsed) -le 10) "measured time matches the clock ($totalGrew s of $elapsed s)"
        Check ($activeGrew -ge [int]($elapsed * 0.9)) "active usage kept growing ($activeGrew s of $elapsed s)"
    }
    else { Measure-Note 'usage time: the local day changed during the run; per-sample growth was checked instead of the total' }

    # --- CPU, memory, handles, threads ---------------------------------------
    $agentCpuPct = [Math]::Round(100 * ($last.AgentCpu - $first.AgentCpu) / $elapsed, 3)
    $helperCpuPct = [Math]::Round(100 * ($last.HelperCpu - $first.HelperCpu) / $elapsed, 3)
    Measure-Note "CPU over $elapsed s: agent $agentCpuPct % ($($last.AgentCpu - $first.AgentCpu) s), helper $helperCpuPct % ($($last.HelperCpu - $first.HelperCpu) s) of one core"
    Measure-Note "agent (baseline t=$($base.Sec)s -> end): private $($base.AgentPrivKb) -> $($last.AgentPrivKb) KB, handles $($base.AgentHandles) -> $($last.AgentHandles), threads $($base.AgentThreads) -> $($last.AgentThreads)"
    Measure-Note "helper (baseline t=$($base.Sec)s -> end): private $($base.HelperPrivKb) -> $($last.HelperPrivKb) KB, handles $($base.HelperHandles) -> $($last.HelperHandles), threads $($base.HelperThreads) -> $($last.HelperThreads)"
    $maxAgent = ($rows | Measure-Object -Property AgentPrivKb -Maximum).Maximum; $maxHelper = ($rows | Measure-Object -Property HelperPrivKb -Maximum).Maximum
    Measure-Note "peak private memory: agent $maxAgent KB, helper $maxHelper KB; samples $($rows.Count)"
    Check ($agentCpuPct -lt 2 -and $helperCpuPct -lt 2) 'agent and helper each used less than 2 % of one core'
    Check (($last.AgentPrivKb - $base.AgentPrivKb) -lt 8192) 'agent private memory did not grow by 8 MB or more'
    Check (($last.HelperPrivKb - $base.HelperPrivKb) -lt 4096) 'helper private memory did not grow by 4 MB or more'
    Check (($last.AgentHandles - $base.AgentHandles) -lt 40 -and ($last.HelperHandles - $base.HelperHandles) -lt 40) 'handle counts stay bounded'
    Check (($last.AgentThreads - $base.AgentThreads) -le 3 -and ($last.HelperThreads - $base.HelperThreads) -le 3) 'thread counts stay bounded'
    Check ((Get-AgentPid) -eq $agentPid) 'the agent is the same process as at the start'

    # --- UI step timing and heartbeats (OBS-016) -----------------------------
    # Each surface process logs its counters every 30 s and when it stops; the
    # last line of each process holds its totals.
    $finals = New-Object System.Collections.Generic.List[string]
    $lastStats = $null
    foreach ($l in (Get-ChildLog)) {
        if ($l -match 'event=surface_started ') { if ($lastStats) { $finals.Add($lastStats) }; $lastStats = $null }
        elseif ($l -match 'event=surface_stats ') { $lastStats = $l }
    }
    if ($lastStats) { $finals.Add($lastStats) }
    $bucket = @(0, 0, 0, 0, 0); $ticks = [int64]0; $gapMax = [int64]0; $stepMax = [int64]0; $injectedUi = [int64]0; $perProc = @()
    foreach ($l in $finals) {
        if ($l -match ' ui_ticks=(\d+) ui_gaps_le250_le500_le1000_le3000_gt3000=(\d+)/(\d+)/(\d+)/(\d+)/(\d+) ui_gap_max_ms=(\d+) ui_step_max_us=(\d+) ui_injected_stalls=(\d+)') {
            $ticks += [int64]$Matches[1]
            for ($i = 0; $i -lt 5; $i++) { $bucket[$i] += [int64]$Matches[2 + $i] }
            if ([int64]$Matches[7] -gt $gapMax) { $gapMax = [int64]$Matches[7] }
            if ([int64]$Matches[8] -gt $stepMax) { $stepMax = [int64]$Matches[8] }
            $injectedUi += [int64]$Matches[9]
            $perProc += "$($Matches[7])"
        }
    }
    Measure-Note "UI steps of $($finals.Count) surface processes: $ticks steps; gap between steps <=250 ms: $($bucket[0]), <=500 ms: $($bucket[1]), <=1000 ms: $($bucket[2]), <=3000 ms: $($bucket[3]), >3000 ms: $($bucket[4]); longest gap $gapMax ms (per process: $($perProc -join ', ')); longest single step $stepMax us; injected stalls $injectedUi"
    Check ($finals.Count -eq $cycles -and $ticks -gt 0) "every surface process reported its UI step counters ($($finals.Count) of $cycles)"
    # A gap over 1 s is evidence, not a failure: only a gap over the 3 s threshold
    # may end a surface process (checked below with the kills).
    Measure-Note "UI step gaps over 1 s: $($bucket[3] + $bucket[4]) (over 3 s: $($bucket[4]))"
    Check ($bucket[4] -eq 0) "no gap over the 3 s threshold between UI steps (longest $gapMax ms)"
    Check ($injectedUi -eq 0) 'no UI stall was injected in this run'
    $supStats = @(Get-Sup 'supervisor_stats')
    $hbGapMax = [int64]-1; $hbOver = [int64]-1; $uiAgeMax = [int64]-1; $hbTotal = [int64]-1
    if ($supStats.Count -gt 0 -and $supStats[-1] -match ' heartbeats=(\d+) .* hb_gap_max_ms=(\d+) hb_gaps_over_1s=(\d+) ui_age_max_ms=(\d+)') {
        $hbTotal = [int64]$Matches[1]; $hbGapMax = [int64]$Matches[2]; $hbOver = [int64]$Matches[3]; $uiAgeMax = [int64]$Matches[4]
    }
    Measure-Note "heartbeats (latest supervisor counters): $hbTotal received, longest gap $hbGapMax ms (expected 500 ms, timeout 3000 ms), gaps over 1 s: $hbOver; highest UI age reported while the window was visible: $uiAgeMax ms (kill threshold 3000 ms)"
    Check ($hbGapMax -ge 0 -and $hbGapMax -lt 3000) "heartbeats were never interrupted up to the timeout (longest gap $hbGapMax ms)"
    Check ($uiAgeMax -ge 0 -and $uiAgeMax -le 3000) "the reported UI age never passed the kill threshold (max $uiAgeMax ms)"

    # --- every watchdog kill and UI gap, with the surface log around it ------
    $kills = @(Get-Sup 'surface_process_killed')
    $gapsUi = @(Get-Surface 'surface_ui_gap')
    Measure-Note "watchdog kills: $($kills.Count); UI gaps over 1 s logged by surface processes: $($gapsUi.Count)"
    $gapsUi | ForEach-Object { Write-Host "  $_" }
    foreach ($k in $kills) {
        Write-Host "  KILL: $k"
        $at = Ts $k
        Write-Host '  -- surface log, 15 s before the kill --'
        Get-ChildLog | Where-Object { $t = Ts $_; $t -ge ($at - 15000) -and $t -le ($at + 3000) } | ForEach-Object { Write-Host "     $_" }
        Write-Host '  -- helper log, 15 s before the kill --'
        Get-HelperLog | Where-Object { $t = Ts $_; $t -ge ($at - 15000) -and $t -le ($at + 3000) } | ForEach-Object { Write-Host "     $_" }
    }
    if ($script:checkFailures.Count -gt 0) {
        Write-Host '== measurements =='
        $measures | ForEach-Object { Write-Host $_ }
        throw ("FAILED: {0} check(s): {1}" -f $script:checkFailures.Count, ($script:checkFailures -join ' | '))
    }

    Write-Host '== Final state =='
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True (@(Get-Events 'RESTRICTION_APPLIED').Count -eq $cycles) "exactly $cycles restrictions were applied"
    Assert-True (-not [KdSurface]::Exists($windowClass) -and @(Get-SurfaceProcs).Count -eq 0) 'no surface window and no surface process is left'
    $script:failed = $false
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Show-Logs
    throw
}
finally {
    Remove-Kindora
    Stop-SafetyNet
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
