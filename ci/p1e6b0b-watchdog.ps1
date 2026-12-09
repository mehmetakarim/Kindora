# Kindora P1E.6B.0B (OBS-016) - watchdog reliability of the separate restriction
# surface process, with a REAL NT AUTHORITY\LocalService agent service.
#
# Two behaviours are verified SEPARATELY:
#   FALSE POSITIVE: file system / diagnostics access is slow or frozen while the
#     UI message loop is healthy -> the watchdog must NOT end the surface, the
#     window stays the same window, heartbeats continue.
#   TRUE POSITIVE: the UI message loop really does not answer for more than 3 s
#     -> the outer watchdog ends the surface process and the window is gone.
#
# Scenarios (numbers = test plan of the task):
#    1  DEV file system access delayed for 5 s              (false positive)
#    3  UI fast, diagnostics thread frozen for 20 s         (false positive)
#    2  UI message loop really stalled for 4 s              (true positive)
#    4  every thread of the surface process frozen
#    9  surface process crashed
#   10  no window after the restriction was released
#    8  surface process left normally (user closed the window)
#    7  agent stopped / restarted
#    5  activity helper frozen
#    6  activity helper terminated
# Every scenario measures how long the window takes to disappear and how the
# usage time kept growing.
#
# The window is still the NORMAL-SIZED diagnostic window: not full screen, not
# topmost, blocks nothing. NOTHING here is a usage restriction.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture
)
$WorkName = 'p1e6b0b-watchdog'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')

function Usage-Begin { return @{ St = (Get-ScreenTime); At = (Now-Ms) } }
# Records how usage time grew since $b. $strict: the helper lived the whole
# time, so the accounted time must match the clock and the lease must be kept.
function Usage-End($b, [string]$label, [bool]$strict) {
    $st = Get-ScreenTime
    $wall = [int][Math]::Round(((Now-Ms) - $b.At) / 1000)
    $grew = (Get-TotalSecs $st) - (Get-TotalSecs $b.St)
    $active = [int64]$st.today.active_secs - [int64]$b.St.today.active_secs
    Write-Host ("  usage before: {0} | after: {1} | measurement: {2}" -f ($b.St.today | ConvertTo-Json -Compress), ($st.today | ConvertTo-Json -Compress), ($st.measurement | ConvertTo-Json -Compress -Depth 4))
    Measure-Note "usage time, ${label}: all states +$grew s (active +$active s) in $wall s of wall time; reporter pid $($st.measurement.reporter.pid), last report $($st.measurement.last_report_age_ms) ms ago"
    if ($strict -and $grew -ge 0) {
        Assert-True ([Math]::Abs($grew - $wall) -le 5) "${label}: accounted time matches the clock ($grew s of $wall s)"
        Assert-True ($st.measurement.reporter.pid -eq $script:hp.Id -and $st.measurement.reporter.since_ms -eq $b.St.measurement.reporter.since_ms) "${label}: the helper is still the single reporter with the same lease"
        Assert-True ($st.measurement.last_report_age_ms -lt 5000) "${label}: reports are current"
    }
}
function Kill-Count { return @(Get-Sup 'surface_process_killed').Count }
function Start-Count { return @(Get-Sup 'surface_process_started').Count }
# Latest value of a field in the newest line of an event (-1 = none).
function Last-Field([string[]]$lines, [string]$field) {
    if ($lines.Count -eq 0) { return [int64]-1 }
    if ($lines[-1] -match (" " + $field + "=(\d+)")) { return [int64]$Matches[1] }
    return [int64]-1
}
# Holds a healthy window for $ms and probes it every 250 ms: visible, the same
# window, the same process, and its message loop answers.
function Hold-Healthy([int]$ms, [uint32]$child, [long]$hwnd, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $worst = 0; $probes = 0
    while ($sw.ElapsedMilliseconds -lt $ms) {
        $r = [KdSurface]::Responds($windowClass, 1000)
        if ($r -lt 0) { throw "FAILED: ${what}: the message loop did not answer within 1 s" }
        if ($r -gt $worst) { $worst = $r }
        if (-not (Test-Window)) { throw "FAILED: ${what}: the window is not visible" }
        if ([KdSurface]::Handle($windowClass) -ne $hwnd) { throw "FAILED: ${what}: the window was created again" }
        if (-not (Test-Alive $child)) { throw "FAILED: ${what}: the surface process ended" }
        $probes++
        Start-Sleep -Milliseconds 250
    }
    Write-Host "OK: ${what}: $probes probes in $ms ms, window visible and the same, slowest message loop answer $worst ms"
    return $worst
}

