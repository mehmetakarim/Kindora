# Kindora P2.B - device identity and pairing on Windows with the REAL
# LocalService agent, a REAL non-exportable CNG key, REAL file trust for the
# cloud configuration and a loopback server that verifies every signature:
#
#   B-01  default (no configuration): DISABLED, no cloud store, no network
#   B-02  a configuration writable by Users, or plain http without the DEV
#         switch, is refused; local features keep working
#   B-03  trusted configuration: UNPAIRED and silent until a code is asked for
#   B-10  (P2.C) administrator is not parent: the elevated runner account is
#         refused before any network request (account_not_supported)
#   B-11  (P2.C) from a STANDARD Windows account: a code; an approval file
#         writable by Users is ignored; an administrator-written file with a
#         wrong key does not pair; the right key alone does not pair either.
#         A standard user cannot write the approval file
#   B-04  code -> claimed -> approved -> PAIRED -> first signed sync; a parent
#         policy version seen on the server is recorded but never applied
#   B-05  a paired device refuses a new pairing and a cancel from the child side
#   B-06  outage + agent restart: still PAIRED, usage and policy untouched;
#         the device syncs again by itself when the server is back
#   B-07  revocation: UNPAIRED, identity and key gone, no more requests, local
#         policy and usage untouched; pairing again uses a NEW key
#   B-12  (P2.C) recovery: a denied application changes nothing; a released one
#         removes the identity and nothing else
#   B-08  the desktop app starts no pairing on its own
#   B-09  logs hold no code, name, id, key or signature; nothing was restricted
#
# The server here is a test double. Auth, RLS and the parent's approval run
# against a real local Supabase in cloud-p2b.yml. Synthetic GitHub runner: NOT
# a Lenovo test. Removes only what it created. PowerShell 5.1, ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture,
    [Parameter(Mandatory = $true)][string]$FakeCloud,
    [Parameter(Mandatory = $true)][string]$DesktopExe
)
$WorkName = 'p2b-pairing'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
$FakeCloud = (Resolve-Path $FakeCloud).Path
$DesktopExe = (Resolve-Path $DesktopExe).Path
$desk = Join-Path $dir 'kindora-desktop.exe'
$configFile = Join-Path $dir 'kindora-cloud.json'
$approvalFile = Join-Path $dir 'kindora-ownership-approval.json'
$script:testUser = $null
$requestFile = Join-Path $dir 'kindora-parent-policy-request.json'
$policyDb = Join-Path $dataDir 'kindora-policy.db'
$cloudDb = Join-Path $dataDir 'kindora-cloud.db'
$dlogDir = Join-Path $env:LOCALAPPDATA 'app.kindora.desktop.preview\logs'
$dlog = Join-Path $dlogDir 'desktop.log'
$port = 54329
$base = "http://127.0.0.1:$port"
$flags = ' --dev-restriction --dev-restriction-migrate --dev-parent-policy'
$results = New-Object System.Collections.Generic.List[string]
$secrets = New-Object System.Collections.Generic.List[string]

