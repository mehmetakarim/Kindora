# Kindora P2.A - local parent policy management, end to end on Windows with the
# REAL LocalService agent, REAL file security (owner + DACL) and the REAL
# helper commands:
#
#   A-01  default (no gate flag): GET_POLICY says DISABLED; a request file in
#         the agent folder is ignored; no policy store is created
#   A-02  --dev-parent-policy: gate DEV_ADMIN_FILE
#   A-03  a request written the way the panel writes it (temp file in the agent
#         folder + rename, inherited ACL) is applied: revision 1, the engine
#         uses it, it lives in its own database, the usage database is untouched
#   A-04  the same file made writable by BUILTIN\Users is REJECTED_UNTRUSTED
#   A-05  a standard (non-admin) user cannot write the request file at all
#         (best effort: if the runner cannot start a process as another user
#         the step is reported NOT RUN, never PASS)
#   A-06  invalid rules, a stale base revision and a replayed request are
#         rejected / ignored; the previous policy stays
#   A-07  PREVIEW_POLICY validates and evaluates a draft and changes nothing
#   A-08  the agent restart keeps the policy, its identity and its history
#   A-09  the desktop app starts in parent mode only with --parent; opening the
#         panel writes nothing
#   A-10  with the gate closed again the managed policy is not used and its
#         database is not touched; no restriction was ever applied
#
# Synthetic GitHub runner (elevated administrator): this is NOT a Lenovo test
# and the panel's Save button itself is not clicked here. The script removes
# only what it created. Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$DesktopExe
)
$WorkName = 'p2a-parent'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
$DesktopExe = (Resolve-Path $DesktopExe).Path
$desk = Join-Path $dir 'kindora-desktop.exe'
$requestFile = Join-Path $dir 'kindora-parent-policy-request.json'
$policyDb = Join-Path $dataDir 'kindora-policy.db'
$dlogDir = Join-Path $env:LOCALAPPDATA 'app.kindora.desktop.preview\logs'
$dlog = Join-Path $dlogDir 'desktop.log'
$results = New-Object System.Collections.Generic.List[string]
$script:testUser = $null
$script:nextRequest = [int64]1798300000000

function Step([string]$id, [string]$name, [string]$state = 'PASS') {
    $results.Add(("{0,-8} {1}  {2}" -f $state, $id, $name))
    Write-Host "== $state $id $name =="
}
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
function Get-DesktopLog { if (Test-Path $dlog) { return @(Get-Content $dlog) } ; return @() }
# The rules the panel example shows: weekdays 2 h, weekends 3 h, a 10 min break
# every 45 min, weekdays 16-20, weekends 10-21. $patch replaces text in it.
function Rules([string]$find = '', [string]$replace = '') {
    $r = '{"daily_limit_secs":7200,"weekday_limit_secs":7200,"weekend_limit_secs":10800,' +
        '"allowed_hours":{"weekday":[["16:00","20:00"]],"weekend":[["10:00","21:00"]]},' +
        '"break_interval_secs":2700,"break_duration_secs":600,' +
        '"first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300}'
    if ($find -ne '') {
        if (-not $r.Contains($find)) { throw "rules patch not found: $find" }
        $r = $r.Replace($find, $replace)
    }
    return $r
}
# Writes the request exactly like the panel: a temp file INSIDE the agent
# folder (so it inherits that folder's ACL), then a rename over the target.
function Write-Request([int64]$id, [int]$base, [string]$rules) {
    $json = '{"kind":"kindora-parent-policy-request","format_version":1,"request_id":' + $id + ',"base_revision":' + $base + ',"rules":' + $rules + '}'
    $tmp = "$requestFile.tmp-$PID"
    [System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination $requestFile -Force
}
function Next-Id { $script:nextRequest += 1; return $script:nextRequest }
function Get-Policy {
    $q = Invoke-Helper 'policy'
    if ($q.Code -ne 0) { return $null }
    return ($q.Text | ConvertFrom-Json).payload
}
function Wait-Policy([scriptblock]$policyCheck, [int]$ms, [string]$what) {
    $script:pol = $null
    $script:policyCheck = $policyCheck
    $null = Wait-Until { $script:pol = Get-Policy; ($null -ne $script:pol) -and (& $script:policyCheck) } $ms $what 400
    return $script:pol
}
function Wait-Result([int64]$id, [string]$outcome) {
    $p = Wait-Policy { $script:pol.last_request -and [int64]$script:pol.last_request.request_id -eq $id } 25000 "the agent answered request $id"
    Write-Host ("  last_request: " + ($p.last_request | ConvertTo-Json -Compress))
    Assert-True ($p.last_request.outcome -eq $outcome) "request $id -> $outcome"
    return $p
}
function Show-Policy($p) {
    Write-Host ("  policy: gate={0} source={1} base_revision={2} history={3} rules={4}" -f $p.write_gate, $p.source, $p.base_revision, @($p.history).Count, ($p.rules | ConvertTo-Json -Depth 6 -Compress))
}
# Runs the read-only preview command with a draft on stdin.
function Invoke-Preview([string]$rules) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $helper
    $psi.Arguments = 'policy-preview'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    $bytes = (New-Object System.Text.UTF8Encoding($false)).GetBytes($rules)
    $p.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $p.StandardInput.Close()
    $out = $p.StandardOutput.ReadToEnd()
    $err = $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    if ($p.ExitCode -ne 0) { throw "policy-preview failed ($($p.ExitCode)): $out $err" }
    return ($out | ConvertFrom-Json).payload
}
function Count-Event([string]$kind) { return @(Get-Events $kind).Count }

