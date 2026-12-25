# Kindora P1.F - local time policies, end to end on Windows with the REAL
# LocalService agent, the REAL background helper (started with the DEV
# restriction surface enabled) and the REAL Tauri desktop app:
#
#   P-01  no policy file: the agent computes a verdict (ALLOWED, display only)
#   P-02  a P1.C policy file (no schedule) is still accepted unchanged
#   P-03  allowed hours that exclude "now": OUTSIDE_ALLOWED_HOURS - and no
#         restriction is applied, no restriction window appears
#   P-04  allowed hours that include "now": ALLOWED with the window end
#   P-05  a per-day limit from the schedule is reached by real measured usage:
#         DAILY_LIMIT_REACHED - still no restriction
#   P-06  restarting the agent service (twice) does not reset the daily limit
#   P-07  a break becomes due (BREAK_TIME), ends, and usage is allowed again
#         with a recomputed usable time
#   P-08  an invalid schedule and a version rollback keep the last valid policy
#         and mark the result as degraded
#   P-09  removing the policy file: defaults again, today's usage kept, the
#         SQLite schema version unchanged (no migration), nothing quarantined
#   P-10  the desktop followed every verdict, logged only verdict names, and
#         closing it ends its helper
#
# The restriction engine is ENABLED (--dev-restriction) and the helper would
# open the restriction window on RESTRICTED: the test proves that policy
# verdicts alone never get there. Synthetic GitHub runner, one virtual display,
# simulated pointer input: this is NOT a Lenovo test. The script removes only
# what it created. Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$DesktopExe
)
$WorkName = 'p1f-policy'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
$DesktopExe = (Resolve-Path $DesktopExe).Path
$desk = Join-Path $dir 'kindora-desktop.exe'
$policyFile = Join-Path $dir 'kindora-dev-policy.json'
$dlogDir = Join-Path $env:LOCALAPPDATA 'app.kindora.desktop.preview\logs'
$dlog = Join-Path $dlogDir 'desktop.log'
$results = New-Object System.Collections.Generic.List[string]
$script:dp = $null
$dayNames = @('sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat')

function Step([string]$id, [string]$name) {
    $results.Add("PASS     $id  $name")
    Write-Host "== PASS $id $name =="
}
function Get-DesktopLog { if (Test-Path $dlog) { return @(Get-Content $dlog) } ; return @() }
function Get-PolicyViews { return @(Get-DesktopLog | Where-Object { $_ -match ' event=policy_view ' }) }
function Last-PolicyView {
    $v = @(Get-PolicyViews)
    if ($v.Count -eq 0) { return '' }
    if ($v[-1] -match ' verdict=(\S+)') { return $Matches[1] }
    return '?'
}
function Wait-DesktopVerdict([string]$verdict, [int]$ms) {
    $t = Wait-Until { (Last-PolicyView) -eq $verdict } $ms "desktop shows $verdict" 250
    Write-Host ("OK: desktop shows {0} ({1} ms): {2}" -f $verdict, $t, @(Get-PolicyViews)[-1])
}
function Hm([int]$minute) { return ('{0:00}:{1:00}' -f [int][Math]::Floor($minute / 60), ($minute % 60)) }
function Local-Second { $n = [DateTime]::Now; return $n.Hour * 3600 + $n.Minute * 60 + $n.Second }
# One DEV policy file. $extra is appended verbatim (the P1.F rules).
function Write-Policy([int]$version, [string]$extra, [int]$limit = 7200, [int]$interval = 1800, [int]$duration = 300, [int]$first = 300, [int]$final = 60) {
    $json = '{"kind":"kindora-dev-policy","dev_only":true,"version":' + $version +
        ',"daily_limit_secs":' + $limit + ',"break_interval_secs":' + $interval + ',"break_duration_secs":' + $duration +
        ',"first_warning_secs":' + $first + ',"final_warning_secs":' + $final + ',"idle_threshold_secs":30' + $extra + '}'
    [System.IO.File]::WriteAllText($policyFile, $json, (New-Object System.Text.UTF8Encoding($false)))
    Write-Host "policy file v$version`: $json"
}
# The screen time status, or $null while the agent is not answering.
function Try-ScreenTime {
    $q = Invoke-Helper 'screen-time'
    if ($q.Code -ne 0) { return $null }
    return ($q.Text | ConvertFrom-Json).payload
}
# The parameter must not be named $cond: Wait-Until has a $cond of its own and
# the script block below is evaluated in ITS scope (dynamic scoping).
function Wait-Status([scriptblock]$statusCheck, [int]$ms, [string]$what) {
    $script:st = $null
    $script:statusCheck = $statusCheck
    $t = Wait-Until { $script:st = Try-ScreenTime; ($null -ne $script:st) -and ($null -ne $script:st.evaluation) -and (& $script:statusCheck) } $ms $what 500
    return $script:st
}
function Wait-PolicyVersion([int]$version) {
    return Wait-Status { $script:st.policy.version -eq $version -and $script:st.policy.status -eq 'OK' } 25000 "policy v$version applied by the agent"
}
function Show-Eval($st) {
    Write-Host ("  status: state={0} break={1} limit={2} remaining={3} eval={4}" -f $st.state, $st.break_phase, $st.daily_limit_secs, $st.remaining_secs, ($st.evaluation | ConvertTo-Json -Depth 6 -Compress))
}
function Count-Applied { return @(Get-Events 'RESTRICTION_APPLIED').Count }
function Count-Verdict([string]$to) { return @(Get-Events 'POLICY_VERDICT' | Where-Object { $_ -match (" to=" + $to + " ") }).Count }
# The policy verdict must never reach the restriction engine: the agent stays
# FREE, applies nothing, and the helper (which WOULD open the window) opens none.
function Assert-NoRestriction([string]$when, [int]$ms) {
    Assert-True ((Get-RestrictionState) -eq 'FREE') "$when`: the agent's restriction state is FREE"
    Assert-True ((Count-Applied) -eq 0) "$when`: no RESTRICTION_APPLIED event"
    Assert-True (-not (Test-Path $control)) "$when`: nobody wrote the DEV restriction control file"
    Assert-NothingFor $ms "$when`: the restriction window stays closed"
    Assert-True ((Get-RestrictionState) -eq 'FREE') "$when`: still FREE"
}
function Desktop-Children {
    return @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$($script:dp.Id)" | Where-Object { $_.Name -eq 'kindora-helper.exe' })
}

