# Kindora P1E.6B.0A - the helper verifies WHO answers on the agent pipe before
# a GET_RESTRICTION answer may open the restriction surface.
#
# Threat: while the Kindora agent is not running, another process takes the
# pipe name and answers RESTRICTED. The fake agent used here
# (p1e6b0a_fake_agent.exe, CI only) accepts every client and always answers a
# fresh RESTRICTED.
#
# Scenarios:
#   I1 real LocalService service            -> verified, window opens
#   I2 agent restarted                      -> verified again (new process id)
#   I3 helper outside the service directory -> rejected (service record does
#                                              not match), no window
#   I4 fake agent, same user, agent stopped -> rejected (pipe owner), no window
#   I5 fake holds the name                  -> the real agent refuses to start;
#                                              still no window
#   I6 fake agent running AS LocalService   -> rejected (not the service
#      (not the service)                       process), no window
#   I7 real agent comes back                -> verified, window opens again
#   I8 published P1D agent as the service   -> verified, UNSUPPORTED, no window
#
# The window is still the NORMAL-SIZED diagnostic window: not full screen, not
# topmost, blocks nothing. NOTHING here is a usage restriction.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$FakeAgent
)
$WorkName = 'p1e6b0a-id'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')

$FakeAgent = (Resolve-Path $FakeAgent).Path
$fakeTask = 'KindoraFakeAgentCiTest'
$lsTemp = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp'
$lsFakeLog = Join-Path $lsTemp 'kindora-fake-agent-ci.log'
$script:fakeLog = $null
$script:fakeProc = $null

function Get-FakeLog {
    if ($script:fakeLog -and (Test-Path $script:fakeLog)) { return @(Get-Content $script:fakeLog) }
    return @()
}
function Get-FakeQueries { return @(Get-FakeLog | Where-Object { $_ -match ' restriction_query ' }).Count }
function Stop-Fake {
    if ($script:fakeLog) { Set-Content -Path ($script:fakeLog + '.stop') -Value 'stop' -ErrorAction SilentlyContinue }
    $null = Wait-Until { @(Get-CimInstance Win32_Process -Filter "Name='p1e6b0a_fake_agent.exe'").Count -eq 0 } 10000 'fake agent exited' 100
}
function Get-Rejections([string]$code) {
    return @(Get-Sup 'agent_server_rejected' ("reason=" + $code + "( |$)"))
}
# The fake answers RESTRICTED to an UNVERIFIED client (the diagnostic command
# line query): without the identity check this server WOULD open the surface.
function Assert-FakeIsEffective([string]$who) {
    $q = Invoke-Helper 'restriction'
    Assert-True ($q.Code -eq 0) "$who`: the diagnostic query reaches the fake agent"
    $state = ($q.Text | ConvertFrom-Json).payload.state
    Assert-True ($state -eq 'RESTRICTED') "$who`: the fake agent answers RESTRICTED to an unverified client (control: it would open the surface)"
}
function Assert-FakeRejected([string]$who, [string]$code, [int]$startedBefore, [int]$observeMs) {
    $null = Wait-Until { @(Get-Rejections $code).Count -ge 1 } 20000 "$who`: supervisor rejected the server ($code)"
    Write-Host "  $(@(Get-Rejections $code)[-1])"
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=untrusted:agent_unverified').Count -ge 1 } 10000 "$who`: supervisor verdict is untrusted:agent_unverified"
    $queriesBefore = Get-FakeQueries
    Assert-FakeIsEffective $who
    Assert-True ((Get-FakeQueries) -eq ($queriesBefore + 1)) "$who`: the fake agent logged the control query"
    $queriesAfterControl = Get-FakeQueries
    Assert-NothingFor $observeMs "$who`: fake RESTRICTED"
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq $startedBefore) "$who`: the supervisor started no surface process"
    Assert-True ((Get-FakeQueries) -eq $queriesAfterControl) "$who`: the supervisor sent no restriction query to the fake agent ($queriesAfterControl in total, all from the control)"
    Assert-True (-not $script:hp.HasExited) "$who`: the helper keeps running"
}