try {
    Start-SafetyNet 40
    Install-Kindora
    Copy-Item $DesktopExe $desk
    Remove-Item $dlog, ($dlog + '.1') -ErrorAction SilentlyContinue
    Write-Host "agent folder SDDL: $((Get-Acl $dir).Sddl)"

    Write-Host ''
    Write-Host '== A-01 default: the write gate is closed and a request file does nothing =='
    Write-Request (Next-Id) 0 (Rules)
    Write-Host "request file SDDL: $((Get-Acl $requestFile).Sddl)"
    $p = Wait-Policy { $true } 20000 'GET_POLICY answered'
    Show-Policy $p
    Assert-True ($p.write_gate -eq 'DISABLED' -and $p.gate_detail -eq 'not_enabled') 'write gate DISABLED (not_enabled)'
    Assert-True ($p.source -eq 'BUILTIN_DEFAULT' -and $p.base_revision -eq 0 -and $null -eq $p.managed) 'no managed policy'
    Assert-True (@($p.history).Count -eq 0 -and $null -eq $p.last_request) 'no request was looked at'
    Assert-True ($p.rules.daily_limit_secs -eq 7200 -and $p.rules.break_interval_secs -eq 1800) 'the effective (built-in) rules are readable'
    Start-Sleep -Seconds 6
    $p = Get-Policy
    Assert-True ($p.base_revision -eq 0 -and $null -eq $p.last_request) 'the request file is ignored while the gate is closed'
    Assert-True (-not (Test-Path $policyDb)) 'no policy database was created'
    Assert-True ((Count-Event 'PARENT_POLICY_GATE') -eq 0 -and (Count-Event 'PARENT_POLICY_APPLIED') -eq 0) 'no parent policy event'
    Remove-Item $requestFile -Force
    $usageBefore = Inspect $db
    Write-Host "usage db before: $usageBefore"
    Step 'A-01' 'gate closed by default; request ignored'

    Write-Host ''
    Write-Host '== A-02 --dev-parent-policy opens the DEV gate =='
    Stop-Agent
    Set-BinPath ' --dev-restriction --dev-restriction-migrate --dev-parent-policy'
    Start-Agent
    $null = Wait-Event 'PARENT_POLICY_GATE' 'gate=DevAdminFile' 15000
    $p = Wait-Policy { $script:pol.write_gate -eq 'DEV_ADMIN_FILE' } 20000 'gate DEV_ADMIN_FILE'
    Show-Policy $p
    Assert-True ($p.base_revision -eq 0 -and $p.source -eq 'BUILTIN_DEFAULT') 'still no managed policy'
    Assert-True (Test-Path $policyDb) 'the policy database exists in the LocalService data folder'
    $sddl = (Get-Acl $dataDir).Sddl
    Assert-True (-not ($sddl -match ';;;(BU|WD|IU|AU)\)')) 'the data folder gives no access to Users / Everyone / Interactive / Authenticated Users'
    Step 'A-02' 'DEV gate open'

    Write-Host ''
    Write-Host '== A-03 a trusted request is applied atomically and the engine uses it =='
    $id = Next-Id
    Write-Request $id 0 (Rules)
    $acl = Get-Acl $requestFile
    Write-Host "request file owner=$($acl.Owner) SDDL=$($acl.Sddl)"
    $p = Wait-Result $id 'APPLIED'
    Show-Policy $p
    Assert-True ($p.base_revision -eq 1 -and $p.managed.revision -eq 1 -and $p.source -eq 'PARENT_LOCAL') 'revision 1, source PARENT_LOCAL'
    Assert-True ($p.managed.policy_id.Length -eq 32 -and $p.managed.updated_by -eq 'DEV_ADMIN_FILE') "policy id $($p.managed.policy_id), updated_by DEV_ADMIN_FILE"
    Assert-True ($p.last_request.from_revision -eq 0 -and $p.last_request.to_revision -eq 1 -and $p.last_request.authority -eq 'DEV_ADMIN_FILE') 'audit record 0 -> 1 by DEV_ADMIN_FILE'
    Assert-True ($p.rules.weekday_limit_secs -eq 7200 -and $p.rules.weekend_limit_secs -eq 10800 -and $p.rules.break_interval_secs -eq 2700 -and $p.rules.break_duration_secs -eq 600) 'stored rules equal the request'
    Assert-True ($p.rules.allowed_hours.weekday[0][0] -eq '16:00' -and $p.rules.allowed_hours.weekend[0][1] -eq '21:00') 'allowed hours stored'
    $policyId = $p.managed.policy_id
    $null = Wait-Event 'PARENT_POLICY_APPLIED' "request_id=$id " 15000
    $script:st = $null
    $null = Wait-Until { $script:st = Get-ScreenTime; $script:st.policy.source -eq 'PARENT_LOCAL' } 15000 'the engine uses the managed policy' 400
    Assert-True ($script:st.policy.version -eq 1 -and $script:st.policy.break_interval_secs -eq 2700) 'engine: version 1, break every 45 min'
    Assert-True ($script:st.evaluation.enforcement -eq 'DISPLAY_ONLY') 'the result is still display only'
    Assert-True ($script:st.evaluation.limit_secs -eq 7200 -or $script:st.evaluation.limit_secs -eq 10800) "today's limit comes from the managed rules ($($script:st.evaluation.limit_secs))"
    Step 'A-03' 'trusted request applied; engine follows'

    Write-Host ''
    Write-Host '== A-04 a request file writable by non-administrators is rejected =='
    $id = Next-Id
    Write-Request $id 1 (Rules '"weekend_limit_secs":10800' '"weekend_limit_secs":14400')
    & icacls.exe $requestFile /grant '*S-1-5-32-545:(M)' | Out-Null
    Assert-True ($LASTEXITCODE -eq 0) 'icacls granted Modify to BUILTIN\Users on the request file'
    Write-Host "request file SDDL: $((Get-Acl $requestFile).Sddl)"
    $p = Wait-Policy { $script:pol.last_request -and $script:pol.last_request.outcome -eq 'REJECTED_UNTRUSTED' } 25000 'REJECTED_UNTRUSTED recorded'
    Write-Host ("  last_request: " + ($p.last_request | ConvertTo-Json -Compress))
    Assert-True ($p.last_request.code -eq 'file_insecure' -and $p.last_request.request_id -eq 0) 'code file_insecure; the content was not read'
    Assert-True ($p.base_revision -eq 1 -and $p.rules.weekend_limit_secs -eq 10800) 'the policy did not change'
    $rejects = Count-Event 'PARENT_POLICY_REJECTED'
    Start-Sleep -Seconds 8
    Assert-True ((Count-Event 'PARENT_POLICY_REJECTED') -eq $rejects) 'the same untrusted file is not recorded again on every poll'
    Remove-Item $requestFile -Force
    Step 'A-04' 'untrusted file rejected'

    Write-Host ''
    Write-Host '== A-05 a standard user cannot write the request file =='
    $ran = $false
    try {
        $name = 'kdp2a' + (Get-Random -Maximum 99999)
        $chars = [char[]]'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789'
        $secret = -join (1..20 | ForEach-Object { $chars | Get-Random }) + '!aA1'
        $secure = ConvertTo-SecureString $secret -AsPlainText -Force
        $null = New-LocalUser -Name $name -Password $secure -AccountNeverExpires -ErrorAction Stop
        $script:testUser = $name
        $cred = New-Object System.Management.Automation.PSCredential("$env:COMPUTERNAME\$name", $secure)
        $marker = Join-Path $env:PUBLIC ("kdp2a-" + $PID + ".txt")
        $cmd = "/c (echo x> `"$requestFile`") & (if exist `"$requestFile`" (echo WROTE> `"$marker`") else (echo DENIED> `"$marker`"))"
        $proc = Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList $cmd -Credential $cred -WorkingDirectory $env:PUBLIC -WindowStyle Hidden -PassThru -ErrorAction Stop
        if (-not $proc.WaitForExit(30000)) { throw 'the standard-user process did not finish' }
        if (-not (Test-Path $marker)) { throw 'the standard-user process left no marker' }
        $ran = $true
        $mark = (Get-Content $marker | Select-Object -First 1).Trim()
        Remove-Item $marker -Force -ErrorAction SilentlyContinue
        Assert-True ($mark -eq 'DENIED') "a standard user's write to the agent folder is denied by Windows (marker: $mark)"
        Assert-True (-not (Test-Path $requestFile)) 'no request file appeared'
        Step 'A-05' 'standard user cannot write the request'
    }
    catch {
        if ($ran -or "$_" -like 'FAILED:*') { throw }
        Write-Host "A-05 could not be run on this runner: $_"
        Step 'A-05' "standard-user write attempt (could not start a process as another user: $_)" 'NOT RUN'
    }
    $sddl = (Get-Acl $dir).Sddl
    Assert-True (-not ($sddl -match '\(A;[^;]*;(FA|0x1f01ff|0x1301bf|GA|GW)[^)]*;;;(BU|AU|WD|IU)\)')) 'the agent folder DACL gives Users no write access'

    Write-Host ''
    Write-Host '== A-06 invalid rules, a stale base and a replay leave the policy alone =='
    $id = Next-Id
    Write-Request $id 1 (Rules '[["16:00","20:00"]]' '[["16:00","20:00"],["19:00","22:00"]]')
    $p = Wait-Result $id 'REJECTED_INVALID'
    Assert-True ($p.last_request.code -eq 'windows_overlap') 'code windows_overlap'
    $id = Next-Id
    Write-Request $id 1 (Rules '"break_duration_secs":600' '"break_duration_secs":5')
    $p = Wait-Result $id 'REJECTED_INVALID'
    Assert-True ($p.last_request.code -eq 'break_duration_secs_out_of_range') 'code break_duration_secs_out_of_range'
    $id = Next-Id
    Write-Request $id 0 (Rules '"weekend_limit_secs":10800' '"weekend_limit_secs":3600')
    $p = Wait-Result $id 'REJECTED_CONFLICT'
    Assert-True ($p.last_request.code -eq 'base_revision_mismatch') 'stale base revision -> conflict'
    $applied = Count-Event 'PARENT_POLICY_APPLIED'
    $history = @($p.history).Count
    # The same request id again, now with a matching base: it was handled.
    Write-Request $id 1 (Rules '"weekend_limit_secs":10800' '"weekend_limit_secs":3600')
    Start-Sleep -Seconds 8
    $p = Get-Policy
    Assert-True ((Count-Event 'PARENT_POLICY_APPLIED') -eq $applied -and $p.base_revision -eq 1) 'a replayed request id is not applied'
    Assert-True ($p.rules.weekend_limit_secs -eq 10800 -and $p.managed.policy_id -eq $policyId) 'the policy is still revision 1'
    Write-Host "history entries: $history (max 5 shown)"
    # A valid change on the current base is still possible.
    $id = Next-Id
    Write-Request $id 1 (Rules '"break_duration_secs":600' '"break_duration_secs":900')
    $p = Wait-Result $id 'APPLIED'
    Assert-True ($p.base_revision -eq 2 -and $p.rules.break_duration_secs -eq 900 -and $p.managed.policy_id -eq $policyId) 'revision 2, same policy id'
    Remove-Item $requestFile -Force
    Step 'A-06' 'invalid / conflicting / replayed requests rejected; valid one applied'

    Write-Host ''
    Write-Host '== A-07 the preview validates and evaluates a draft and changes nothing =='
    $before = Get-Policy
    $events = (Count-Event 'PARENT_POLICY_APPLIED') + (Count-Event 'PARENT_POLICY_REJECTED')
    $pv = Invoke-Preview (Rules '"weekday_limit_secs":7200' '"weekday_limit_secs":3600')
    Write-Host ("  preview: " + ($pv | ConvertTo-Json -Depth 6 -Compress))
    Assert-True ($pv.kind -eq 'POLICY_PREVIEW' -and $pv.valid -eq $true) 'valid draft'
    Assert-True (@($pv.week).Count -eq 7 -and $pv.week[0].limit_secs -eq 3600 -and $pv.week[5].limit_secs -eq 10800) 'week: weekdays 1 h, weekend 3 h'
    Assert-True ($pv.evaluation.enforcement -eq 'DISPLAY_ONLY' -and $pv.evaluation.used_secs -eq (Get-ScreenTime).today.active_secs) "evaluated with today's real usage"
    $bad = Invoke-Preview (Rules '"daily_limit_secs":7200' '"daily_limit_secs":5')
    Assert-True ($bad.valid -eq $false -and $bad.error -eq 'daily_limit_secs_out_of_range' -and $null -eq $bad.evaluation) 'invalid draft: error code, no evaluation'
    $after = Get-Policy
    Assert-True ($after.base_revision -eq $before.base_revision -and @($after.history).Count -eq @($before.history).Count) 'no revision or history change'
    Assert-True (((Count-Event 'PARENT_POLICY_APPLIED') + (Count-Event 'PARENT_POLICY_REJECTED')) -eq $events) 'no policy event'
    Assert-True (-not (Test-Path $requestFile)) 'the preview wrote no request file'
    Step 'A-07' 'preview is read-only'

    Write-Host ''
    Write-Host '== A-08 the policy survives an agent restart =='
    Stop-Agent
    Start-Agent
    $p = Wait-Policy { $script:pol.write_gate -eq 'DEV_ADMIN_FILE' } 20000 'gate open after the restart'
    Show-Policy $p
    Assert-True ($p.base_revision -eq 2 -and $p.managed.policy_id -eq $policyId -and $p.rules.break_duration_secs -eq 900) 'same revision, id and rules'
    Assert-True (@($p.history).Count -eq 5) 'the change history is kept'
    $st = Get-ScreenTime
    Assert-True ($st.policy.source -eq 'PARENT_LOCAL' -and $st.policy.version -eq 2) 'the engine starts with the managed policy'
    Step 'A-08' 'policy, identity and history persist'

    Write-Host ''
    Write-Host '== A-09 the desktop: parent mode only with --parent; opening it writes nothing =='
    $child = Start-Process -FilePath $desk -PassThru
    $started.Add($child)
    $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_ -match ' event=app_started .*mode=Child' }).Count -ge 1 } 60000 'child-mode desktop started' 250
    $null = $child.CloseMainWindow()
    $null = $child.WaitForExit(15000)
    $parent = Start-Process -FilePath $desk -ArgumentList '--parent' -PassThru
    $started.Add($parent)
    $null = Wait-Until { @(Get-DesktopLog | Where-Object { $_ -match ' event=app_started .*mode=Parent' }).Count -ge 1 } 60000 'parent-mode desktop started' 250
    $null = Wait-Until { $parent.Refresh(); $parent.MainWindowTitle -like '*Ebeveyn*' } 30000 'the parent window title' 250
    Write-Host "parent window title: $($parent.MainWindowTitle)"
    Start-Sleep -Seconds 8
    Assert-True (-not (Test-Path $requestFile)) 'opening the parent panel wrote no request file'
    Assert-True ((Get-Policy).base_revision -eq 2) 'the policy is unchanged'
    Assert-True (@(Get-DesktopLog | Where-Object { $_ -match 'parent_policy_request' }).Count -eq 0) 'the panel sent no save request on its own'
    # Case-sensitive: the verdict name OUTSIDE_ALLOWED_HOURS is not a rule.
    $leak = @(Get-DesktopLog | Where-Object { $_ -cmatch 'limit_secs|allowed_hours|break_interval|request_id|"rules"' })
    Assert-True ($leak.Count -eq 0) "the desktop log holds no rules ($($leak.Count) lines)"
    $null = $parent.CloseMainWindow()
    Assert-True ($parent.WaitForExit(15000)) 'the parent panel closes'
    Step 'A-09' 'parent mode is explicit; viewing writes nothing'

    Write-Host ''
    Write-Host '== A-10 gate closed again: the managed policy is not used; nothing was restricted =='
    # Hash after a clean stop: SQLite folds its write-ahead log into the file.
    Stop-Agent
    $dbHash = Sha $policyDb
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Agent
    $p = Wait-Policy { $script:pol.write_gate -eq 'DISABLED' } 20000 'gate DISABLED again'
    Show-Policy $p
    Assert-True ($p.source -eq 'BUILTIN_DEFAULT' -and $p.base_revision -eq 0 -and $p.rules.break_interval_secs -eq 1800) 'built-in rules are in force again'
    Assert-True ((Get-ScreenTime).policy.source -eq 'BUILTIN_DEFAULT') 'the engine does not use the managed policy'
    Write-Request (Next-Id) 0 (Rules)
    Start-Sleep -Seconds 6
    Assert-True ((Get-Policy).base_revision -eq 0) 'a request is ignored again'
    Stop-Agent
    Assert-True ((Sha $policyDb) -eq $dbHash) 'the policy database was not touched while the gate was closed'
    Start-Agent
    $usageAfter = Inspect $db
    Write-Host "usage db after:  $usageAfter"
    Assert-True ($usageAfter -match 'user_version=2 integrity=ok') 'usage database: schema v2, integrity ok'
    Assert-True (@(Get-ChildItem $dataDir -Filter '*.corrupt-*' -ErrorAction SilentlyContinue).Count -eq 0) 'nothing was quarantined'
    Assert-True ((Count-Event 'RESTRICTION_APPLIED') -eq 0 -and (Get-RestrictionState) -eq 'FREE') 'whole run: no restriction was applied'
    Assert-True (-not [KdSurface]::Exists($windowClass)) 'whole run: no restriction window'
    Step 'A-10' 'gate closed: defaults again, stores untouched, nothing restricted'

    $script:failed = $false
}
catch {
    Write-Host "ERROR: $_"
    Write-Host $_.ScriptStackTrace
    Write-Host '== agent parent policy events =='
    Get-AgentLog | Where-Object { $_ -match 'PARENT_POLICY|POLICY_|AGENT_ST|error' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
}
finally {
    Write-Host ''
    Write-Host '== desktop log =='
    Get-DesktopLog | Select-Object -Last 30 | ForEach-Object { Write-Host $_ }
    if ($script:testUser) { Remove-LocalUser -Name $script:testUser -ErrorAction SilentlyContinue }
    Stop-SafetyNet
    Remove-Kindora { Remove-Item $dlog, ($dlog + '.1') -Force -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host '== RESULTS (synthetic Windows CI, elevated runner; not the Lenovo) =='
    $results | ForEach-Object { Write-Host $_ }
    Write-Host "NOT RUN  the panel's Save button end to end on Windows, what the panel LOOKS like on Windows, a non-elevated panel on a real admin account, the Lenovo"
}
if ($script:failed -or -not $script:clean) { exit 1 }
exit 0