try {
    Write-Host '== Install =='
    Install-Kindora
    $agentPid = Get-AgentPid
    Start-SurfaceHelper 'wd'
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$agentPid( |$)").Count -ge 1 } 20000 "supervisor verified the agent service (pid $agentPid)"
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'helper is the active usage reporter'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 15000 'the agent shows the helper as its reporter' 250
    # Usage time is classified from user input (time after the last input stays
    # pending until the next input or the idle threshold). CI has no keyboard or
    # mouse: a separate process moves the pointer one pixel and back every 2 s
    # for the whole run, as the other scripts do inline.
    $pump = 'Add-Type -Namespace KdCi -Name Pump -MemberDefinition ''[DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, System.UIntPtr e);''; while ($true) { [KdCi.Pump]::mouse_event(1, 1, 0, 0, [UIntPtr]::Zero); [KdCi.Pump]::mouse_event(1, -1, 0, 0, [UIntPtr]::Zero); Start-Sleep -Seconds 2 }'
    $pumpFile = Join-Path $work 'input-pump.ps1'
    Set-Content -Path $pumpFile -Value $pump -Encoding ASCII
    $pumpProc = Start-Process -FilePath 'powershell.exe' -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$pumpFile`"" -PassThru -WindowStyle Hidden
    $started.Add($pumpProc)
    Start-Sleep -Seconds 5
    $st0 = Assert-Reporting 'at the start'

    Write-Host '== 1. FALSE POSITIVE: DEV file system access delayed for 5 s, UI healthy -> nothing happens to the window =='
    $null = Open-Surface 100 900
    $child = Get-SurfacePid
    $hwnd = [KdSurface]::Handle($windowClass)
    Wait-Stable
    $u = Usage-Begin
    $kills0 = Kill-Count; $spawned0 = Start-Count
    $before = @(Get-Surface 'surface_diag_stall_started').Count
    Set-Content -Path $stallDiag -Value 'stall' -Encoding ASCII
    $null = Wait-Until { @(Get-Surface 'surface_diag_stall_started').Count -gt $before } 3000 'the diagnostics thread is stuck in its file access' 50
    $worst1 = Hold-Healthy 5000 $child $hwnd 'diagnostics access delayed 5 s'
    Remove-Item $stallDiag
    $null = Wait-Until { @(Get-Surface 'surface_diag_stall_ended').Count -gt $before } 3000 'the diagnostics thread continued' 50
    Write-Host "  $(@(Get-Surface 'surface_diag_stall_ended')[-1])"
    Assert-True ((Kill-Count) -eq $kills0 -and (Start-Count) -eq $spawned0) 'the watchdog ended nothing and no surface process was started'
    Assert-True (@(Get-Surface 'surface_ui_gap').Count -eq 0) 'the UI thread logged no step gap over 1 s'
    Measure-Note "false positive 1 (diagnostics access delayed 5 s): window disappeared 0 times, watchdog kills 0, slowest message loop answer $worst1 ms"
    Usage-End $u 'diagnostics delayed 5 s' $true

    Write-Host '== 3. FALSE POSITIVE: diagnostics thread frozen for 20 s while a UI stall is requested -> the UI stays fast =='
    $u = Usage-Begin
    $before = @(Get-Surface 'surface_diag_stall_started').Count
    Set-Content -Path $stallDiag -Value 'stall' -Encoding ASCII
    $null = Wait-Until { @(Get-Surface 'surface_diag_stall_started').Count -gt $before } 3000 'the diagnostics thread is frozen' 50
    # The stall request is on disk for 12 s, but the only thread that reads it
    # is frozen: the UI thread never touches the file system.
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    $worst3 = Hold-Healthy 12000 $child $hwnd 'diagnostics frozen, stall file present'
    Remove-Item $stallUi
    $worst3b = Hold-Healthy 8000 $child $hwnd 'diagnostics frozen'
    if ($worst3b -gt $worst3) { $worst3 = $worst3b }
    Remove-Item $stallDiag
    $null = Wait-Until { @(Get-Surface 'surface_diag_stall_ended').Count -gt $before } 3000 'the diagnostics thread continued' 50
    Write-Host "  $(@(Get-Surface 'surface_diag_stall_ended')[-1])"
    $null = Hold-Healthy 3000 $child $hwnd 'after the diagnostics thread continued'
    Assert-True ((Kill-Count) -eq $kills0 -and (Start-Count) -eq $spawned0) 'the watchdog ended nothing and no surface process was started'
    Assert-True (@(Get-Surface 'surface_ui_stall_ended').Count -eq 0) 'the UI thread was never stalled by the request it could not see'
    Assert-True (@(Get-Surface 'surface_ui_gap').Count -eq 0) 'the UI thread logged no step gap over 1 s'
    # The next periodic counters of both sides (every 30 s) cover the two tests.
    $supBefore = @(Get-Sup 'supervisor_stats').Count; $surBefore = @(Get-Surface 'surface_stats').Count
    $null = Wait-Until { @(Get-Sup 'supervisor_stats').Count -gt $supBefore -and @(Get-Surface 'surface_stats').Count -gt $surBefore } 40000 'next counters of the supervisor and the surface process' 500
    $sup = @(Get-Sup 'supervisor_stats'); $sur = @(Get-Surface 'surface_stats')
    Write-Host "  $($sup[-1])"; Write-Host "  $($sur[-1])"
    $hbGapMax = Last-Field $sup 'hb_gap_max_ms'; $hbOver = Last-Field $sup 'hb_gaps_over_1s'; $uiAgeMax = Last-Field $sup 'ui_age_max_ms'
    $uiGapMax = Last-Field $sur 'ui_gap_max_ms'; $uiStepMax = Last-Field $sur 'ui_step_max_us'; $uiInjected = Last-Field $sur 'ui_injected_stalls'
    Assert-True ($hbGapMax -ge 0 -and $hbGapMax -lt 3000) "heartbeats never paused near the 3 s timeout (longest gap $hbGapMax ms, gaps over 1 s: $hbOver)"
    Assert-True ($uiAgeMax -ge 0 -and $uiAgeMax -lt 1000) "the UI age reported to the supervisor stayed under 1 s (max $uiAgeMax ms; kill threshold 3000 ms)"
    Assert-True ($uiGapMax -ge 0 -and $uiGapMax -lt 1000 -and $uiInjected -eq 0) "UI steps stayed regular (longest gap between steps $uiGapMax ms, longest step $uiStepMax us, injected stalls $uiInjected)"
    Measure-Note "false positive 3 (diagnostics frozen 20 s, stall file present 12 s): window disappeared 0 times, watchdog kills 0, slowest message loop answer $worst3 ms; heartbeat gap max $hbGapMax ms; UI age max $uiAgeMax ms; UI step gap max $uiGapMax ms; UI step max $uiStepMax us"
    Usage-End $u 'diagnostics frozen 20 s' $true

    Write-Host '== 2. TRUE POSITIVE: the UI message loop really stalls for 4 s -> the outer watchdog ends the surface process =='
    $u = Usage-Begin
    Assert-True ([KdSurface]::Responds($windowClass, 1000) -ge 0) 'before: the message loop answers'
    $t0 = Now-Ms
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    Start-Sleep -Milliseconds 600
    $hung = [KdSurface]::Responds($windowClass, 500)
    $null = Wait-Window $false $deadlineMs 'window disappears although the UI thread is stalled'
    $gone = (Now-Ms) - $t0
    while (((Now-Ms) - $t0) -lt 4000) { Start-Sleep -Milliseconds 50 }
    Remove-Item $stallUi
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Assert-True ($hung -lt 0) 'during the stall the message loop did not answer (the stall is real, seen from outside the process)'
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=ui_stalled') 'the supervisor killed the process because its UI thread did not respond'
    $killUiAge = [int64]-1
    if ((Last-Exit) -match 'ui_age_ms=(\d+)') { $killUiAge = [int64]$Matches[1] }
    Assert-True ($killUiAge -gt 3000) "the heartbeat behind the kill reported a UI age over the 3 s threshold ($killUiAge ms)"
    Assert-True ($gone -ge 3000 -and $gone -le $deadlineMs) "the window was removed after the 3 s threshold, not earlier, and within the limit ($gone ms)"
    Assert-True (-not (Test-Alive $child)) "the stalled surface process (pid $child) is gone"
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the agent is still RESTRICTED'
    $back = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Assert-True ((Get-SurfacePid) -ne $child -and (Kill-Count) -eq ($kills0 + 1)) "exactly one kill; a NEW process (pid $(Get-SurfacePid)) shows the window"
    Measure-Note "true positive 2 (UI stalled 4 s): window gone $gone ms after the stall began (threshold 3000 ms, limit $deadlineMs ms), kill reason ui_stalled, reported UI age $killUiAge ms; window back after $back ms more"
    Usage-End $u 'real UI stall' $true

    Write-Host '== 4. Every thread of the surface process frozen -> the outer watchdog terminates it =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child suspended"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'suspended surface process and its window are gone' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=heartbeat_lost') 'the supervisor killed the process because its heartbeat stopped'
    Measure-Note "4 (whole surface process frozen): window gone after $gone ms (limit $deadlineMs ms), kill reason heartbeat_lost"
    $null = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Usage-End $u 'surface process frozen' $true

    Write-Host '== 9. Surface process crashes -> window gone at once, helper keeps measuring =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $t0 = Now-Ms
    Stop-Process -Id $child -Force
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 3000 'window gone with the crashed process' 20
    $gone = (Now-Ms) - $t0
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=surface_process_exited ' -and $_ -match (" pid=$child ") }).Count -ge 1 } 5000 'supervisor noticed the crash'
    $crash = @(Get-HelperLog | Where-Object { $_ -match 'event=surface_process_exited ' -and $_ -match (" pid=$child ") })[-1]
    Write-Host "  $crash"
    Assert-True ($crash -match 'by=itself' -and $crash -notmatch 'code=0 ') 'the supervisor recorded an abnormal exit it did not cause'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    $back = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Measure-Note "9 (surface process crashed): window gone after $gone ms; shown again by a new process after $back ms more"
    Usage-End $u 'surface process crashed' $true

    Write-Host '== 10. Restriction released -> the window closes and does NOT come back =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $spawned = Start-Count
    $t0 = Now-Ms
    Write-Control (Release-Json 101)
    $null = Wait-Window $false 20000 'window closes on release'
    $gone = (Now-Ms) - $t0
    $rel = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $null = Wait-Until { -not (Test-Alive $child) } 8000 'surface process exits after the release' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=0 ') 'the surface process left by itself with code 0'
    Assert-NothingFor 12000 'after the release'
    Assert-True ((Start-Count) -eq $spawned -and (Get-RestrictionState) -eq 'FREE') 'no surface process was started after the release; the agent is FREE'
    Measure-Note "10 (released): window gone $gone ms after writing the release file (the agent polls the file every 5 s); not shown again for 12 s"
    Usage-End $u 'release' $true

    Write-Host '== 8. Surface process leaves normally (user closes the window) -> not reopened for the same restriction =='
    $null = Open-Surface 102 900
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $spawned = Start-Count
    $t0 = Now-Ms
    Assert-True ([KdSurface]::PostClose($windowClass)) 'close request sent to the window (what the close button does)'
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'window gone after the user closed it' 20
    $gone = (Now-Ms) - $t0
    $null = Wait-Until { -not (Test-Alive $child) } 5000 'surface process exits after the user closed the window' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=20 by=itself') 'exit code 20 (DISMISSED)'
    Assert-NothingFor 8000 'the dismissed restriction is not shown again'
    Assert-True ((Start-Count) -eq $spawned -and (Get-RestrictionState) -eq 'RESTRICTED') 'no new surface process; the agent is still RESTRICTED'
    Measure-Note "8 (normal exit, user closed the window): window gone after $gone ms, exit code 20; not shown again for 8 s"
    Usage-End $u 'normal exit' $true
    Write-Control (Release-Json 103)
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'agent released request 102' 250
    Start-Sleep -Seconds 2

    Write-Host '== 7. Agent stopped while the window is shown -> gone; agent restarted -> the old window does not return =='
    $null = Open-Surface 104 900
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $t0 = Now-Ms
    sc.exe stop $svc | Out-Null
    $gone = Wait-Window $false $deadlineMs 'window disappears after the agent stopped'
    $null = Wait-Until { -not (Test-Alive $child) } 8000 'surface process is gone after the agent stopped' 50
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    $stopTs = Ts (@(Get-Events 'AGENT_STOP')[-1])
    $fromLoss = $t0 + $gone - $stopTs
    Write-Host "  $(Last-Exit)"
    Assert-True ($fromLoss -le $deadlineMs) "window gone within 10 s of losing the agent ($fromLoss ms)"
    Assert-NothingFor 5000 'while the agent is down'
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running while the agent is down'
    $spawned = Start-Count
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed')[-1] -match 'verdict=free' } 20000 'supervisor saw FREE from the restarted agent'
    Assert-NothingFor 8000 'the restarted agent does not bring the old window back'
    Assert-True ((Start-Count) -eq $spawned -and (Get-RestrictionState) -eq 'FREE') 'no surface process after the restart; the agent is FREE'
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 2 } 30000 'helper reports to the restarted agent'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 15000 'the restarted agent shows the helper as its reporter' 250
    Measure-Note "7 (agent stopped): window gone $fromLoss ms after the agent's AGENT_STOP event ($gone ms after 'sc stop'; limit $deadlineMs ms); after the restart nothing was shown for 8 s"
    Usage-End $u 'agent stopped and restarted (the agent itself was down: not expected to match the clock)' $false
    $null = Assert-Reporting 'after the agent restart'

    Write-Host '== 5. Activity helper FROZEN (not dead) -> the surface process leaves by itself =='
    $null = Open-Surface 105 900
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    Assert-True ([KdSurface]::Suspend([uint32]$script:hp.Id)) "helper $($script:hp.Id) suspended (the outer watchdog itself is frozen)"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'surface process leaves when its supervisor is silent' 50
    Start-Sleep -Seconds 2
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    $null = Wait-Until { @(Get-Surface 'surface_child_exit' 'reason=supervisor_silent').Count -ge 1 } 5000 'surface process logged why it left'
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 8000 'the resumed supervisor noticed the exit'
    Write-Host "  $(Last-Exit)"
    Assert-True ((Last-Exit) -match 'code=22 ') 'exit code 22 (SUPERVISOR_LOST)'
    $back = Wait-Window $true 20000 'after resuming, the helper shows the still valid restriction again'
    Start-Sleep -Seconds 3
    $null = Assert-Reporting 'after the helper was resumed'
    Measure-Note "5 (helper frozen): window gone after $gone ms (limit $deadlineMs ms), by the surface process itself; shown again $back ms after the helper was resumed"
    Usage-End $u 'helper frozen and resumed (a frozen helper cannot report: not expected to match the clock)' $false

    Write-Host '== 6. Activity helper terminated -> the Job Object removes the surface process and the window =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $t0 = Now-Ms
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $null = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } 5000 'surface process and its window disappear with the killed helper' 20
    $gone = (Now-Ms) - $t0
    Assert-True (@(Get-SurfaceProcs).Count -eq 0) 'no orphan surface process'
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent is still RESTRICTED (killing the helper changed nothing)'
    Assert-NothingFor 6000 'without a helper'
    $st = Get-ScreenTime
    Measure-Note "6 (helper terminated): surface process and window gone after $gone ms; 6 s later the agent reports source '$($st.measurement.source)', last report $($st.measurement.last_report_age_ms) ms ago"
    Start-SurfaceHelper 'wd2'
    $back = Wait-Window $true 20000 'a new helper shows the still active restriction'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the new helper as its reporter' 250
    $null = Assert-Reporting 'with the new helper'
    Measure-Note "6: a newly started helper showed the window again after $back ms and took over reporting"
    Usage-End $u 'helper terminated and a new one started (no reporter in between: not expected to match the clock)' $false

    Write-Host '== Final state =='
    Write-Control (Release-Json 106)
    $null = Wait-Window $false 20000 'window closes on the final release'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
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
    Remove-Item $stallUi, $stallDiag -ErrorAction SilentlyContinue
    Remove-Kindora
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
