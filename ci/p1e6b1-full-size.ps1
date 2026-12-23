# Kindora P1E.6B.1 - single-monitor FULL-SIZE restriction surface, with a REAL
# NT AUTHORITY\LocalService agent service, the real helper and the real separate
# surface process.
#
# The full-size window covers the work area of the PRIMARY monitor only. It is
# NOT topmost, takes no focus, has a title bar and a close button, installs no
# hook, swallows no input, ends no application and locks no session. It exists
# only behind the separate DEV/CI flag --dev-surface-full-size. A full-size
# window is NOT a usage restriction by itself.
#
# Test numbers = the mandatory list of the task:
#    1  without the flag no full-size window        2  the normal-sized mode is kept
#    3  full size only with the explicit DEV flag   4  covers the primary work area
#    5  not topmost                                 6  another window can be used above it
#    7  closable the normal way                     8  not reopened for the same restriction
#    9  removed when the agent says FREE           10  removed by DEV release
#   11  removed when the DEV file is removed       12  removed when the agent stops
#   13  agent restart: old state not used          14  UI really stalled -> outer watchdog
#   15  whole surface frozen -> supervisor         16  supervisor ended -> Job Object
#   17  supervisor frozen -> surface leaves        18  both frozen (ci/p1e6b1-recovery-gate.ps1 -FullSize)
#   19  usage time keeps growing while the surface dies
#   20  unsaved work: nothing is ended, input is not captured
# Every removal time below is measured WITH the full-size window; results of the
# normal-sized window are not reused as evidence.
#
# A separate time-limited process ends every test process even if this script
# hangs: the runner is never left with a window that cannot be removed.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture
)
$WorkName = 'p1e6b1-full'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
Add-Type -AssemblyName System.Windows.Forms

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
function Parse-Rect([string]$r) {
    $p = $r.Split(' ') | ForEach-Object { [int]$_ }
    return @{ L = $p[0]; T = $p[1]; R = $p[2]; B = $p[3]; W = $p[2] - $p[0]; H = $p[3] - $p[1] }
}
# The full-size window: exactly the primary work area, harmless styles.
function Assert-FullSize([string]$when) {
    $w = Parse-Rect ([KdSurface]::Rect($windowClass))
    $a = Parse-Rect ([KdSurface]::WorkArea())
    Assert-True ($w.L -eq $a.L -and $w.T -eq $a.T -and $w.R -eq $a.R -and $w.B -eq $a.B) "${when}: the window covers exactly the primary work area (window $($w.L),$($w.T) $($w.W)x$($w.H); work area $($a.L),$($a.T) $($a.W)x$($a.H))"
}
function Helper-Exit([string[]]$helperArgs, [string]$name) {
    $p = Start-Process -FilePath $helper -ArgumentList $helperArgs -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work "$name.err.txt") -RedirectStandardOutput (Join-Path $work "$name.out.txt")
    $started.Add($p)
    $null = $p.Handle
    if (-not $p.WaitForExit(8000)) { Stop-Process -Id $p.Id -Force; return -999 }
    return $p.ExitCode
}

