# Kindora P1E.6B.1 - SAFETY PRE-GATE, run with the EXISTING normal-sized window
# before any full-size window is opened.
#
# The worst case of the separate surface process (ADR-0016 section 21): the
# supervisor (activity helper) AND the surface process are frozen together, the
# agent has already lifted the restriction, and the window cannot close itself.
# This script produces that state on purpose and checks which ways out exist.
#
# What CI can measure (a real interactive session, no physical keyboard, no
# secure desktop):
#   R1  the stale window really stays (no mechanism removes it)
#   R2  another window can be placed above it (it is not topmost)
#   R3  Task Manager can be started and shows a window while both are frozen
#   R4  ending the frozen surface process removes the window
#   R5  ending the frozen helper removes the window (Job Object)
#   R6  what Windows reports about the frozen window (hung / ghost window) and
#       whether the system "end task" call removes it
# What CI can NOT verify is printed as NOT RUN and is never counted as passed:
#   a physical Alt+Tab, Ctrl+Alt+Del and the secure desktop, the Task Manager
#   UI operated by a person, sign-out, a person closing the ghost window.
#
# A separate time-limited process ends every test process even if this script
# hangs: the runner is never left with a window that cannot be removed.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    # Run the gate with the full-size window (only after the gate passed with
    # the normal window).
    [switch]$FullSize
)
$WorkName = 'p1e6b1-gate'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
if ($FullSize) { $script:surfaceExtraArgs = @('--dev-surface-full-size') }
$mode = $(if ($FullSize) { 'full-size' } else { 'normal-sized' })

function Rect-Of {
    $r = [KdSurface]::Rect($windowClass)
    if ($r -eq '') { return $null }
    $p = $r.Split(' ') | ForEach-Object { [int]$_ }
    return @{ L = $p[0]; T = $p[1]; R = $p[2]; B = $p[3]; Cx = [int](($p[0] + $p[2]) / 2); Cy = [int](($p[1] + $p[3]) / 2) }
}
# Freezes the helper and its surface process together, then lets the agent
# lift the restriction. Returns the frozen surface pid.
function Freeze-Both([int]$applyId) {
    $null = Open-Surface $applyId 900
    $child = Get-SurfacePid
    Wait-Stable
    Assert-True ([KdSurface]::Suspend([uint32]$script:hp.Id)) "helper $($script:hp.Id) frozen (every thread)"
    Assert-True ([KdSurface]::Suspend($child)) "surface process $child frozen (every thread)"
    Write-Control (Release-Json ($applyId + 1))
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'the agent lifted the restriction (FREE)' 250
    return $child
}
function Notepad-Window {
    $np = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\notepad.exe') -PassThru
    $started.Add($np)
    $null = Wait-Until { $np.Refresh(); $np.MainWindowHandle -ne [IntPtr]::Zero } 15000 'Notepad shows its window' 100
    return $np
}

