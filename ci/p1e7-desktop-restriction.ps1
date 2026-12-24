# Kindora P1.E.7 - the REAL Tauri desktop app shows the restriction state of
# the REAL LocalService agent, read-only, through its own helper bridge:
#
#   T-01  desktop starts, connects through kindora-helper bridge: FREE
#   T-02  DEV apply -> the desktop reports RESTRICTED (state of the agent)
#   T-03  agent stops while restricted -> the desktop drops the state (no
#         stale RESTRICTED); agent starts -> the desktop shows what the agent
#         says NOW (compared with a direct read-only query)
#   T-04  DEV release -> FREE
#   T-05  a short restriction expires in the agent -> RESTRICTED, then FREE
#   T-06  the desktop never created a restriction screen, never wrote the DEV
#         control file and started exactly one helper (bridge), no surface
#   T-07  agent without the feature flag -> DISABLED
#   T-08  closing the desktop ends its helper; the service keeps running
#
# The desktop log carries only state names and diagnostic codes
# (event=restriction_view), never remaining time or usage data; the script
# checks that too. Synthetic GitHub runner, one virtual display: this is NOT a
# Lenovo test. The script removes only what it created.
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$DesktopExe
)
$WorkName = 'p1e7-desktop'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
$DesktopExe = (Resolve-Path $DesktopExe).Path
$desk = Join-Path $dir 'kindora-desktop.exe'
$dlogDir = Join-Path $env:LOCALAPPDATA 'app.kindora.desktop.preview\logs'
$dlog = Join-Path $dlogDir 'desktop.log'
$results = New-Object System.Collections.Generic.List[string]
$script:dp = $null

function Get-DesktopLog { if (Test-Path $dlog) { return @(Get-Content $dlog) } ; return @() }
function Get-Views { return @(Get-DesktopLog | Where-Object { $_ -match ' event=restriction_view ' }) }
function Last-View {
    $v = @(Get-Views)
    if ($v.Count -eq 0) { return '' }
    if ($v[-1] -match ' state=(\S+)') { return $Matches[1] }
    return '?'
}
function Count-View([string]$state) { return @(Get-Views | Where-Object { $_ -match (" state=" + $state + "( |$)") }).Count }
# Waits until the desktop logged a NEW transition into $state.
function Wait-View([string]$state, [int]$before, [int]$ms) {
    $t = Wait-Until { (Count-View $state) -gt $before -and (Last-View) -eq $state } $ms "desktop shows $state" 200
    Write-Host ("OK: desktop shows {0} ({1} ms): {2}" -f $state, $t, @(Get-Views)[-1])
    return $t
}
function Step([string]$id, [string]$name) {
    $results.Add("PASS     $id  $name")
    Write-Host "== PASS $id $name =="
}
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
function Desktop-Children {
    return @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($script:dp.Id)" | Where-Object { $_.Name -eq 'kindora-helper.exe' })
}