try {
    Start-SafetyNet 60
    # Near midnight the day (and its rule) would change under the test: wait.
    if ((Local-Second) -gt (23 * 3600 + 30 * 60)) {
        $wait = 86400 - (Local-Second) + 60
        Write-Host "local time is close to midnight; waiting $wait s"
        Start-Sleep -Seconds $wait
    }
    Install-Kindora
    Copy-Item $DesktopExe $desk
    Remove-Item $dlog, ($dlog + '.1') -ErrorAction SilentlyContinue
    Assert-True (-not (Test-Path $policyFile)) 'no DEV policy file yet'
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'agent: restriction engine enabled and FREE'
    $today = $dayNames[[int][DateTime]::Now.DayOfWeek]
    $isoWeekday = [int][DateTime]::Now.DayOfWeek
    if ($isoWeekday -eq 0) { $isoWeekday = 7 }
    Write-Host "runner local time: $([DateTime]::Now.ToString('yyyy-MM-dd HH:mm:ss')) ($today), zone $([TimeZoneInfo]::Local.Id)"

    Write-Host ''
    Write-Host '== P-01 no policy file: a verdict is computed, nothing is enforced =='
    $st = Wait-Status { $true } 20000 'the agent answers GET_SCREEN_TIME with an evaluation'
    Show-Eval $st
    $e = $st.evaluation
    Assert-True ($st.policy.source -eq 'BUILTIN_DEFAULT' -and $st.policy.status -eq 'OK') 'built-in defaults (no file)'
    Assert-True ($e.version -eq 1 -and $e.verdict -eq 'ALLOWED' -and $e.usage_allowed -eq $true) 'verdict ALLOWED'
    Assert-True ($e.enforcement -eq 'DISPLAY_ONLY') 'enforcement is DISPLAY_ONLY'
    Assert-True ($e.weekday -eq $isoWeekday) "weekday $($e.weekday) equals the local weekday $isoWeekday"
    Assert-True ([Math]::Abs($e.local_minute - [int]((Local-Second) / 60)) -le 2) "local minute $($e.local_minute) follows the local clock"
    Assert-True ($e.limit_secs -eq 7200 -and $st.daily_limit_secs -eq 7200) 'default daily limit'
    Assert-True ($null -eq $e.allowed_windows -and $null -eq $e.window_ends_in_secs) 'no hours rule by default'
    # The usage store reports the schema it found when it opened the file: v1
    # here (the DEV restriction step migrated to v2 right after, in this same
    # start), v2 after the next restart. Neither is a P1.F migration.
    Assert-True ($st.storage.persistent -eq $true -and $st.storage.schema_version -le 2) "SQLite persistent, schema v$($st.storage.schema_version) reported"
    $inspectBefore = Inspect $db
    Write-Host "inspect before: $inspectBefore"
    $null = Wait-Event 'POLICY_VERDICT' 'from=NONE to=ALLOWED .*enforcement=display_only' 15000
    $script:dp = Start-Process -FilePath $desk -PassThru
    $started.Add($script:dp)
    $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count -ge 1 } 60000 'desktop connected via helper' 250
    Wait-DesktopVerdict 'ALLOWED' 20000
    Start-SurfaceHelper 'policy'
    Start-InputPump
    Assert-NoRestriction 'P-01' 3000
    Step 'P-01' 'default: ALLOWED, display only'

    Write-Host ''
    Write-Host '== P-02 a P1.C policy file without the new rules is accepted unchanged =='
    Write-Policy 1 ''
    $st = Wait-PolicyVersion 1
    Show-Eval $st
    Assert-True ($st.policy.source -eq 'DEV_FILE') 'policy source DEV_FILE'
    Assert-True ($st.evaluation.verdict -eq 'ALLOWED' -and $null -eq $st.evaluation.allowed_windows -and $st.evaluation.limit_secs -eq 7200) 'no schedule: same limit, no hours rule'
    Step 'P-02' 'P1.C file still valid'

    Write-Host ''
    Write-Host '== P-03 allowed hours exclude now: OUTSIDE_ALLOWED_HOURS, and nothing is restricted =='
    $nowMin = [int][Math]::Floor((Local-Second) / 60)
    if ($nowMin + 180 -le 1440) { $ws = $nowMin + 120; $we = $nowMin + 180; $later = $true } else { $ws = $nowMin - 180; $we = $nowMin - 120; $later = $false }
    $hours = '[["' + (Hm $ws) + '","' + (Hm $we) + '"]]'
    Write-Policy 2 (',"allowed_hours":{"weekday":' + $hours + ',"weekend":' + $hours + '}')
    $st = Wait-PolicyVersion 2
    $st = Wait-Status { $script:st.evaluation.verdict -eq 'OUTSIDE_ALLOWED_HOURS' } 15000 'verdict OUTSIDE_ALLOWED_HOURS'
    $sod = Local-Second
    Show-Eval $st
    $e = $st.evaluation
    Assert-True ($e.usage_allowed -eq $false -and $e.usable_now_secs -eq 0) 'usage not allowed, usable time 0'
    Assert-True ($e.allowed_windows.Count -eq 1 -and $e.allowed_windows[0][0] -eq $ws -and $e.allowed_windows[0][1] -eq $we) "today's window is $(Hm $ws)-$(Hm $we)"
    Assert-True ($e.next_window_start_min -eq $ws) "next window starts at $(Hm $ws)"
    if ($later) { $expect = $ws * 60 - $sod } else { $expect = 86400 - $sod + $ws * 60 }
    Assert-True ([Math]::Abs([int64]$e.next_window_in_secs - $expect) -le 10) "next window in $($e.next_window_in_secs) s (expected about $expect)"
    Assert-True ($null -eq $e.window_ends_in_secs) 'no window end while outside'
    Assert-True ($e.enforcement -eq 'DISPLAY_ONLY') 'still DISPLAY_ONLY'
    $null = Wait-Event 'POLICY_VERDICT' 'to=OUTSIDE_ALLOWED_HOURS .*enforcement=display_only' 15000
    Wait-DesktopVerdict 'OUTSIDE_ALLOWED_HOURS' 20000
    Assert-NoRestriction 'P-03 (outside the allowed hours)' 10000
    Step 'P-03' 'outside hours computed and shown; no restriction applied'

    Write-Host ''
    Write-Host '== P-04 allowed hours include now: ALLOWED with the end of the window =='
    $nowMin = [int][Math]::Floor((Local-Second) / 60)
    $ws = [Math]::Max(0, $nowMin - 60); $we = [Math]::Min(1440, $nowMin + 120)
    $hours = '[["' + (Hm $ws) + '","' + (Hm $we) + '"]]'
    Write-Policy 3 (',"allowed_hours":{"weekday":' + $hours + ',"weekend":' + $hours + '}')
    $st = Wait-PolicyVersion 3
    $st = Wait-Status { $script:st.evaluation.verdict -eq 'ALLOWED' } 15000 'verdict ALLOWED inside the window'
    Show-Eval $st
    $expect = $we * 60 - (Local-Second)
    Assert-True ([Math]::Abs([int64]$st.evaluation.window_ends_in_secs - $expect) -le 10) "window ends in $($st.evaluation.window_ends_in_secs) s (expected about $expect)"
    Assert-True ($null -eq $st.evaluation.next_window_in_secs) 'no next window while inside'
    Assert-True ($st.evaluation.usable_now_secs -ge 1) 'usable time is positive'
    Wait-DesktopVerdict 'ALLOWED' 20000
    Step 'P-04' 'inside the window: ALLOWED'

    Write-Host ''
    Write-Host "== P-05 today's schedule limit (60 s) is reached by measured usage: DAILY_LIMIT_REACHED =="
    Write-Policy 4 (',"schedule":{"' + $today + '":{"limit_secs":60}}')
    $st = Wait-PolicyVersion 4
    Assert-True ($st.daily_limit_secs -eq 60 -and $st.evaluation.limit_secs -eq 60) "today's limit comes from the schedule ($today)"
    $st = Wait-Status { $script:st.state -eq 'ACTIVE' } 30000 'usage is measured as ACTIVE (background helper + simulated input)'
    $st = Wait-Status { $script:st.evaluation.verdict -eq 'DAILY_LIMIT_REACHED' } 180000 'verdict DAILY_LIMIT_REACHED'
    Show-Eval $st
    $e = $st.evaluation
    Assert-True ($e.used_secs -ge 60 -and $e.remaining_secs -eq 0 -and $e.usable_now_secs -eq 0 -and $st.limit_reached -eq $true) "limit reached after $($e.used_secs) s of active use"
    Assert-True ($e.used_secs -eq $st.today.active_secs) 'the evaluation counts exactly the ACTIVE seconds of the agent'
    $null = Wait-Event 'LIMIT_REACHED' 'active_ms=' 15000
    $null = Wait-Event 'POLICY_VERDICT' 'to=DAILY_LIMIT_REACHED .*enforcement=display_only' 15000
    Wait-DesktopVerdict 'DAILY_LIMIT_REACHED' 20000
    Assert-NoRestriction 'P-05 (daily limit reached)' 10000
    $usedAtLimit = [int64]$e.used_secs
    Step 'P-05' 'limit reached by real usage; no restriction applied'

    Write-Host ''
    Write-Host '== P-06 restarting the agent service does not reset the daily limit =='
    foreach ($round in 1, 2) {
        $allowedBefore = Count-Verdict 'ALLOWED'
        $connects = @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count
        Stop-Agent
        if ($round -eq 2) { Start-Sleep -Seconds 20 }
        Start-Agent
        $st = Wait-Status { $true } 30000 "round $round`: the agent answers again"
        Show-Eval $st
        Assert-True ($st.evaluation.verdict -eq 'DAILY_LIMIT_REACHED') "round $round`: first answer after the restart is DAILY_LIMIT_REACHED"
        Assert-True ([int64]$st.evaluation.used_secs -ge $usedAtLimit - 1) "round $round`: usage kept ($($st.evaluation.used_secs) >= $usedAtLimit - 1)"
        Assert-True ($st.evaluation.remaining_secs -eq 0) "round $round`: nothing left"
        Start-Sleep -Seconds 4
        Assert-True ((Count-Verdict 'ALLOWED') -eq $allowedBefore) "round $round`: the agent never computed ALLOWED after the restart"
        $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_.Contains('event=agent_link state=Connected') }).Count -gt $connects } 40000 "round $round`: desktop reconnects" 250
        Wait-DesktopVerdict 'DAILY_LIMIT_REACHED' 20000
    }
    Assert-True (@(Get-Events 'LIMIT_REACHED').Count -eq 1) 'LIMIT_REACHED was recorded once, not once per restart'
    Assert-NoRestriction 'P-06 (after the restarts)' 3000
    Step 'P-06' 'limit survives two service restarts'

    Write-Host ''
    Write-Host '== P-07 a break becomes due, ends, and usage is allowed again =='
    $startedBefore = @(Get-Events 'BREAK_STARTED').Count
    Write-Policy 5 '' 86400 60 30 30 10
    $st = Wait-PolicyVersion 5
    $st = Wait-Status { $script:st.evaluation.verdict -eq 'BREAK_TIME' } 150000 'verdict BREAK_TIME'
    Show-Eval $st
    Assert-True ($st.break_phase -eq 'BREAK_DUE' -and $st.break_remaining_secs -le 30 -and $st.break_remaining_secs -ge 1) "break countdown $($st.break_remaining_secs) s"
    Assert-True ($st.evaluation.usable_now_secs -eq 0 -and $st.evaluation.remaining_secs -gt 0) 'break: not usable now, daily allowance left'
    Assert-True (@(Get-Events 'BREAK_STARTED').Count -gt $startedBefore) 'agent event BREAK_STARTED'
    Wait-DesktopVerdict 'BREAK_TIME' 20000
    Assert-NoRestriction 'P-07 (break time)' 5000
    $st = Wait-Status { $script:st.evaluation.verdict -eq 'ALLOWED' } 60000 'verdict ALLOWED after the break'
    Show-Eval $st
    Assert-True ($st.next_break_in_secs -ge 1 -and $st.next_break_in_secs -le 60) "next break in $($st.next_break_in_secs) s of use"
    Assert-True ($st.evaluation.usable_now_secs -ge 1 -and $st.evaluation.usable_now_secs -le 60) "usable now: $($st.evaluation.usable_now_secs) s (bounded by the next break)"
    Assert-True ($st.evaluation.remaining_secs -eq 86400 - $st.evaluation.used_secs) 'remaining allowance = limit - used'
    Assert-True (@(Get-Events 'BREAK_COMPLETED').Count -ge 1) 'agent event BREAK_COMPLETED'
    Step 'P-07' 'break due -> over -> usable time recomputed'

    Write-Host ''
    Write-Host '== P-08 invalid schedule and version rollback: last valid policy kept, result marked =='
    Write-Policy 6 ',"allowed_hours":{"weekday":[["10:00","12:00"],["11:00","13:00"]]}' 86400 60 30 30 10
    $st = Wait-Status { $script:st.policy.status -eq 'INVALID_KEPT_LAST' } 25000 'overlapping windows -> INVALID_KEPT_LAST'
    Show-Eval $st
    Assert-True ($st.policy.version -eq 5 -and $st.daily_limit_secs -eq 86400) 'policy v5 still applied'
    Assert-True (@($st.evaluation.degraded) -contains 'POLICY_FALLBACK') 'the evaluation is marked POLICY_FALLBACK'
    Assert-True ($null -eq $st.evaluation.allowed_windows) 'the invalid hours rule is not applied'
    $null = Wait-Event 'POLICY_INVALID' 'schedule' 15000
    Write-Policy 3 ',"schedule":{"mon":{"limit_secs":60}}'
    $st = Wait-Status { $script:st.policy.status -eq 'VERSION_REJECTED' } 25000 'older version -> VERSION_REJECTED'
    Assert-True ($st.policy.version -eq 5 -and $st.daily_limit_secs -eq 86400) 'rollback rejected, v5 kept'
    Assert-NoRestriction 'P-08 (invalid policy)' 3000
    Step 'P-08' 'invalid and rolled-back files do not change the rules'

    Write-Host ''
    Write-Host "== P-09 no policy file again: defaults, today's usage kept, schema unchanged =="
    $usedBefore = [int64](Try-ScreenTime).evaluation.used_secs
    Remove-Item $policyFile -Force
    $st = Wait-Status { $script:st.policy.source -eq 'BUILTIN_DEFAULT' -and $script:st.policy.status -eq 'OK' } 25000 'built-in defaults again'
    Show-Eval $st
    Assert-True ($st.daily_limit_secs -eq 7200 -and [int64]$st.evaluation.used_secs -ge $usedBefore) "today's usage kept ($($st.evaluation.used_secs) >= $usedBefore)"
    Assert-True (-not (@($st.evaluation.degraded) -contains 'POLICY_FALLBACK')) 'no POLICY_FALLBACK flag with a valid configuration'
    Assert-True ($st.storage.schema_version -eq 2 -and $st.storage.persistent -eq $true -and $st.storage.recovered -eq $false) 'schema v2 (no newer schema), persistent, not recovered'
    Assert-True (@(Get-ChildItem $dataDir -Filter 'kindora.db.corrupt-*' -ErrorAction SilentlyContinue).Count -eq 0) 'no database was quarantined'
    $inspectAfter = Inspect $db
    Write-Host "inspect after:  $inspectAfter"
    Assert-True (@(Get-Events 'DB_RECOVERED').Count -eq 0 -and @(Get-Events 'DB_NEWER_SCHEMA').Count -eq 0) 'no storage recovery or schema event'
    Step 'P-09' 'defaults restored without touching stored usage or the schema'

    Write-Host ''
    Write-Host '== P-10 the desktop: every verdict seen, verdict names only, clean close =='
    $seen = @(Get-PolicyViews | ForEach-Object { if ($_ -match ' verdict=(\S+)') { $Matches[1] } } | Select-Object -Unique)
    Write-Host "desktop verdicts seen: $($seen -join ', ')"
    foreach ($v in 'ALLOWED', 'OUTSIDE_ALLOWED_HOURS', 'DAILY_LIMIT_REACHED', 'BREAK_TIME') {
        Assert-True ($seen -contains $v) "the desktop showed $v"
    }
    $bad = @(Get-PolicyViews | Where-Object { $_ -notmatch ' verdict=(none|ALLOWED|BREAK_TIME|DAILY_LIMIT_REACHED|OUTSIDE_ALLOWED_HOURS) problem=(-|[a-z0-9_]+)$' })
    Assert-True ($bad.Count -eq 0) "policy_view lines carry only a verdict and a code ($($bad -join ' | '))"
    Assert-True (@(Get-PolicyViews | Where-Object { $_ -notmatch ' problem=-$' }).Count -eq 0) 'the desktop never had to withhold an evaluation of the real agent'
    $leak = @(Get-DesktopLog | Where-Object { $_ -match 'limit_secs|used_secs|remaining|allowed_windows|window_ends|next_window|local_minute|active_secs|usable' })
    Assert-True ($leak.Count -eq 0) "the desktop log holds no limits, usage, hours or remaining time ($($leak.Count) lines)"
    $kids = @(Desktop-Children)
    Assert-True ($kids.Count -eq 1 -and $kids[0].CommandLine -match ' bridge\s*$') 'the desktop runs exactly one helper, in the bridge role'
    $helperPid = $kids[0].ProcessId
    Assert-True ((Count-Applied) -eq 0 -and (Get-RestrictionState) -eq 'FREE') 'whole run: the restriction engine never applied anything'
    Assert-True (@(Get-Surface 'surface_shown').Count -eq 0) 'whole run: the restriction window was never shown'
    $script:dp.Refresh()
    Assert-True ($script:dp.CloseMainWindow()) 'WM_CLOSE delivered to the desktop window'
    Assert-True ($script:dp.WaitForExit(15000)) 'desktop exits after the window close'
    Start-Sleep -Milliseconds 500
    Assert-True ($null -eq (Get-Process -Id $helperPid -ErrorAction SilentlyContinue)) 'bridge helper exited with the desktop'
    Assert-True ((Get-Service $svc).Status -eq 'Running') 'closing the desktop does not stop the agent service'
    Step 'P-10' 'desktop followed the agent; read-only; clean close'

    $script:failed = $false
}
catch {
    Write-Host "ERROR: $_"
    Write-Host $_.ScriptStackTrace
    Show-Logs
    Write-Host '== agent policy events =='
    Get-AgentLog | Where-Object { $_ -match 'POLICY|LIMIT_REACHED|BREAK_|DAY_|CLOCK|DB_' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
}
finally {
    Write-Host ''
    Write-Host '== desktop log =='
    Get-DesktopLog | Select-Object -Last 80 | ForEach-Object { Write-Host $_ }
    Stop-SafetyNet
    Remove-Kindora { if ($script:dp -and -not $script:dp.HasExited) { Stop-Process -Id $script:dp.Id -Force -ErrorAction SilentlyContinue } ; Remove-Item $dlog, ($dlog + '.1') -Force -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host '== RESULTS (synthetic Windows CI, one virtual display, simulated input; not the Lenovo) =='
    $results | ForEach-Object { Write-Host $_ }
    Write-Host 'NOT RUN  weekday/weekend change, midnight, time zone and DST changes on Windows (unit tests only), what the card LOOKS like on Windows, the Lenovo, a standard user account'
}
if ($script:failed -or -not $script:clean) { exit 1 }
exit 0