$notRun = New-Object System.Collections.Generic.List[string]
try {
    Start-SafetyNet 25
    Write-Host "== Install ($mode window) =="
    Install-Kindora
    Start-InputPump
    Start-SurfaceHelper 'gate'
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the agent shows the helper as its reporter' 250

    Write-Host '== R1. Supervisor and surface frozen together, agent lifted the restriction -> the window STAYS =='
    $child = Freeze-Both 300
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $stayed = $true
    while ($sw.ElapsedMilliseconds -lt 20000) {
        if (-not [KdSurface]::Exists($windowClass)) { $stayed = $false; break }
        Start-Sleep -Milliseconds 250
    }
    $rect = Rect-Of
    Measure-Note "R1 ($mode): with both processes frozen and the agent FREE the window was still there after $([int]($sw.ElapsedMilliseconds / 1000)) s: $stayed (window $($rect.R - $rect.L) x $($rect.B - $rect.T) at $($rect.L),$($rect.T); work area $([KdSurface]::WorkArea()))"
    Assert-True $stayed 'expected and documented: nothing removes the window while both processes are frozen (no guarantee is claimed)'
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'the agent itself is FREE: only the stale window is left'

    Write-Host '== R2. Another window can be placed above the stale window (it is not topmost) =='
    $ex = [int]([KdSurface]::Describe($windowClass).Split(' ')[4])
    Assert-True (($ex -band 0x8) -eq 0) "the stale window is not topmost (exStyle=0x$($ex.ToString('x')))"
    $np = Notepad-Window
    Assert-True ([KdSurface]::PlaceOver($np.MainWindowHandle.ToInt64(), $rect.L, $rect.T, ($rect.R - $rect.L), ($rect.B - $rect.T))) 'Notepad moved over the stale window'
    Start-Sleep -Milliseconds 500
    $topPid = [KdSurface]::PidAt($rect.Cx, $rect.Cy)
    Measure-Note "R2 ($mode): after starting Notepad and placing it over the stale window, the window on top at the centre belongs to pid $topPid (Notepad pid $($np.Id), frozen surface pid $child); foreground window pid $([KdSurface]::ForegroundPid())"
    Assert-True ($topPid -eq $np.Id) 'another application covers the stale window: the user can keep working above it'
    $notRun.Add('Alt+Tab pressed on a physical keyboard (CI has no keyboard; only window placement by API was measured)')

    Write-Host '== R3. Task Manager can be started while both are frozen =='
    $tm = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32\Taskmgr.exe') -PassThru
    $tmShown = $false
    try { $null = Wait-Until { $tm.Refresh(); $tm.MainWindowHandle -ne [IntPtr]::Zero } 15000 'Task Manager shows its window' 100; $tmShown = $true } catch { Write-Host "  note: $_" }
    Measure-Note "R3 ($mode): Task Manager started while both processes were frozen: window shown = $tmShown (pid $($tm.Id))"
    if (-not $tm.HasExited) { Stop-Process -Id $tm.Id -Force -ErrorAction SilentlyContinue }
    Assert-True $tmShown 'Task Manager starts and shows a window next to the stale window'
    $notRun.Add('Task Manager operated by a person (select the process, End task) and Ctrl+Shift+Esc on a physical keyboard')

    Write-Host '== R4. Ending the frozen surface process (what "End task" does) removes the window =='
    $t0 = Now-Ms
    & taskkill.exe /PID $child /F | Out-Null
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) -and -not (Test-Alive $child) } 5000 'window gone after the frozen surface process was ended' 20
    Measure-Note "R4 ($mode): taskkill of the frozen surface process -> window gone after $((Now-Ms) - $t0) ms"
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    $spawned = @(Get-Sup 'surface_process_started').Count
    Assert-NothingFor 8000 'after the helper was resumed (the agent is FREE)'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq $spawned) 'the resumed helper did not start a surface process again'
    if (-not $np.HasExited) { Stop-Process -Id $np.Id -Force }
    $null = Assert-Reporting 'after recovery by ending the surface process'

    Write-Host '== R5. Ending the frozen HELPER removes the frozen surface process and the window (Job Object) =='
    $child = Freeze-Both 302
    $t0 = Now-Ms
    & taskkill.exe /PID $script:hp.Id /F | Out-Null
    $null = Wait-Until { -not [KdSurface]::Exists($windowClass) -and -not (Test-Alive $child) } 5000 'window and frozen surface process gone after the frozen helper was ended' 20
    Measure-Note "R5 ($mode): taskkill of the frozen helper -> frozen surface process and window gone after $((Now-Ms) - $t0) ms (Job Object)"
    Assert-True (@(Get-SurfaceProcs).Count -eq 0) 'no orphan surface process'

    Write-Host '== R6. What Windows reports about the frozen window; the system end-task call =='
    Start-SurfaceHelper 'gate2'
    $null = Wait-Until { (Get-ScreenTime).measurement.reporter.pid -eq $script:hp.Id } 20000 'the new helper reports' 250
    $child = Freeze-Both 304
    # Windows marks a window as hung after about 5 s without message handling,
    # once something asks it for an answer.
    $hung = 0; $ghost = $false
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt 15000) {
        $null = [KdSurface]::Responds($windowClass, 200)
        $hung = [KdSurface]::Hung($windowClass)
        $ghost = [KdSurface]::Exists('Ghost')
        if ($hung -eq 1 -and $ghost) { break }
        Start-Sleep -Milliseconds 500
    }
    $rect = Rect-Of
    Measure-Note "R6 ($mode): Windows reports the frozen window as hung = $hung after $([int]($sw.ElapsedMilliseconds / 1000)) s; a system ghost window exists = $ghost; window on top at its centre has class '$([KdSurface]::ClassAt($rect.Cx, $rect.Cy))'"
    $t0 = Now-Ms
    $ended = [KdSurface]::EndTaskOf($windowClass)
    $goneBy = 'the system end-task call'
    try { $null = Wait-Until { -not [KdSurface]::Exists($windowClass) -and -not (Test-Alive $child) } 8000 'window gone after the system end-task call' 20 }
    catch {
        $goneBy = 'taskkill (the end-task call did not remove it)'
        & taskkill.exe /PID $child /F | Out-Null
        $null = Wait-Until { -not [KdSurface]::Exists($windowClass) -and -not (Test-Alive $child) } 5000 'window gone after taskkill' 20
    }
    Measure-Note "R6 ($mode): end-task call returned $ended; window gone after $((Now-Ms) - $t0) ms by $goneBy"
    $notRun.Add('a person clicking the close button of the not-responding (ghost) window and choosing "Close the program"')
    Assert-True ([KdSurface]::Resume([uint32]$script:hp.Id)) 'helper resumed'
    Assert-NothingFor 6000 'after the helper was resumed (the agent is FREE)'
    $null = Assert-Reporting 'at the end'

    $notRun.Add('Ctrl+Alt+Del and the Windows secure desktop (CI cannot send the secure attention sequence or see that desktop)')
    $notRun.Add('sign-out / switch user while both are frozen (it would end the CI session)')
    $notRun.Add('a real console session on real hardware (Lenovo)')

    Write-Host '== Final state =='
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)
    Stop-Agent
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
Write-Host '== NOT RUN (not verifiable on CI; never counted as passed) =='
$notRun | ForEach-Object { Write-Host "NOT RUN: $_" }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