try {
    Write-Host '== Install: secure directory, agent + helper, LocalService service with the DEV restriction feature =='
    Install-Kindora
    $pid1 = Get-AgentPid

    Write-Host '== I1. Real LocalService service: the server is verified and a valid restriction opens the window =='
    Start-SurfaceHelper 'h1'
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$pid1( |$)").Count -ge 1 } 20000 "supervisor verified the agent service (pid $pid1)"
    Write-Host "  $(@(Get-Sup 'agent_server_verified')[-1])"
    Assert-True (@(Get-Sup 'agent_server_rejected').Count -eq 0) 'no rejection for the real service'
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=free').Count -ge 1 } 20000 'supervisor saw FREE'
    $delay = Open-Surface 61 600
    Measure-Note "verified agent: window opened $delay ms after the agent applied the restriction"
    $null = Wait-Until { @(Get-Surface 'agent_server_verified' "server_pid=$pid1( |$)").Count -ge 1 } 5000 'the surface process verified the agent service itself'
    Assert-True (@(Get-Surface 'agent_server_rejected').Count -eq 0) 'the surface process rejected nothing'

    Write-Host '== I2. Agent restarted: the new process is verified again; the old verification is not reused =='
    Stop-Agent
    $null = Wait-Window $false $deadlineMs 'window closes when the agent stops'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Start-Agent
    $pid2 = Get-AgentPid
    Assert-True ($pid2 -ne $pid1) "the restarted agent is a new process ($pid1 -> $pid2)"
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$pid2( |$)").Count -ge 1 } 30000 "supervisor verified the restarted agent (pid $pid2)"
    Assert-NothingFor 4000 'restarted agent is FREE'
    $null = Open-Surface 62 600
    Write-Control (Release-Json 63)
    $null = Wait-Window $false 20000 'window closes on release'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Stop-Process -Id $script:hp.Id -Force
    $null = $script:hp.WaitForExit(5000)

    Write-Host '== I3. A helper OUTSIDE the service directory: the service record does not match -> rejected, no window =='
    $elsewhere = Join-Path $work 'elsewhere'
    New-Item -ItemType Directory $elsewhere | Out-Null
    Copy-Item (Join-Path $BinDir 'kindora-helper.exe') $elsewhere
    Write-Control (Apply-Json 64 600)
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=64 ' 20000
    Assert-True ((Get-RestrictionState) -eq 'RESTRICTED') 'the real agent is RESTRICTED (no helper is running)'
    Use-Logs 'outside'
    $ho = Start-Process -FilePath (Join-Path $elsewhere 'kindora-helper.exe') -ArgumentList 'activity', '--launch', 'manual', '--interval-ms', '1000', '--log-file', "`"$($script:hlog)`"", '--dev-restriction-surface' -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'outside.stderr.txt')
    $started.Add($ho)
    $null = Wait-Until { @(Get-Rejections 'service_binary_mismatch').Count -ge 1 } 20000 'the outside helper rejected the server (service_binary_mismatch)'
    Write-Host "  $(@(Get-Rejections 'service_binary_mismatch')[-1])"
    Assert-NothingFor 8000 'outside helper while the real agent is RESTRICTED'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 0) 'the outside helper started no surface process'
    Stop-Process -Id $ho.Id -Force
    $null = $ho.WaitForExit(5000)
    Write-Control (Release-Json 65)
    $null = Wait-Until { (Get-RestrictionState) -eq 'FREE' } 20000 'the real agent is FREE again' 250

    Write-Host '== I4. Agent stopped; a FAKE agent of the same user takes the pipe name and answers RESTRICTED =='
    Stop-Agent
    Start-SurfaceHelper 'h2'
    $script:fakeLog = Join-Path $work 'fake-user.log'
    $script:fakeProc = Start-Process -FilePath $FakeAgent -ArgumentList "`"$($script:fakeLog)`"" -PassThru -NoNewWindow
    $started.Add($script:fakeProc)
    $null = Wait-Until { @(Get-FakeLog | Where-Object { $_ -match ' listening ' }).Count -ge 1 } 10000 'fake agent (same user) owns the pipe name'
    Assert-FakeRejected 'same-user fake' 'owner_not_local_service' 0 20000

    Write-Host '== I5. The fake holds the name: the real agent refuses to start (pipe squatting) and nothing is shown =='
    sc.exe start $svc | Out-Null
    Write-Host "  sc start exit code $LASTEXITCODE"
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 60000 'the real agent service did not stay running without its pipe' 500
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'event=agent_failed ' }).Count -ge 1) 'the agent logged that it could not start'
    Write-Host "  $(@(Get-AgentLog | Where-Object { $_ -match 'event=agent_failed ' })[-1])"
    Assert-NothingFor 5000 'squatted pipe name'
    Stop-Fake
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=untrusted:disconnected').Count -ge 1 } 20000 'supervisor sees no server after the fake left'

    Write-Host '== I6. A fake agent running AS LocalService (not the service process) answers RESTRICTED =='
    Copy-Item $FakeAgent (Join-Path $dir 'p1e6b0a_fake_agent.exe')
    $script:fakeLog = $lsFakeLog
    Remove-Item $lsFakeLog, ($lsFakeLog + '.stop') -ErrorAction SilentlyContinue
    $action = New-ScheduledTaskAction -Execute (Join-Path $dir 'p1e6b0a_fake_agent.exe') -Argument ('"' + $lsFakeLog + '"')
    $principal = New-ScheduledTaskPrincipal -UserId 'NT AUTHORITY\LOCAL SERVICE' -LogonType ServiceAccount
    $null = Register-ScheduledTask -TaskName $fakeTask -Action $action -Principal $principal -Force
    Start-ScheduledTask -TaskName $fakeTask
    $null = Wait-Until { @(Get-FakeLog | Where-Object { $_ -match ' listening ' }).Count -ge 1 } 20000 'fake agent (LocalService) owns the pipe name'
    $fp = @(Get-CimInstance Win32_Process -Filter "Name='p1e6b0a_fake_agent.exe'")[0]
    $owner = Invoke-CimMethod -InputObject $fp -MethodName GetOwner
    Assert-True ($owner.User -eq 'LOCAL SERVICE' -and $fp.SessionId -eq 0) "the fake agent runs as $($owner.Domain)\$($owner.User) in session $($fp.SessionId) (pid $($fp.ProcessId))"
    $startedBefore = @(Get-Sup 'surface_process_started').Count
    Assert-FakeRejected 'LocalService fake' 'service_not_running' $startedBefore 20000
    Assert-True (@(Get-Rejections 'service_not_running')[-1] -match 'owner=S-1-5-19 ') 'its pipe IS owned by LocalService: the owner check alone would have accepted it'
    Stop-Fake
    Unregister-ScheduledTask -TaskName $fakeTask -Confirm:$false

    Write-Host '== I7. The real agent comes back: verified again, a valid restriction opens the window =='
    Start-Agent
    $pid3 = Get-AgentPid
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$pid3( |$)").Count -ge 1 } 30000 "supervisor verified the real agent again (pid $pid3)"
    $null = Open-Surface 66 600
    Write-Control (Release-Json 67)
    $null = Wait-Window $false 20000 'window closes on release'
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 8000 'surface process gone'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 1) 'h2 started exactly one surface process, for the real agent'
    $null = Assert-Reporting 'after the fake agents'

    Write-Host '== I8. The PUBLISHED P1D agent installed as the service: verified, UNSUPPORTED, no window =='
    Stop-Agent
    $zip = Join-Path $work $zipName
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri "https://github.com/mehmetakarim/Kindora/releases/download/$tag/$zipName" -OutFile $zip -UseBasicParsing
    Assert-True ((Get-FileHash $zip -Algorithm SHA256).Hash.ToLower() -eq $zipSha) 'release zip SHA-256 matches the recorded value'
    $pkg = Join-Path $work 'p1d'
    Expand-Archive $zip -DestinationPath $pkg -Force
    Copy-Item (Join-Path $pkg 'kindora-agent.exe') $agentExe -Force
    Set-BinPath ''
    $verifiedBefore = @(Get-Sup 'agent_server_verified').Count
    sc.exe start $svc | Out-Null
    Assert-True ($LASTEXITCODE -eq 0) 'old agent service started'
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'old agent service Running' 250
    $pid4 = Get-AgentPid
    $null = Wait-Until { @(Get-Sup 'agent_server_verified' "server_pid=$pid4( |$)").Count -ge 1 } 30000 "supervisor verified the old agent service (pid $pid4)"
    $null = Wait-Until { @(Get-Sup 'supervisor_observed' 'verdict=untrusted:unsupported').Count -ge 1 } 20000 'supervisor classified the old agent as UNSUPPORTED'
    Assert-NothingFor 5000 'old agent service'
    Assert-True (@(Get-Sup 'surface_process_started').Count -eq 1) 'old agent service: no further surface process'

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
    Write-Host '== fake agent log (last 20 lines) =='
    Get-FakeLog | Select-Object -Last 20 | ForEach-Object { Write-Host $_ }
    throw
}
finally {
    Remove-Kindora {
        Set-Content -Path ($lsFakeLog + '.stop') -Value 'stop' -ErrorAction SilentlyContinue
        if (Get-ScheduledTask -TaskName $fakeTask -ErrorAction SilentlyContinue) {
            Stop-ScheduledTask -TaskName $fakeTask -ErrorAction SilentlyContinue
            Unregister-ScheduledTask -TaskName $fakeTask -Confirm:$false -ErrorAction SilentlyContinue
        }
        Start-Sleep -Milliseconds 500
        Get-CimInstance Win32_Process -Filter "Name='p1e6b0a_fake_agent.exe'" | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Remove-Item $lsFakeLog, ($lsFakeLog + '.stop') -Force -ErrorAction SilentlyContinue
    }
    $leftFake = @(Get-CimInstance Win32_Process -Filter "Name='p1e6b0a_fake_agent.exe'").Count
    $leftTask = $null -ne (Get-ScheduledTask -TaskName $fakeTask -ErrorAction SilentlyContinue)
    Write-Host "cleanup: fake agent processes=$leftFake fake task present=$leftTask"
    if ($leftFake -ne 0 -or $leftTask) { $script:clean = $false }
}
Write-Host '== measurements =='
$measures | ForEach-Object { Write-Host $_ }
if (-not $script:clean) { Write-Host 'FAILED: cleanup left something behind'; exit 1 }
exit 0