$notRun = New-Object System.Collections.Generic.List[string]
$np = $null
try {
    Start-SafetyNet 35
    Write-Host '== Install =='
    Install-Kindora
    Start-InputPump
    $area = Parse-Rect ([KdSurface]::WorkArea())
    $desc0 = "primary work area $($area.L),$($area.T) $($area.W)x$($area.H); monitors: $([System.Windows.Forms.Screen]::AllScreens.Count)"
    Write-Host "runner: $desc0"

    Write-Host '== 1. Without any surface flag: the helper shows nothing, even while the agent is RESTRICTED =='
    Use-Logs 'noflag'
    $plain = Start-Process -FilePath $helper -ArgumentList 'activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"" -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'noflag.stderr.txt')
    $started.Add($plain); $null = $plain.Handle
    $null = Wait-Until { @(Get-HelperLog | Where-Object { $_ -match 'event=reporter_active' }).Count -ge 1 } 20000 'the helper without a surface flag reports usage'
    Write-Control (Apply-Json 400 900)
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=400 ' 20000
    Assert-NothingFor 8000 'default helper (no surface flag) while the agent is RESTRICTED'
    Assert-True (@(Get-HelperLog | Where-Object { $_ -match 'event=(supervisor_started|surface_process_started)' }).Count -eq 0) 'no supervisor and no surface process without the flag'

    Write-Host '== 3. The full-size flag is refused everywhere except activity + --dev-restriction-surface =='
    $c = Helper-Exit @('activity', '--launch', 'manual', '--dev-surface-full-size') 'flag-alone'
    Assert-True ($c -eq 2) "activity with --dev-surface-full-size but without --dev-restriction-surface is refused (exit $c)"
    $c = Helper-Exit @('bridge', '--dev-surface-full-size') 'flag-bridge'
    Assert-True ($c -eq 2) "the desktop bridge refuses the full-size flag (exit $c)"
    $rogueIn = Join-Path $work 'rogue-stdin.txt'
    [System.IO.File]::WriteAllText($rogueIn, "hello 0123456789abcdef0123456789abcdef`r`nping 0123456789abcdef0123456789abcdef 1`r`n", (New-Object System.Text.ASCIIEncoding))
    $rogueLog = Join-Path $work 'rogue.log'
    $rogue = Start-Process -FilePath $helper -ArgumentList 'surface', '--dev-surface-full-size', '--log-file', "`"$rogueLog`"" -PassThru -NoNewWindow -RedirectStandardInput $rogueIn -RedirectStandardOutput (Join-Path $work 'rogue.out.txt') -RedirectStandardError (Join-Path $work 'rogue.err.txt')
    $started.Add($rogue); $null = $rogue.Handle
    Assert-True ($rogue.WaitForExit(8000) -and $rogue.ExitCode -eq 23) "a full-size surface process started by hand is refused (exit $($rogue.ExitCode), UNSUPERVISED) although the agent is RESTRICTED"
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'it created no window'
    Write-Control (Release-Json 401)
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'agent released request 400' 250
    Stop-Process -Id $plain.Id -Force; $null = $plain.WaitForExit(5000)

    Write-Host '== 2. Only --dev-restriction-surface (no full-size flag): the NORMAL-SIZED window as before =='
    Start-SurfaceHelper 'normal'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the helper as its reporter' 250
    $null = Open-Surface 402 900
    $w = Parse-Rect ([KdSurface]::Rect($windowClass))
    Assert-True ($w.W -eq 520 -and $w.H -eq 300) "the window has the normal size 520x300 ($($w.W)x$($w.H)); it does not cover the work area $($area.W)x$($area.H)"
    Assert-True (@(Get-Surface 'surface_shown')[-1] -match ' size=normal') 'the surface process reports size=normal'
    Write-Control (Release-Json 403)
    $null = Wait-Window $false 20000 'normal window closes on release'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Stop-Process -Id $script:hp.Id -Force; $null = $script:hp.WaitForExit(5000)

    Write-Host '== 4 + 5. With --dev-surface-full-size: the window covers the primary work area, is not topmost and takes no focus =='
    $script:surfaceExtraArgs = @('--dev-surface-full-size')
    Start-SurfaceHelper 'full'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the helper as its reporter' 250
    $fgBefore = [KdSurface]::ForegroundPid()
    $delay = Open-Surface 404 900
    $child = Get-SurfacePid
    Assert-FullSize 'after opening'
    $d = [KdSurface]::Describe($windowClass).Split(' ')
    $ex = [int]$d[4]; $style = [int]$d[5]
    Assert-True (($ex -band 0x8) -eq 0) "not topmost (exStyle=0x$($ex.ToString('x')))"
    Assert-True (($ex -band 0x08000000) -ne 0) 'WS_EX_NOACTIVATE: it cannot take the focus'
    Assert-True (($style -band 0x00C00000) -eq 0x00C00000 -and ($style -band 0x00080000) -ne 0) "title bar and close button present (style=0x$($style.ToString('x')))"
    Assert-True (($style -band 0x80000000) -eq 0) 'not a borderless popup window'
    Assert-True ($d[6] -eq '0' -and [KdSurface]::ForegroundPid() -ne $child) "the window did not take the foreground (foreground pid before $fgBefore, now $([KdSurface]::ForegroundPid()))"
    Assert-True (@(Get-Surface 'surface_shown')[-1] -match ' size=full') 'the surface process reports size=full'
    Assert-True ([KdSurface]::Responds($windowClass, 1000) -ge 0) 'its message loop answers'
    Measure-Note "full-size window: opened $delay ms after the agent applied the restriction; $desc0; exStyle=0x$($ex.ToString('x')) style=0x$($style.ToString('x'))"

    Write-Host '== 6 + 20. Another application can be used above the full-size window; its unsaved work stays =='
    $np = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\notepad.exe') -PassThru
    $started.Add($np)
    $null = Wait-Until { $np.Refresh(); $np.MainWindowHandle -ne [IntPtr]::Zero } 15000 'Notepad shows its window' 100
    $nh = $np.MainWindowHandle.ToInt64()
    Assert-True ([KdSurface]::PlaceOver($nh, $area.L + 100, $area.T + 100, 500, 300)) 'Notepad placed inside the area of the full-size window'
    Start-Sleep -Milliseconds 500
    $topPid = [KdSurface]::PidAt($area.L + 350, $area.T + 250)
    Assert-True ($topPid -eq $np.Id) "Notepad is on top of the full-size window (pid on top $topPid, Notepad $($np.Id), surface $child)"
    Assert-FullSize 'while another window is above it'
    $unsaved = 'kaydedilmemis calisma 12345'
    Assert-True ([KdSurface]::SetEditText($nh, $unsaved)) 'unsaved text put into Notepad'
    $null = [KdSurface]::Foreground($nh)
    Start-Sleep -Milliseconds 400
    if ([KdSurface]::ForegroundPid() -eq $np.Id) {
        [System.Windows.Forms.SendKeys]::SendWait('{END}abc')
        Start-Sleep -Milliseconds 500
        $typed = [KdSurface]::EditText($nh)
        Assert-True ($typed -eq ($unsaved + 'abc') -or $typed -eq ('abc' + $unsaved)) "synthetic key presses reached Notepad while the full-size window was shown (text now '$typed')"
        $unsaved = $typed
        Measure-Note "6/20: with the full-size window shown, Notepad was on top and in the foreground and received synthetic key presses (text '$typed')"
        $notRun.Add('typing on a physical keyboard and clicking with a physical mouse above the full-size window (only synthetic input was sent)')
    }
    else {
        Measure-Note "6/20: Notepad was on top of the full-size window, but CI could not give it the keyboard focus (foreground pid $([KdSurface]::ForegroundPid())); key presses were not sent"
        $notRun.Add('keyboard input into another application above the full-size window (CI could not set the foreground window)')
    }
    $notRun.Add('Alt+Tab pressed on a physical keyboard (only window placement and activation by API were measured)')

    Write-Host '== 7 + 8. The user closes the full-size window the normal way -> not reopened for the same restriction =='
    Wait-Stable
    $u = Usage-Begin
    $spawned = Spawn-Count
    $t0 = Now-Ms
    Assert-True ([KdSurface]::PostClose($windowClass)) 'close request sent to the window (what the close button does)'
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 5000 'full-size window gone after the user closed it' 20
    $gone = (Now-Ms) - $t0
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the exit'
    Assert-True ((Last-Exit) -match 'event=surface_process_exited .*code=20 by=itself') 'exit code 20 (DISMISSED)'
    Assert-NothingFor 8000 'the dismissed restriction is not shown again'
    Assert-True ((Spawn-Count) -eq $spawned -and (Get-RestrictionState) -eq 'RESTRICTED') 'no new surface process; the agent is still RESTRICTED (closing the window changes nothing on the agent)'
    Measure-Note "7/8 (full size, user closed the window): gone after $gone ms; not shown again for 8 s"
    Usage-End $u 'user closed the full-size window' $true
    Write-Control (Release-Json 405)
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'agent released request 404' 250
    Start-Sleep -Seconds 2

    Write-Host '== 9. The restriction ends by itself (agent says FREE) -> the full-size window is removed =='
    $null = Open-Surface 406 20
    Assert-FullSize 'short restriction'
    $ap = @(Get-Events 'RESTRICTION_APPLIED' | Where-Object { $_ -match 'request_id=406 ' })[-1]
    $deadline = [int64]0
    if ($ap -match 'hard_deadline_wall_ms=(\d+)') { $deadline = [int64]$Matches[1] }
    $null = Wait-Window $false 40000 'full-size window closes when the time is over'
    $goneAt = Now-Ms
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 10000 'agent is FREE' 250
    Measure-Note "9 (full size, time over -> FREE): window gone $($goneAt - $deadline) ms after the deadline of the restriction"
    Assert-True (($goneAt - $deadline) -le $deadlineMs) 'removed within 10 s of the end of the restriction'
    Assert-NothingFor 6000 'after the restriction ended'

    Write-Host '== 10. DEV release -> the full-size window is removed and does not come back =='
    $null = Open-Surface 407 900
    Wait-Stable
    $u = Usage-Begin
    $spawned = Spawn-Count
    $t0 = Now-Ms
    Write-Control (Release-Json 408)
    $null = Wait-Window $false 20000 'full-size window closes on release'
    $gone = (Now-Ms) - $t0
    $rel = @(Get-Events 'RESTRICTION_RELEASED' | Where-Object { $_ -match 'reason=dev_release' })[-1]
    Measure-Note "10 (full size, DEV release): window gone $gone ms after writing the release file, $((Now-Ms) - (Ts $rel)) ms or less after the agent released (the agent polls the file every 5 s)"
    Assert-True ($gone -le $deadlineMs) 'removed within 10 s of the release'
    Assert-NothingFor 8000 'after the release'
    Assert-True ((Spawn-Count) -eq $spawned) 'no surface process was started after the release'
    Usage-End $u 'DEV release' $true

    Write-Host '== 11. DEV file removed -> the full-size window is removed =='
    $null = Open-Surface 409 900
    $t0 = Now-Ms
    Remove-Item $control
    $null = Wait-Window $false 20000 'full-size window closes after the DEV file was removed'
    $gone = (Now-Ms) - $t0
    $rem = Wait-Event 'RESTRICTION_CONTROL_REMOVED' '.' 10000
    Measure-Note "11 (full size, DEV file removed): window gone $gone ms after deleting the file"
    Assert-True ($gone -le $deadlineMs -and (Get-RestrictionState) -eq 'FREE') 'removed within 10 s; the agent is FREE'
    Assert-NothingFor 6000 'after the DEV file was removed'

    Write-Host '== 14. The UI of the full-size window really stalls -> the outer watchdog removes it =='
    $null = Open-Surface 410 900
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    $t0 = Now-Ms
    Set-Content -Path $stallUi -Value 'stall' -Encoding ASCII
    Start-Sleep -Milliseconds 600
    $hung = [KdSurface]::Responds($windowClass, 500)
    $null = Wait-Window $false $deadlineMs 'full-size window disappears although its UI thread is stalled'
    $gone = (Now-Ms) - $t0
    while (((Now-Ms) - $t0) -lt 4000) { Start-Sleep -Milliseconds 50 }
    Remove-Item $stallUi
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Write-Host "  $(Last-Exit)"
    Assert-True ($hung -lt 0) 'the stall is real: the message loop did not answer'
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=ui_stalled') 'killed because the UI thread did not respond'
    Assert-True ($gone -ge 3000 -and $gone -le $deadlineMs) "removed after the 3 s threshold and within the limit ($gone ms)"
    $back = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Assert-FullSize 'after the watchdog restart'
    Measure-Note "14 (full size, UI stalled 4 s): window gone $gone ms after the stall began (threshold 3000 ms); shown again full-size after $back ms more"
    Usage-End $u 'UI stall of the full-size window' $true

    Write-Host '== 15. Every thread of the full-size surface process frozen -> the supervisor removes it =='
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child suspended"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'frozen surface process and its full-size window are gone' 50
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 5000 'supervisor logged the kill'
    Assert-True ((Last-Exit) -match 'event=surface_process_killed .*reason=heartbeat_lost') 'killed because the heartbeat stopped'
    Measure-Note "15 (full size, whole surface process frozen): window gone after $gone ms (limit $deadlineMs ms)"
    $null = Wait-Window $true 20000 'a new surface process shows the still valid restriction'

    Write-Host '== 19. The surface process dies while usage is measured -> usage time keeps growing =='
    $child = Get-SurfacePid
    Wait-Stable
    $u = Usage-Begin
    Start-Sleep -Seconds 4
    $t0 = Now-Ms
    Stop-Process -Id $child -Force
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) } 3000 'full-size window gone with the crashed process' 20
    $gone = (Now-Ms) - $t0
    $back = Wait-Window $true 20000 'a new surface process shows the still valid restriction'
    Start-Sleep -Seconds 6
    Assert-True (-not $script:hp.HasExited) 'the helper keeps running'
    Measure-Note "19 (full size, surface process crashed): window gone after $gone ms; shown again after $back ms more"
    Usage-End $u 'surface process crashed and was replaced' $true

    Write-Host '== 12 + 13. Agent stopped -> the full-size window is removed; agent restarted -> the old state is not used =='
    $child = Get-SurfacePid
    Wait-Stable
    $t0 = Now-Ms
    sc.exe stop $svc | Out-Null
    $gone = Wait-Window $false $deadlineMs 'full-size window disappears after the agent stopped'
    $null = Wait-Until { -not (Test-Alive $child) } 8000 'surface process gone after the agent stopped' 50
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped' 250
    $fromLoss = $t0 + $gone - (Ts (@(Get-Events 'AGENT_STOP')[-1]))
    Assert-True ($fromLoss -le $deadlineMs) "removed within 10 s of losing the agent ($fromLoss ms)"
    Assert-NothingFor 5000 'while the agent is down'
    $spawned = Spawn-Count
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    $null = Wait-Until { @(Get-Sup 'supervisor_observed')[-1] -match 'verdict=free' } 20000 'supervisor saw FREE from the restarted agent'
    Assert-NothingFor 8000 'the restarted agent does not bring the old window back'
    Assert-True ((Spawn-Count) -eq $spawned -and (Get-RestrictionState) -eq 'FREE') 'no surface process after the restart; the agent is FREE'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 30000 'the restarted agent shows the helper as its reporter' 250
    Measure-Note "12/13 (full size, agent stopped): window gone $fromLoss ms after the agent's AGENT_STOP event; after the restart nothing was shown for 8 s"

    Write-Host '== 17. Supervisor (helper) FROZEN -> the full-size surface process leaves by itself =='
    $null = Open-Surface 411 900
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend([uint32]$script:hp.Id)) "helper $($script:hp.Id) suspended"
    $gone = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } $deadlineMs 'surface process leaves when its supervisor is silent' 50
    Start-Sleep -Seconds 2
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    $null = Wait-Until { (Last-Exit) -match (" pid=$child ") } 8000 'the resumed supervisor noticed the exit'
    Assert-True ((Last-Exit) -match 'code=22 ') 'exit code 22 (SUPERVISOR_LOST)'
    $back = Wait-Window $true 20000 'after resuming, the helper shows the still valid restriction again'
    Assert-FullSize 'after the supervisor was resumed'
    Measure-Note "17 (full size, supervisor frozen): window gone after $gone ms (limit $deadlineMs ms), by the surface process itself; shown again $back ms after the resume"

    Write-Host '== 16. Supervisor (helper) ended -> the Job Object removes the full-size window =='
    $child = Get-SurfacePid
    Wait-Stable
    $t0 = Now-Ms
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    $null = Wait-Until { -not (Test-Alive $child) -and -not [KdSurface]::Exists($windowClass) } 5000 'surface process and full-size window disappear with the ended helper' 20
    $gone = (Now-Ms) - $t0
    Assert-True (@(Get-SurfaceProcs).Count -eq 0) 'no orphan surface process'
    Assert-NothingFor 6000 'without a helper'
    Measure-Note "16 (full size, supervisor ended): surface process and window gone after $gone ms (Job Object)"

    Write-Host '== 20. Unsaved work of another application is untouched after every scenario =='
    $np.Refresh()
    Assert-True (-not $np.HasExited) 'Notepad (with unsaved text) was never ended'
    $now = [KdSurface]::EditText($np.MainWindowHandle.ToInt64())
    Assert-True ($now -eq $unsaved) "its unsaved text is unchanged ('$now')"
    Measure-Note "20: Notepad with unsaved text lived through $((Spawn-Count)) surface processes, 2 watchdog kills, a crash, an agent restart and a helper kill; text unchanged"
    $notRun.Add('a real application with a real unsaved document and a person working in it')

    Write-Host '== Final state =='
    Stop-Process -Id $np.Id -Force
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True (-not [KdSurface]::Exists($windowClass) -and @(Get-SurfaceProcs).Count -eq 0) 'no surface window and no surface process is left'
    $notRun.Add('Ctrl+Alt+Del and the Windows secure desktop with the full-size window shown')
    $notRun.Add('sign-out / switch user / lock / sleep with the full-size window shown')
    $notRun.Add('more than one monitor, display scaling other than the runner default (E.6B.2)')
    $notRun.Add('a real console session on real hardware (Lenovo)')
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
    Stop-SafetyNet
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
Write-Host '== NOT RUN (not verifiable on CI; never counted as passed) =='
$notRun | ForEach-Object { Write-Host "NOT RUN: $_" }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