try {
    Start-SafetyNet 20
    Install-Kindora
    Copy-Item $DesktopExe $desk
    Remove-Item $dlog -ErrorAction SilentlyContinue
    Remove-Item ($dlog + '.1') -ErrorAction SilentlyContinue
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'agent: FREE before the desktop starts'

    Write-Host ''
    Write-Host '== T-01 the desktop connects through its helper and shows FREE =='
    $script:dp = Start-Process -FilePath $desk -PassThru
    $started.Add($script:dp)
    $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count -ge 1 } 60000 'desktop connected via helper' 250
    $null = Wait-View 'FREE' 0 15000
    $kids = @(Desktop-Children)
    Assert-True ($kids.Count -eq 1) "exactly one helper child of the desktop (found $($kids.Count))"
    Assert-True ($kids[0].CommandLine -match ' bridge\s*$') "the helper child runs the bridge role ($($kids[0].CommandLine))"
    $helperPid = $kids[0].ProcessId
    Step 'T-01' 'desktop connected, FREE'

    Write-Host ''
    Write-Host '== T-02 DEV apply: the desktop reports RESTRICTED =='
    $n = Count-View 'RESTRICTED'
    Write-Control (Apply-Json 7101 600)
    $controlHash = Sha $control
    $controlTime = (Get-Item $control).LastWriteTimeUtc
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=7101 ' 20000
    $t = Wait-View 'RESTRICTED' $n 15000
    Measure-Note "apply -> desktop RESTRICTED: $t ms after the agent event was seen"
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'agent: RESTRICTED (direct read-only query)'
    Start-Sleep -Seconds 5
    Assert-True ((Last-View) -eq 'RESTRICTED') 'the desktop stays RESTRICTED while the agent is'
    Assert-True ((Count-View 'RESTRICTED') -eq ($n + 1)) 'one log line per transition, not per snapshot'
    Step 'T-02' 'RESTRICTED shown from the agent'

    Write-Host ''
    Write-Host '== T-03 agent stops while restricted: the state is dropped; after the restart the desktop shows what the agent says now =='
    $none = Count-View 'none'
    $connects = @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count
    Stop-Agent
    $t = Wait-View 'none' $none 20000
    Measure-Note "agent stop -> desktop drops the restriction state: $t ms"
    Assert-True (@(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Disconnected') }).Count -ge 1) 'desktop log: agent link Disconnected'
    $script:dp.Refresh()
    Assert-True (-not $script:dp.HasExited) 'the desktop keeps running without the agent'
    Start-Sleep -Seconds 3
    Assert-True ((Last-View) -eq 'none') 'no stale RESTRICTED while the agent is down'
    $views = @(Get-Views).Count
    Start-Agent
    $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count -gt $connects } 40000 'desktop reconnects' 250
    $null = Wait-Until { @(Get-Views).Count -gt $views -and (Last-View) -ne 'none' -and (Last-View) -ne 'UNAVAILABLE' } 30000 'desktop shows a settled state after the restart' 250
    $agentNow = Get-RestrictionState
    $null = Wait-Until { (Last-View) -eq $agentNow } 10000 "desktop equals the agent after the restart ($agentNow)" 250
    Write-Host "OK: after the agent restart the agent says $agentNow and the desktop shows $(Last-View)"
    Measure-Note "state after an agent restart during a restriction: $agentNow (desktop shows the same)"
    Step 'T-03' "reconnect: state dropped, then re-read from the agent ($agentNow)"

    Write-Host ''
    Write-Host '== T-04 DEV release: FREE =='
    if ($agentNow -ne 'RESTRICTED') {
        $n = Count-View 'RESTRICTED'
        Write-Control (Apply-Json 7102 600)
        $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=7102 ' 20000
        $null = Wait-View 'RESTRICTED' $n 15000
    }
    $n = Count-View 'FREE'
    Write-Control (Release-Json 7103)
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $t = Wait-View 'FREE' $n 15000
    Measure-Note "release -> desktop FREE: $t ms after the agent event was seen"
    Step 'T-04' 'release shown as FREE'

    Write-Host ''
    Write-Host '== T-05 a short restriction ends in the agent: RESTRICTED, then FREE without any request =='
    $r = Count-View 'RESTRICTED'
    $f = Count-View 'FREE'
    Write-Control (Apply-Json 7104 15)
    $controlHash = Sha $control
    $controlTime = (Get-Item $control).LastWriteTimeUtc
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=7104 ' 20000
    $null = Wait-View 'RESTRICTED' $r 15000
    $null = Wait-View 'FREE' $f 40000
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'agent: FREE after the expiry'
    Step 'T-05' 'expiry in the agent shown as FREE'

    Write-Host ''
    Write-Host '== T-06 read-only: no restriction screen, no write to the DEV file, one bridge helper =='
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'no restriction surface window exists (the desktop does not rebuild it)'
    Assert-True ((Sha $control) -eq $controlHash -and (Get-Item $control).LastWriteTimeUtc -eq $controlTime) 'the DEV control file is exactly as the test wrote it'
    $kids = @(Desktop-Children)
    Assert-True ($kids.Count -eq 1 -and $kids[0].ProcessId -eq $helperPid) 'still the same single helper child'
    $surf = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.CommandLine -match ' surface( |$)' })
    Assert-True ($surf.Count -eq 0) 'no surface process was started'
    $leak = @(Get-DesktopLog | Where-Object { $_ -match 'remaining|active_secs|request_id|hard_deadline|duration_secs' })
    Assert-True ($leak.Count -eq 0) "the desktop log holds no remaining time, usage or request data ($($leak.Count) lines)"
    $bad = @(Get-Views | Where-Object { $_ -notmatch ' state=(none|FREE|RESTRICTED|DISABLED|UNAVAILABLE|UNSUPPORTED)( detail=[a-z0-9_-]+)?$' })
    Assert-True ($bad.Count -eq 0) "restriction_view lines carry only a state and a code ($($bad -join ' | '))"
    Step 'T-06' 'desktop is read-only and builds no restriction screen'

    Write-Host ''
    Write-Host '== T-07 agent without the feature flag: DISABLED =='
    $n = Count-View 'DISABLED'
    Stop-Agent
    Set-BinPath ''
    Start-Agent
    $null = Wait-View 'DISABLED' $n 40000
    Assert-True ((Get-RestrictionState) -eq 'DISABLED') 'agent: DISABLED (direct read-only query)'
    Assert-True (@(Get-Views)[-1] -match ' detail=[a-z0-9_]+$') "DISABLED carries the agent's reason code ($(@(Get-Views)[-1]))"
    Step 'T-07' 'feature off shown as DISABLED'

    Write-Host ''
    Write-Host '== T-08 closing the desktop ends its helper; the service keeps running =='
    $script:dp.Refresh()
    Assert-True ($script:dp.MainWindowHandle -ne [IntPtr]::Zero) 'desktop has a normal top-level window'
    Assert-True ($script:dp.CloseMainWindow()) 'WM_CLOSE delivered to the desktop window'
    Assert-True ($script:dp.WaitForExit(15000)) 'desktop exits after the window close'
    Start-Sleep -Milliseconds 500
    Assert-True ($null -eq (Get-Process -Id $helperPid -ErrorAction SilentlyContinue)) 'helper child exited with the desktop'
    Assert-True ((Get-Service $svc).Status -eq 'Running') 'closing the desktop does not stop the agent service'
    Step 'T-08' 'clean close'

    $script:failed = $false
}
catch {
    Write-Host "ERROR: $_"
    Write-Host $_.ScriptStackTrace
    Show-Logs
}
finally {
    Write-Host ''
    Write-Host '== desktop log =='
    Get-DesktopLog | Select-Object -Last 120 | ForEach-Object { Write-Host $_ }
    Stop-SafetyNet
    Remove-Kindora { if ($script:dp -and -not $script:dp.HasExited) { Stop-Process -Id $script:dp.Id -Force -ErrorAction SilentlyContinue } ; Remove-Item $dlog, ($dlog + '.1') -Force -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host '== MEASURES =='
    $measures | ForEach-Object { Write-Host "MEASURE: $_" }
    Write-Host '== RESULTS (synthetic Windows CI, one virtual display; not the Lenovo) =='
    $results | ForEach-Object { Write-Host $_ }
    Write-Host 'NOT RUN  what the window LOOKS like on Windows (text, layout, 125/150 % scale), the Lenovo, a standard user account'
}
if ($script:failed -or -not $script:clean) { exit 1 }
exit 0
