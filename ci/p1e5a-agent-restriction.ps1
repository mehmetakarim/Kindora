# Kindora P1E.5A - agent integration with a REAL NT AUTHORITY\LocalService
# service: secure DEV control file, replay protection, working epoch, verified
# backup + SQLite v2 migration, fail-open.
#
# The "Restricted" state is INTERNAL to the agent in this phase: no window, no
# session lock, no input interception. The script only reads agent log lines
# and the database. It removes only what it created.
#
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [Parameter(Mandatory = $true)][string]$Fixture
)

$ErrorActionPreference = 'Stop'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$agentExe = Join-Path $dir 'kindora-agent.exe'
$control = Join-Path $dir 'kindora-dev-restriction.json'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$db = Join-Path $dataDir 'kindora.db'
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$Fixture = (Resolve-Path $Fixture).Path
$work = Join-Path $env:TEMP ("kindora-p1e5a-" + $PID)
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'
$dirSddl = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)'
$fileSddl = 'O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)'

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}
function Wait-Until([scriptblock]$cond, [int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if (& $cond) { return $sw.ElapsedMilliseconds }
        Start-Sleep -Milliseconds 250
    }
    throw "TIMEOUT: $what"
}
function Get-AgentLog {
    if (Test-Path $agentLog) { return @(Get-Content $agentLog) }
    return @()
}
# Agent lifecycle events of one kind (the agent logs every stored event).
function Get-Events([string]$kind) {
    return @(Get-AgentLog | Where-Object { $_ -match ("event=screen_time kind=" + $kind + " ") })
}
function Wait-Event([string]$kind, [string]$detailRegex, [int]$ms, [int]$atLeast = 1) {
    $script:hit = @()
    $elapsed = Wait-Until { $script:hit = @(Get-Events $kind | Where-Object { $_ -match $detailRegex }); $script:hit.Count -ge $atLeast } $ms "$kind /$detailRegex/ x$atLeast"
    Write-Host ("OK: {0} ({1} ms): {2}" -f $kind, $elapsed, $script:hit[-1])
    return $elapsed
}
function Set-BinPath([string]$flags) {
    # PowerShell 5.1 does not escape embedded quotes for native commands.
    $bin = '\"' + $agentExe + '\" service' + $flags
    & sc.exe config $svc binPath= $bin | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc config failed ($LASTEXITCODE)" }
    $qc = sc.exe qc $svc | Out-String
    if (-not $qc.Contains('kindora-agent.exe" service' + $flags)) { throw "binPath not applied: $qc" }
}
function Start-Agent {
    $before = @(Get-AgentLog | Where-Object { $_ -match 'event=agent_started ' }).Count
    sc.exe start $svc | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc start failed ($LASTEXITCODE)" }
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'service Running'
    $null = Wait-Until { @(Get-AgentLog | Where-Object { $_ -match 'event=agent_started ' }).Count -gt $before } 20000 'agent_started'
    $null = Wait-Until { @(Get-Events 'AGENT_START').Count -gt $script:starts } 20000 'AGENT_START event'
    $script:starts = @(Get-Events 'AGENT_START').Count
    $last = @(Get-Events 'AGENT_START')[-1]
    if ($last -notmatch 'persistent=true') { throw "agent store is not persistent: $last" }
}
function Stop-Agent {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        $null = Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped'
    }
}
# Inspects a COPY of the database. Opening the live file as an administrator
# creates -wal/-shm files that the LocalService agent cannot open afterwards
# (observed: "unable to open database file" -> in-memory fallback).
function Inspect([string]$path) {
    $scratch = Join-Path $work ([Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $scratch | Out-Null
    try {
        foreach ($suffix in @('', '-wal', '-shm')) {
            if (Test-Path -LiteralPath ($path + $suffix)) { Copy-Item -LiteralPath ($path + $suffix) -Destination $scratch }
        }
        $out = (& $Fixture inspect (Join-Path $scratch (Split-Path $path -Leaf)) | Out-String).Trim()
        if ($LASTEXITCODE -ne 0) { throw "inspect failed: $out" }
        return $out
    }
    finally { Remove-Item -Recurse -Force $scratch -ErrorAction SilentlyContinue }
}
# Writes the control file with a secure owner and DACL (admin-only write).
function Write-Control([string]$json) {
    [System.IO.File]::WriteAllText($control, $json, (New-Object System.Text.UTF8Encoding($false)))
    $acl = New-Object System.Security.AccessControl.FileSecurity
    $acl.SetSecurityDescriptorSddlForm($fileSddl, $sections)
    [System.IO.File]::SetAccessControl($control, $acl)
}
function Apply-Json([int]$id, [int]$secs) {
    return '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":' + $id + ',"duration_secs":' + $secs + '}'
}
function Release-Json([int]$id) {
    return '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"release","request_id":' + $id + '}'
}
function Applied-Count { return @(Get-Events 'RESTRICTION_APPLIED').Count }

$script:starts = 0
New-Item -ItemType Directory $work -Force | Out-Null
$createdData = -not (Test-Path $dataDir)
Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'

try {
    Write-Host '== Install: secure directory, LocalService service, NO flags =='
    New-Item -ItemType Directory $dir | Out-Null
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm($dirSddl, $sections)
    [System.IO.Directory]::SetAccessControl($dir, $dirAcl)
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'
    $account = (Get-CimInstance Win32_Service -Filter "Name='$svc'").StartName
    Assert-True ($account -eq 'NT AUTHORITY\LocalService') "service account is LocalService ($account)"

    Write-Host '== Phase 0: feature off (default) - P1.D behaviour, schema v1 =='
    # A valid, secure apply request is present but must be ignored without the flag.
    Write-Control (Apply-Json 5 600)
    Start-Agent
    Start-Sleep -Seconds 8
    Stop-Agent
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'kind=(RESTRICTION|DB_BACKUP|DB_MIGRAT)' }).Count -eq 0) 'no restriction, backup or migration events without the flag'
    $v1 = Inspect $db
    Write-Host "  $v1"
    Assert-True ($v1 -match 'user_version=1 integrity=ok') 'database stays schema v1'
    Assert-True ($v1 -match 'agent_starts=1 agent_stops=1') 'usage store persisted start/stop'
    Remove-Item $control

    Write-Host '== Phase 1: --dev-restriction WITHOUT migration permission =='
    Set-BinPath ' --dev-restriction'
    Write-Control (Apply-Json 6 600)
    Start-Agent
    $null = Wait-Event 'RESTRICTION_DISABLED' 'reason=migration_not_enabled' 15000
    Start-Sleep -Seconds 8
    Stop-Agent
    Assert-True ((Applied-Count) -eq 0) 'no restriction on a v1 database'
    Assert-True ((Inspect $db) -match 'user_version=1 integrity=ok') 'database still schema v1'
    Assert-True (@(Get-ChildItem $dataDir -Filter '*.bak').Count -eq 0) 'no backup was taken'
    Remove-Item $control

    Write-Host '== Phase 2: --dev-restriction --dev-restriction-migrate =='
    Set-BinPath ' --dev-restriction --dev-restriction-migrate'
    Start-Agent
    $null = Wait-Event 'DB_BACKUP_CREATED' 'content_hash=' 15000
    $null = Wait-Event 'DB_MIGRATED' 'from=1 to=2' 15000
    $null = Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=0 ledger_readable=true' 15000
    $backupLine = @(Get-Events 'DB_BACKUP_CREATED')[-1]
    Assert-True ($backupLine -match 'file=(\S+) content_hash=([0-9a-f]+)') 'backup event names the file and its content hash'
    $backupFile = Join-Path $dataDir $Matches[1]
    $backupHash = $Matches[2]
    Assert-True (Test-Path $backupFile) "backup file exists ($backupFile)"
    $bk = Inspect $backupFile
    Write-Host "  backup: $bk"
    Assert-True ($bk -match 'user_version=1 integrity=ok') 'backup is an intact schema v1 database'
    Assert-True ($bk -match ("content_hash=" + $backupHash + " ")) 'backup content hash matches the event'
    Assert-True ($bk -match 'agent_starts=2 agent_stops=2') 'backup holds the earlier usage/lifecycle data'

    Write-Host '== No control file: no restriction =='
    Start-Sleep -Seconds 12
    Assert-True ((Applied-Count) -eq 0) 'no control file -> no restriction'

    Write-Host '== Invalid JSON is rejected =='
    Write-Control '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":7,'
    $null = Wait-Event 'RESTRICTION_DEV_REJECTED' 'code=parse_error:invalid_json' 20000
    Write-Control (Apply-Json 8 1801)
    $null = Wait-Event 'RESTRICTION_DEV_REJECTED' 'code=parse_error:duration_above_maximum' 20000
    Assert-True ((Applied-Count) -eq 0) 'invalid control files never restrict'

    Write-Host '== Insecure ACL is rejected (valid content, Users can write) =='
    # The DACL is weakened BEFORE the valid content is written, so the file is
    # never both valid and secure.
    $out = & icacls.exe $control /grant '*S-1-5-32-545:(M)' /Q 2>&1
    Assert-True ($LASTEXITCODE -eq 0) "icacls grant Users modify ($out)"
    [System.IO.File]::WriteAllText($control, (Apply-Json 9 600), (New-Object System.Text.UTF8Encoding($false)))
    $null = Wait-Event 'RESTRICTION_DEV_REJECTED' 'code=file_insecure:writable_by_untrusted' 20000
    Start-Sleep -Seconds 7
    Assert-True ((Applied-Count) -eq 0) 'insecure control file never restricts'
    Assert-True (@(Get-Events 'RESTRICTION_DEV_REJECTED' | Where-Object { $_ -match 'S-1-|request_id=|Program Files' }).Count -eq 0) 'rejection events carry only a code'
    Remove-Item $control

    Write-Host '== Valid secure request: LocalService reads it, restriction applies and expires =='
    Write-Control (Apply-Json 42 15)
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=42 secs=15' 20000
    # "hard_deadline" with (almost) the whole 15 s consumed is the same on-time
    # end: the two clocks reached the deadline 1 ms apart (OBS-015).
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=(expired|hard_deadline consumed_ms=14[5-9]\d\d\D)' 40000
    Write-Host '== Replay: the unchanged file must not restart the restriction =='
    $null = Wait-Event 'RESTRICTION_REQUEST_REPLAYED' 'request_id=42 last_request_id=42' 20000
    Start-Sleep -Seconds 12
    Assert-True ((Applied-Count) -eq 1) 'unchanged file did not restart the restriction'
    Assert-True (@(Get-Events 'RESTRICTION_REQUEST_REPLAYED').Count -eq 1) 'replay is recorded once, not on every poll'

    Write-Host '== Agent restart with the old file in place =='
    Stop-Agent
    $mid = Inspect $db
    Write-Host "  $mid"
    Assert-True ($mid -match 'user_version=2 integrity=ok') 'database is schema v2 and intact'
    Assert-True ($mid -match 'last_request_id=42 restricted=false') 'restriction record cleared, replay mark kept'
    Assert-True ($mid -match 'agent_starts=3 agent_stops=3') 'usage store keeps persisting on schema v2'
    Start-Agent
    $null = Wait-Event 'RESTRICTION_ENABLED' 'last_request_id=42' 15000
    $epochs = @(Get-Events 'RESTRICTION_ENABLED' | ForEach-Object { if ($_ -match 'epoch=([0-9a-f]{16})') { $Matches[1] } })
    Write-Host ("  epochs: " + ($epochs -join ' '))
    Assert-True ($epochs.Count -eq 2 -and $epochs[0] -ne $epochs[1] -and $epochs[0] -ne '0000000000000000') 'each agent start has a new non-zero epoch'
    Start-Sleep -Seconds 12
    Assert-True ((Applied-Count) -eq 1) 'old request not applied after agent restart'
    Assert-True (@(Get-Events 'DB_BACKUP_CREATED').Count -eq 1 -and @(Get-Events 'DB_MIGRATED').Count -eq 1) 'no second backup or migration'

    Write-Host '== Deleted and recreated file, and an older id =='
    Remove-Item $control
    Start-Sleep -Seconds 7
    Write-Control (Apply-Json 42 15)
    Start-Sleep -Seconds 12
    Assert-True ((Applied-Count) -eq 1) 'recreated file with the same id is not applied'
    Write-Control (Apply-Json 41 600)
    $null = Wait-Event 'RESTRICTION_REQUEST_REPLAYED' 'request_id=41 last_request_id=42' 20000
    Assert-True ((Applied-Count) -eq 1) 'older id is refused'

    Write-Host '== New id is accepted; agent restart releases it (epoch_changed) =='
    Write-Control (Apply-Json 43 600)
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=43 secs=600' 20000
    Stop-Agent
    Assert-True ((Inspect $db) -match 'last_request_id=43 restricted=true') 'active record persisted while the agent is stopped'
    Start-Agent
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=epoch_changed' 15000
    Start-Sleep -Seconds 12
    Assert-True ((Applied-Count) -eq 2) 'restarted agent did not resume or re-apply the restriction'

    Write-Host '== Release request; repeated release is safe =='
    Write-Control (Apply-Json 44 600)
    $null = Wait-Event 'RESTRICTION_APPLIED' 'request_id=44' 20000
    Write-Control (Release-Json 45)
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $released = @(Get-Events 'RESTRICTION_RELEASED').Count
    Write-Control (Release-Json 45)
    Start-Sleep -Seconds 12
    Assert-True (@(Get-Events 'RESTRICTION_RELEASED').Count -eq $released) 'repeated release changes nothing'
    Assert-True ((Applied-Count) -eq 3) 'exactly three restrictions were ever applied (42, 43, 44)'

    Write-Host '== Final state =='
    Stop-Agent
    $final = Inspect $db
    Write-Host "  $final"
    Assert-True ($final -match 'user_version=2 integrity=ok') 'final database intact'
    Assert-True ($final -match 'last_request_id=45 restricted=false') 'final state free, mark kept'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'screen_time_flush_failed|RESTRICTION_STORE_ERROR|DB_MIGRATION_FAILED|DB_BACKUP_FAILED' }).Count -eq 0) 'no storage errors'
    Assert-True ((Inspect $backupFile) -match ("user_version=1 integrity=ok content_hash=" + $backupHash + " ")) 'backup untouched at the end'
    Write-Host 'RESULT: all checks passed'
}
catch {
    Write-Host "ERROR: $_"
    Write-Host '== agent log (restriction related, last 80) =='
    Get-AgentLog | Where-Object { $_ -match 'RESTRICTION|DB_|AGENT_ST|restriction|error' } | Select-Object -Last 80 | ForEach-Object { Write-Host $_ }
    throw
}
finally {
    $s = Get-Service $svc -ErrorAction SilentlyContinue
    if ($s) {
        if ($s.Status -ne 'Stopped') { sc.exe stop $svc | Out-Null; Start-Sleep -Seconds 3 }
        sc.exe delete $svc | Out-Null
    }
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
    if ($createdData -and (Test-Path $dataDir)) { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue }
    if (Test-Path $agentLog) { Remove-Item -Force $agentLog -ErrorAction SilentlyContinue }
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
}
exit 0