function Step([string]$id, [string]$name) {
    $results.Add(("PASS     {0}  {1}" -f $id, $name))
    Write-Host "== PASS $id $name =="
}
function Write-Config([string]$json) {
    $tmp = "$configFile.tmp"
    [System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath $tmp -Destination $configFile -Force
}
function Get-CloudState { return Invoke-RestMethod -Uri "$base/test/state" -TimeoutSec 5 }
function Set-Cloud([string]$json) {
    $null = Invoke-RestMethod -Uri "$base/test/set" -Method Post -Body $json -ContentType 'application/json' -TimeoutSec 5
}
function Get-Pairing([string]$cmd = 'pairing') {
    $q = Invoke-Helper $cmd
    if ($q.Code -ne 0) { return $null }
    return ($q.Text | ConvertFrom-Json).payload
}
function Wait-Phase([string]$phase, [int]$ms = 25000) {
    $script:pairing = $null
    $script:wantPhase = $phase
    $null = Wait-Until { $script:pairing = Get-Pairing; $script:pairing -and $script:pairing.phase -eq $script:wantPhase } $ms "phase $phase" 400
    # The code is a secret of this run: never print it.
    Write-Host ("OK: phase={0} detail={1} last_result={2}" -f $script:pairing.phase, $script:pairing.detail, $script:pairing.last_result)
    return $script:pairing
}
# cmd /c drops the first and the last quote, so the whole line is quoted once.
# Runs a helper command as the temporary STANDARD Windows user.
function Invoke-AsChild([string]$arguments) {
    $out = Join-Path $env:PUBLIC ("kdp2c-$PID-" + (Get-Random -Maximum 999999) + '.txt')
    $proc = Start-Process -FilePath "$env:SystemRoot\System32\cmd.exe" -ArgumentList "/c `"$arguments > `"$out`" 2>&1`"" -Credential $script:childCred -WorkingDirectory $env:PUBLIC -WindowStyle Hidden -PassThru
    if (-not $proc.WaitForExit(30000)) { throw 'the standard-user process did not finish' }
    $text = ''
    if (Test-Path $out) { $text = (Get-Content $out -Raw); Remove-Item $out -Force -ErrorAction SilentlyContinue }
    return "$text".Trim()
}
function Get-ChildPairing([string]$cmd) {
    $text = Invoke-AsChild "`"$helper`" $cmd"
    if ($text -eq '') { throw 'FAILED: the helper printed nothing as a standard user' }
    try { return ($text | ConvertFrom-Json).payload }
    catch { throw "FAILED: the helper gave no answer as a standard user: $text" }
}
function Write-Approval([string]$check, [string]$key, [string]$subject = 'pairing', [switch]$Untrusted) {
    $json = '{"kind":"kindora-ownership-approval","format_version":1,"subject":"' + $subject + '","check_number":"' + $check + '","approval_key":"' + $key + '"}'
    $tmp = "$approvalFile.tmp"
    [System.IO.File]::WriteAllText($tmp, $json, (New-Object System.Text.UTF8Encoding($false)))
    if ($Untrusted) {
        & icacls.exe $tmp /grant '*S-1-5-32-545:(M)' | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'icacls failed' }
    }
    Move-Item -LiteralPath $tmp -Destination $approvalFile -Force
}
function Wait-Pairing([scriptblock]$cond, [string]$what, [int]$ms = 25000) {
    $script:pairing = $null
    $script:pairingCond = $cond
    $null = Wait-Until { $script:pairing = Get-Pairing; $script:pairing -and (& $script:pairingCond $script:pairing) } $ms $what 400
    return $script:pairing
}
function Restart-Agent { Stop-Agent; Start-Agent }
function Get-CloudLog([string]$regex) { return @(Get-AgentLog | Where-Object { $_ -match 'event=(cloud|device_key)' -and $_ -match $regex }) }
function Assert-LocalKept([string]$when) {
    $p = (Invoke-Helper 'policy').Text | ConvertFrom-Json
    Assert-True ($p.payload.base_revision -eq 1 -and $p.payload.managed.policy_id -eq $script:policyId -and $p.payload.rules.break_interval_secs -eq 2700) "${when}: the local parent policy is unchanged"
    Assert-True ((Get-ScreenTime).policy.source -eq 'PARENT_LOCAL') "${when}: the engine still uses it"
    $u = Inspect $db
    Assert-True ($u -match 'user_version=2 integrity=ok') "${when}: usage database intact"
}

try {
    Start-SafetyNet 40
    Install-Kindora
    Copy-Item $DesktopExe $desk
    Remove-Item $dlog, ($dlog + '.1') -ErrorAction SilentlyContinue
    $server = Start-Process -FilePath $FakeCloud -ArgumentList "$port" -PassThru -WindowStyle Hidden
    $started.Add($server)
    $null = Wait-Until { try { $null = Get-CloudState; $true } catch { $false } } 15000 'the loopback server answers' 250

    Write-Host ''
    Write-Host '== B-01 default: no configuration, no cloud =='
    $p = Wait-Phase 'DISABLED'
    $r = Get-Pairing 'pairing-start'
    Assert-True ($r.phase -eq 'DISABLED' -and $r.request_result -eq 'not_available') 'a pairing request is refused'
    Assert-True (-not (Test-Path $cloudDb)) 'no cloud database was created'
    Assert-True ((Get-CloudState).requests -eq 0) 'no request was sent'
    Step 'B-01' 'cloud disabled by default'

    # A managed local policy, to see that nothing below touches it.
    Stop-Agent
    Set-BinPath $flags
    Start-Agent
    $json = '{"kind":"kindora-parent-policy-request","format_version":1,"request_id":1798300000001,"base_revision":0,"rules":' +
        '{"daily_limit_secs":7200,"weekday_limit_secs":7200,"weekend_limit_secs":10800,"allowed_hours":null,' +
        '"break_interval_secs":2700,"break_duration_secs":600,"first_warning_secs":300,"final_warning_secs":60,"idle_threshold_secs":300}}'
    [System.IO.File]::WriteAllText("$requestFile.tmp", $json, (New-Object System.Text.UTF8Encoding($false)))
    Move-Item -LiteralPath "$requestFile.tmp" -Destination $requestFile -Force
    $script:pol = $null
    $null = Wait-Until { $script:pol = ((Invoke-Helper 'policy').Text | ConvertFrom-Json).payload; $script:pol.base_revision -eq 1 } 25000 'the local policy was applied' 400
    $script:policyId = $script:pol.managed.policy_id
    Remove-Item $requestFile -Force
    Assert-LocalKept 'start'

    Write-Host ''
    Write-Host '== B-02 an untrusted or insecure configuration is refused =='
    $good = '{"version":1,"server_url":"' + $base + '","dev_allow_loopback_http":true}'
    Write-Config $good
    & icacls.exe $configFile /grant '*S-1-5-32-545:(M)' | Out-Null
    Assert-True ($LASTEXITCODE -eq 0) 'icacls granted Modify to BUILTIN\Users on the configuration'
    Restart-Agent
    $p = Wait-Phase 'UNAVAILABLE'
    Assert-True ($p.detail -eq 'cloud_config_untrusted') 'detail cloud_config_untrusted'
    Remove-Item $configFile -Force
    Write-Config ('{"version":1,"server_url":"' + $base + '"}')
    Restart-Agent
    $p = Wait-Phase 'UNAVAILABLE'
    Assert-True ($p.detail -eq 'cloud_config_insecure_url') 'plain http without the DEV switch is refused'
    Assert-True ((Get-CloudState).requests -eq 0) 'no request was sent'
    Assert-LocalKept 'refused configuration'
    Remove-Item $configFile -Force
    Step 'B-02' 'untrusted / insecure configuration refused'

    Write-Host ''
    Write-Host '== B-03 trusted configuration: silent until a code is asked for =='
    Write-Config $good
    Restart-Agent
    $p = Wait-Phase 'UNPAIRED'
    Start-Sleep -Seconds 8
    Assert-True ((Get-CloudState).requests -eq 0) 'an unpaired device sends nothing'
    Step 'B-03' 'unpaired and silent'

    Write-Host ''
    Write-Host '== B-10 administrator is not parent =='
    $r = Get-Pairing 'pairing-start'
    Assert-True ($r.phase -eq 'UNPAIRED' -and $r.request_result -eq 'account_not_supported') 'an administrator account is refused'
    Start-Sleep -Seconds 4
    Assert-True ((Get-CloudState).requests -eq 0) 'no code was asked for, nothing was sent'
    Step 'B-10' 'administrator account refused, no network'

    $name = 'kdp2c' + (Get-Random -Maximum 99999)
    $chars = [char[]]'abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789'
    $secret = -join (1..20 | ForEach-Object { $chars | Get-Random }) + '!aA1'
    $secure = ConvertTo-SecureString $secret -AsPlainText -Force
    $null = New-LocalUser -Name $name -Password $secure -AccountNeverExpires -ErrorAction Stop
    $script:testUser = $name
    Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $name -ErrorAction SilentlyContinue
    $script:childCred = New-Object System.Management.Automation.PSCredential("$env:COMPUTERNAME\$name", $secure)

    Write-Host ''
    Write-Host '== B-04 pairing with a real CNG key, asked for by a standard account =='
    $r = Get-ChildPairing 'pairing-start'
    Assert-True ($r.request_result -eq 'accepted') 'the pairing request was accepted'
    $p = Wait-Phase 'PENDING'
    Assert-True ($p.code -cmatch '^[2-9A-HJ-NP-Z]{8}$' -and $p.check_number -match '^\d{6}$') 'a code and a check number are shown'
    $secrets.Add($p.code)
    $check = $p.check_number
    $key1 = (Get-CloudState).key
    $secrets.Add($key1)
    $made = @(Get-CloudLog 'event=device_key_created')
    Assert-True ($made.Count -eq 1) "one device key was created: $($made[-1])"
    Set-Cloud '{"status":"claimed"}'
    $p = Wait-Phase 'CLAIMED'
    Assert-True ($null -eq $p.code -and $p.check_number -eq $check) 'claimed: the code is gone, the check number stays'
    Assert-True ($p.owner_hint -eq 't***t@example.test' -and -not $p.locally_approved) 'the device shows which account it would join'

    Write-Host '== B-11 the approval on the device =='
    $right = 'ABCD2345EFGH6789'
    $wrong = 'WWWW2345EFGH6789'
    $secrets.Add($right)
    $secrets.Add($wrong)
    Set-Cloud ('{"approval_key":"' + $right + '"}')
    $text = Invoke-AsChild "(echo x> `"$approvalFile`")"
    Assert-True (-not (Test-Path $approvalFile)) 'a standard user cannot write the approval file'
    Write-Approval $check $right 'pairing' -Untrusted
    $p = Wait-Pairing { param($x) $x.detail -eq 'approval_untrusted' } 'the file writable by Users is refused'
    Assert-True (-not (Get-CloudState).locally_approved) 'the right key in an untrusted file was not sent'
    Write-Approval $check $wrong
    $p = Wait-Pairing { param($x) $x.detail -eq 'wrong_approval' } 'an administrator without the key is refused'
    $s = Get-CloudState
    Assert-True ($s.wrong_approvals -eq 1 -and -not $s.locally_approved -and $p.phase -eq 'CLAIMED') 'administrator rights alone do not approve; one attempt per file'
    Assert-True ($s.account -eq 'standard') 'the server was told the kind of the asking account'
    Write-Approval $check $right
    $p = Wait-Pairing { param($x) $x.locally_approved } 'the right key from the trusted file is accepted'
    Start-Sleep -Seconds 4
    Assert-True ((Get-Pairing).phase -eq 'CLAIMED') 'the approval on the device alone does not pair'
    Remove-Item $approvalFile -Force
    Step 'B-11' 'device approval needs the parent key AND a trusted file; it does not pair alone'

    Set-Cloud '{"status":"approved"}'
    $p = Wait-Phase 'PAIRED'
    Assert-True ($p.family_name -eq 'KdTestFamily' -and $p.child_name -eq 'KdTestChild' -and $p.device_name -eq 'KdTestPc') 'the child screen can show family, profile and device name'
    $null = Wait-Until { (Get-CloudState).syncs -ge 1 } 20000 'first signed sync' 400
    $s = Get-CloudState
    Assert-True (@($s.refused).Count -eq 0) 'the server verified every signature (none refused)'
    $null = Wait-Until { (Get-CloudLog 'CLOUD_POLICY_VERSION_SEEN').Count -ge 1 } 10000 'server policy version recorded' 250
    Assert-True ((Get-CloudLog 'version=3 applied=false').Count -eq 1) 'the assigned version was recorded, not applied'
    Assert-LocalKept 'paired'
    Step 'B-04' 'paired; signatures verified; server policy not applied'

    Write-Host ''
    Write-Host '== B-05 the child side cannot re-pair or remove =='
    $r = Get-Pairing 'pairing-start'
    Assert-True ($r.phase -eq 'PAIRED' -and $r.request_result -eq 'already_paired') 'start refused: already_paired'
    $r = Get-Pairing 'pairing-cancel'
    Assert-True ($r.phase -eq 'PAIRED' -and $r.request_result -eq 'not_pending') 'cancel refused: not_pending'
    Assert-True ((Get-CloudState).starts -eq 1) 'the server saw no second start'
    Step 'B-05' 'paired device refuses re-pairing and cancel'

    Write-Host ''
    Write-Host '== B-06 outage and restart =='
    Set-Cloud '{"down":true}'
    Restart-Agent
    $null = Wait-Until { $script:q = Get-Pairing; $script:q -and $script:q.detail -eq 'offline' } 30000 'offline is reported' 400
    Assert-True ($script:q.phase -eq 'PAIRED' -and $script:q.family_name -eq 'KdTestFamily') 'offline: still paired'
    Assert-LocalKept 'offline'
    $before = (Get-CloudState).syncs
    Set-Cloud '{"down":false}'
    $null = Wait-Until { (Get-CloudState).syncs -gt $before } 90000 'the device synced again by itself' 1000
    $s = Get-CloudState
    Assert-True ($s.key -eq $key1 -and @($s.refused).Count -eq 0) 'same key after the restart, every signature verified'
    Step 'B-06' 'outage and restart keep everything; automatic re-sync'

    Write-Host ''
    Write-Host '== B-07 revocation =='
    Set-Cloud '{"revoked":true}'
    Restart-Agent
    $p = Wait-Phase 'UNPAIRED'
    Assert-True ($p.last_result -eq 'revoked' -and $null -eq $p.family_name) 'revoked: identity removed'
    $n = (Get-CloudState).requests
    Start-Sleep -Seconds 8
    Assert-True ((Get-CloudState).requests -eq $n) 'no request after the revocation'
    Assert-LocalKept 'revoked'
    $r = Get-ChildPairing 'pairing-start'
    Assert-True ($r.request_result -eq 'accepted') 'a new pairing can be asked for'
    $p = Wait-Phase 'PENDING'
    $key2 = (Get-CloudState).key
    $secrets.Add($key2)
    Assert-True ($key2 -ne $key1) 'the new pairing uses a new key'
    $r = Get-ChildPairing 'pairing-cancel'
    $p = Wait-Phase 'UNPAIRED'
    Assert-True ($p.last_result -eq 'cancelled') 'cancelled'
    Step 'B-07' 'revocation removes the identity and nothing else'

    Write-Host ''
    Write-Host '== B-12 recovery =='
    Start-Sleep -Seconds 6
    $r = Get-ChildPairing 'pairing-start'
    Assert-True ($r.request_result -eq 'accepted') 'third pairing asked for'
    $p = Wait-Phase 'PENDING'
    $secrets.Add($p.code)
    $key3 = (Get-CloudState).key
    $secrets.Add($key3)
    Set-Cloud '{"status":"claimed"}'
    $p = Wait-Phase 'CLAIMED'
    Write-Approval $p.check_number $right
    $p = Wait-Pairing { param($x) $x.locally_approved } 'approved on the device'
    Set-Cloud '{"status":"approved"}'
    $p = Wait-Phase 'PAIRED'
    foreach ($outcome in @('denied', 'released')) {
        $r = Get-ChildPairing 'recovery-start'
        Assert-True ($r.request_result -eq 'accepted') "recovery ($outcome): an application can be opened"
        $p = Wait-Pairing { param($x) $x.recovery.phase -eq 'PENDING' } 'a recovery code is shown'
        $secrets.Add($p.recovery.code)
        Assert-True ($p.phase -eq 'PAIRED') 'opening an application changes nothing'
        Set-Cloud '{"recovery":"claimed"}'
        $p = Wait-Pairing { param($x) $x.recovery.phase -eq 'CLAIMED' } 'the application was claimed'
        Write-Approval $p.check_number $right 'recovery'
        $p = Wait-Pairing { param($x) $x.recovery.phase -eq 'REVIEWING' } 'the application waits for proof'
        Assert-True ($p.phase -eq 'PAIRED') 'still paired while it is reviewed'
        Remove-Item $approvalFile -Force
        Set-Cloud ('{"recovery":"' + $outcome + '"}')
        Restart-Agent
        if ($outcome -eq 'denied') {
            $p = Wait-Pairing { param($x) $x.recovery_result -eq 'denied' } 'the refusal is reported'
            Assert-True ($p.phase -eq 'PAIRED' -and $p.family_name -eq 'KdTestFamily' -and (Get-CloudState).key -eq $key3) 'a refused application leaves the ownership as it was'
        }
        else {
            $p = Wait-Phase 'UNPAIRED'
            Assert-True ($p.last_result -match '^(recovered|revoked)$' -and $null -eq $p.family_name) 'released: identity removed'
        }
        Assert-LocalKept "recovery $outcome"
    }
    Step 'B-12' 'recovery never transfers; a refusal changes nothing'

    Write-Host ''
    Write-Host '== B-08 the desktop starts no pairing on its own =='
    $starts = (Get-CloudState).starts
    $child = Start-Process -FilePath $desk -PassThru
    $started.Add($child)
    $null = Wait-Until { (Test-Path $dlog) -and @(Get-Content $dlog | Where-Object { $_ -match ' event=app_started .*mode=Child' }).Count -ge 1 } 60000 'the desktop started' 250
    Start-Sleep -Seconds 6
    Assert-True ((Get-CloudState).starts -eq $starts -and (Get-Pairing).phase -eq 'UNPAIRED') 'no pairing was started'
    $null = $child.CloseMainWindow()
    Assert-True ($child.WaitForExit(15000)) 'the desktop closes'
    Step 'B-08' 'desktop is passive'

    Write-Host ''
    Write-Host '== B-09 nothing secret in the logs; nothing restricted =='
    foreach ($x in @('KdTestFamily', 'KdTestChild', 'KdTestPc', 'example.test', '0b7e1a52', '1b7e1a52', 'x-kindora', 'KindoraDevice-')) { $secrets.Add($x) }
    $all = @(Get-AgentLog) + @(Get-Content $dlog)
    foreach ($x in $secrets) {
        $hits = @($all | Where-Object { $_.Contains($x) }).Count
        if ($hits -ne 0) { throw 'FAILED: a secret or personal value is in a log' }
    }
    Assert-True $true "$($secrets.Count) values checked in $($all.Count) log lines: none found"
    Assert-True (@(Get-Events 'RESTRICTION_APPLIED').Count -eq 0 -and (Get-RestrictionState) -eq 'FREE') 'no restriction was applied'
    Assert-True (@(Get-ChildItem $dataDir -Filter '*.corrupt-*' -ErrorAction SilentlyContinue).Count -eq 0) 'nothing was quarantined'
    $sddl = (Get-Acl $dataDir).Sddl
    Assert-True (-not ($sddl -match ';;;(BU|WD|IU|AU)\)')) 'the data folder gives no access to ordinary users'
    Step 'B-09' 'clean logs, no restriction'

    $script:failed = $false
}
catch {
    Write-Host "ERROR: $_"
    Write-Host $_.ScriptStackTrace
    Write-Host '== agent cloud events =='
    Get-AgentLog | Where-Object { $_ -match 'cloud|device_key|AGENT_ST|error' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
}
finally {
    if ($script:testUser) { Remove-LocalUser -Name $script:testUser -ErrorAction SilentlyContinue }
    Stop-SafetyNet
    Remove-Kindora { Remove-Item $dlog, ($dlog + '.1') -Force -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host '== RESULTS (synthetic Windows CI, loopback test server; not the Lenovo) =='
    $results | ForEach-Object { Write-Host $_ }
    Write-Host 'NOT RUN  a hosted Supabase project, HTTPS to a real server, a TPM-backed key on real hardware, what the screens LOOK like on Windows, the Lenovo'
}
if ($script:failed -or -not $script:clean) { exit 1 }
exit 0
