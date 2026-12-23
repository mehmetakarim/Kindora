# Kindora P1.E.6B.1 - validation of the Lenovo acceptance tools on a SYNTHETIC
# Windows CI environment (real NT AUTHORITY\LocalService service, synthetic
# data). Covers packaging/p1e6b1-lenovo/*.ps1:
#   inventory (read-only), backup (cold copy + verify), dev-mode (enable with
#   verified backup / migration, disable), restore (full rollback).
# Data scenarios: SQLite v1 and v2, leftover -wal/-shm, backup verification,
# a migration that cannot run, content integrity before/after.
#
# This is NOT the Lenovo acceptance and proves nothing about that device.
# The script removes only what it created. Runs under Windows PowerShell 5.1.
# Kept ASCII-only.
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
$backupRoot = 'C:\KindoraDevBackup'
$Fixture = (Resolve-Path $Fixture).Path
$BinDir = (Resolve-Path $BinDir).Path
$tools = (Resolve-Path (Join-Path $PSScriptRoot '..\packaging\p1e6b1-lenovo')).Path
$inv = Join-Path $tools 'inventory-kindora-lenovo.ps1'
$bak = Join-Path $tools 'backup-kindora-lenovo.ps1'
$dev = Join-Path $tools 'dev-mode-kindora-lenovo.ps1'
$res = Join-Path $tools 'restore-kindora-lenovo.ps1'
$work = Join-Path $env:TEMP ("kindora-lenovo-tools-" + $PID)
$ps5 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$ps7 = (Get-Command pwsh.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
$plain = '"' + $agentExe + '" service'
$fileSddl = 'O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)'
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'

$script:results = New-Object System.Collections.Generic.List[string]
$script:failed = $false
function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}
function Scenario([string]$id, [string]$name, [scriptblock]$body) {
    Write-Host ''
    Write-Host "== $id $name =="
    try { & $body; $script:results.Add("PASS     $id  $name") }
    catch { $script:failed = $true; $script:results.Add("FAIL     $id  $name"); Write-Host "FAIL: $id - $($_.Exception.Message)" }
}
function Not-Run([string]$id, [string]$name, [string]$why) { $script:results.Add("NOT RUN  $id  $name ($why)") }
function Wait-Until([scriptblock]$cond, [int]$ms, [string]$what) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if (& $cond) { return }
        Start-Sleep -Milliseconds 250
    }
    throw "TIMEOUT: $what"
}
function Get-AgentLog {
    if (Test-Path $agentLog) { return @(Get-Content $agentLog) }
    return @()
}
function Get-Events([string]$kind) {
    return @(Get-AgentLog | Where-Object { $_ -match ("event=screen_time kind=" + $kind + " ") })
}
function Start-Agent([bool]$wantPersistent = $true) {
    $before = @(Get-Events 'AGENT_START').Count
    sc.exe start $svc | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "sc start failed ($LASTEXITCODE)" }
    Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'service Running'
    Wait-Until { @(Get-Events 'AGENT_START').Count -gt $before } 20000 'AGENT_START event'
    $last = @(Get-Events 'AGENT_START')[-1]
    if ($wantPersistent -and $last -notmatch 'persistent=true') { throw "agent store is not persistent: $last" }
    return $last
}
function Stop-Agent {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped'
    }
    Wait-Until { @(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0 } 10000 'agent process gone'
}
function Kill-Agent {
    $id = (Get-CimInstance Win32_Service -Filter "Name='$svc'").ProcessId
    & taskkill.exe /F /PID $id | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "taskkill failed ($LASTEXITCODE)" }
    Wait-Until { (Get-Service $svc).Status -eq 'Stopped' } 30000 'service Stopped after kill'
    Wait-Until { @(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0 } 10000 'agent process gone'
}
function Get-AgentPid { return [int](Get-CimInstance Win32_Service -Filter "Name='$svc'").ProcessId }
function Get-BinPath { return (Get-CimInstance Win32_Service -Filter "Name='$svc'").PathName }
# Inspects a COPY (NOTE-012): the live files are never opened with SQLite.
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
function Field([string]$text, [string]$name) {
    if ($text -match ("(^| )" + $name + "=(\S+)")) { return $Matches[2] }
    throw "field $name not in: $text"
}
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
# Runs one of the tools in a child PowerShell and returns exit code and text.
function Run-Tool([string]$shell, [string]$file, [string[]]$list = @()) {
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $shell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File $file @list 2>&1 | ForEach-Object { "$_" } | Out-String)
        $code = $LASTEXITCODE
    }
    finally { $ErrorActionPreference = $old }
    Write-Host $out
    return @{ Code = $code; Text = $out }
}
function Backup-Dir($run) {
    if ($run.Text -match 'backup_dir=(\S+)') { return $Matches[1] }
    throw 'backup_dir not reported'
}
# Everything the read-only tools must not change.
function Fingerprint {
    $parts = @()
    $s = Get-CimInstance Win32_Service -Filter "Name='$svc'"
    if ($s) { $parts += "$($s.PathName)|$($s.StartMode)|$($s.StartName)|$($s.State)|$($s.ProcessId)" }
    if (Test-Path $dir) {
        $parts += @(Get-ChildItem $dir -File -Recurse | Sort-Object FullName | ForEach-Object { "$($_.FullName)|$(Sha $_.FullName)" })
        $parts += (Get-Acl $dir).Sddl
    }
    if (Test-Path $dataDir) { $parts += @(Get-ChildItem $dataDir -Force | Sort-Object Name | ForEach-Object { $_.Name }) }
    $parts += "backup_root=$(Test-Path $backupRoot)"
    $parts += "tasks=$(@(Get-ScheduledTask -TaskPath '\Kindora\' -ErrorAction SilentlyContinue).Count)"
    return ($parts -join "`n")
}
function Write-Control([string]$json) {
    [System.IO.File]::WriteAllText($control, $json, (New-Object System.Text.UTF8Encoding($false)))
    $acl = New-Object System.Security.AccessControl.FileSecurity
    $acl.SetSecurityDescriptorSddlForm($fileSddl, $sections)
    [System.IO.File]::SetAccessControl($control, $acl)
}
function New-Backup {
    Start-Sleep -Seconds 2   # backup folders are named by the second
    $r = Run-Tool $ps5 $bak @('-Yes')
    Assert-True ($r.Code -eq 0) 'backup exits 0'
    return (Backup-Dir $r)
}
function Assert-Refused($run, [string]$what, [string]$binBefore, [int]$pidBefore, [int]$eventsBefore) {
    Assert-True ($run.Code -eq 1) "$what -> refused (exit 1)"
    Assert-True ((Get-BinPath) -eq $binBefore) "$what -> binPath unchanged"
    Assert-True ((Get-AgentPid) -eq $pidBefore) "$what -> service was not restarted"
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'kind=(RESTRICTION_|DB_BACKUP|DB_MIGRAT)' }).Count -eq $eventsBefore) "$what -> no restriction/backup/migration event"
}
function Count-Feature { return @(Get-AgentLog | Where-Object { $_ -match 'kind=(RESTRICTION_|DB_BACKUP|DB_MIGRAT)' }).Count }

New-Item -ItemType Directory $work -Force | Out-Null
$createdData = -not (Test-Path $dataDir)
if ((Test-Path $dir) -or (Get-Service $svc -ErrorAction SilentlyContinue) -or (Test-Path $backupRoot)) { throw 'the runner is not clean (install dir, service or backup root exists)' }
Write-Host "runner: user=$env:USERNAME ps5=$ps5 ps7=$ps7"

try {
    Scenario 'T-01' 'scripts are ASCII-only and parse under Windows PowerShell 5.1' {
        $check = Join-Path $work 'parse-check.ps1'
        Set-Content -Path $check -Encoding ASCII -Value @'
param([string]$Path)
$tokens = $null; $errors = $null
$null = [System.Management.Automation.Language.Parser]::ParseFile($Path, [ref]$tokens, [ref]$errors)
Write-Host ("parse {0} psversion={1} errors={2}" -f (Split-Path $Path -Leaf), $PSVersionTable.PSVersion, @($errors).Count)
foreach ($e in @($errors)) { Write-Host $e.ToString() }
if (@($errors).Count -gt 0) { exit 1 }
exit 0
'@
        foreach ($f in @($inv, $bak, $dev, $res)) {
            Assert-True (@([IO.File]::ReadAllBytes($f) | Where-Object { $_ -gt 127 }).Count -eq 0) "$(Split-Path $f -Leaf) is ASCII-only"
            Assert-True ((Run-Tool $ps5 $check @($f)).Code -eq 0) "$(Split-Path $f -Leaf) parses (5.1)"
        }
    }
    if ($ps7) {
        Scenario 'T-02' 'scripts parse under PowerShell 7' {
            $check = Join-Path $work 'parse-check.ps1'
            foreach ($f in @($inv, $bak, $dev, $res)) { Assert-True ((Run-Tool $ps7 $check @($f)).Code -eq 0) "$(Split-Path $f -Leaf) parses (7)" }
        }
    }
    else { Not-Run 'T-02' 'scripts parse under PowerShell 7' 'pwsh.exe not on the runner' }

    Scenario 'I-01' 'inventory on a machine without Kindora (5.1)' {
        $fp = Fingerprint
        $r = Run-Tool $ps5 $inv
        Assert-True ($r.Code -eq 0) 'exit 0'
        Assert-True ($r.Text -match 'End of inventory') 'ran to the end'
        Assert-True ($r.Text -match 'No Kindora service is installed') 'reports that no service exists'
        Assert-True ($r.Text -notmatch 'ERROR:') 'no section failed'
        Assert-True ((Fingerprint) -eq $fp) 'nothing changed'
    }

    Write-Host ''
    Write-Host '== Install (as install-kindora-test.ps1 does: default folder ACL, LocalService, no flags) =='
    New-Item -ItemType Directory $dir | Out-Null
    Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
    sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
    Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'
    $null = Start-Agent
    Stop-Agent
    $null = Start-Agent
    Assert-True ((Get-BinPath) -eq $plain) "service binPath is flagless ($(Get-BinPath))"

    foreach ($shell in @(@('5.1', $ps5), @('7', $ps7))) {
        $label = $shell[0]; $exe = $shell[1]
        if (-not $exe) { Not-Run 'I-02/7' 'inventory, elevated, schema v1 (PowerShell 7)' 'pwsh.exe not on the runner'; continue }
        Scenario "I-02/$label" "inventory, elevated, installed, schema v1 (PowerShell $label)" {
            $fp = Fingerprint
            $r = Run-Tool $exe $inv
            Assert-True ($r.Code -eq 0) 'exit 0'
            Assert-True ($r.Text -match 'End of inventory') 'ran to the end'
            Assert-True ($r.Text -notmatch 'ERROR:') 'no section failed'
            Assert-True ($r.Text -match 'name=KindoraAgentDev state=Running start_mode=Manual account=NT AUTHORITY\\LocalService') 'service name, state and account'
            Assert-True ($r.Text -match 'dev_restriction_flag=False migrate_flag=False') 'no DEV flags'
            Assert-True ($r.Text -match ('kindora-agent\.exe bytes=\d+ .*sha256=' + (Sha $agentExe))) 'agent SHA-256 is correct'
            Assert-True ($r.Text -match 'sqlite_magic_ok=True schema_user_version=1 ') 'schema v1 read from the header'
            Assert-True ($r.Text -match 'owner_sid=S-1-5-32-544 owner_trusted=True') 'install folder owner is reported as trusted'
            Assert-True ($r.Text -match 'kind=AGENT_START .*persistent=true') 'last agent start is shown'
            Assert-True ($r.Text -match 'ping: exit=0') 'agent answers over IPC'
            Assert-True ($r.Text -match 'restriction: exit=0 .*DISABLED') 'restriction state is DISABLED'
            Assert-True ($r.Text -match 'screen-time: exit=0') 'screen time is readable'
            Assert-True ($r.Text -notmatch 'today: active=') 'usage totals are not printed by default'
            Assert-True ($r.Text -match 'monitor_count=[1-9]') 'at least one monitor'
            Assert-True ($r.Text -match 'primary=True bounds=0,0 \d+x\d+ work_area=') 'primary monitor geometry'
            Assert-True ($r.Text -match 'account_type=Administrator \(UAC\) administrators_member=True this_shell_elevated=True') 'account type'
            Assert-True ($r.Text -match 'this_session=\d+ active_console_session=\d+') 'session ids'
            Assert-True ($r.Text -notmatch [regex]::Escape($env:USERNAME)) 'account name is masked'
            Assert-True ($r.Text -notmatch [regex]::Escape($env:COMPUTERNAME)) 'computer name is masked'
            Assert-True ($r.Text -notmatch 'S-1-5-21-\d+-\d+-\d+-\d+') 'user SID is masked'
            Assert-True ((Fingerprint) -eq $fp) 'nothing changed (service, pid, files, ACL, data folder, tasks)'
        }
    }
    Scenario 'I-03' 'the agent reopens its database after an inventory (NOTE-012)' {
        Stop-Agent
        $null = Start-Agent
    }
    Not-Run 'I-04' 'inventory from an unelevated shell' 'the CI runner account is always elevated'
    Not-Run 'I-05' 'inventory with a \Kindora\ logon task and a running helper' 'not installed in this synthetic environment'

    Scenario 'B-01' 'backup without typed confirmation changes nothing' {
        $fp = Fingerprint
        $r = Run-Tool $ps5 $bak
        Assert-True ($r.Code -ne 0) 'not confirmed -> non-zero exit'
        Assert-True ((Fingerprint) -eq $fp) 'nothing changed'
    }
    $script:b1 = $null
    Scenario 'B-02' 'backup with the service running (schema v1, clean stop)' {
        $starts = @(Get-Events 'AGENT_START').Count
        $script:b1 = New-Backup
        Assert-True ((Get-Service $svc).Status -eq 'Running') 'service runs again'
        Assert-True (@(Get-Events 'AGENT_START').Count -eq $starts + 1) 'service was restarted exactly once'
        Assert-True (@(Get-Events 'AGENT_START')[-1] -match 'persistent=true') 'store is persistent after the backup'
        $i = Inspect (Join-Path $script:b1 'data\kindora.db')
        Write-Host "  backup: $i"
        Assert-True ($i -match 'user_version=1 integrity=ok') 'backup is an intact schema v1 database'
        Assert-True ((Field $i 'agent_starts') -eq "$starts" -and (Field $i 'agent_stops') -eq "$starts") 'backup holds every start/stop recorded before it'
        $sddl = (Get-Acl $script:b1).Sddl
        Assert-True ($sddl -match '^O:BA' -and $sddl -notmatch ';;;(BU|AU|WD|IU)\)') "backup folder is administrators-only ($sddl)"
        Assert-True ((Get-Content (Join-Path $script:b1 'MANIFEST.txt') | Out-String) -match 'program\\kindora-agent\.exe') 'program files are in the manifest'
        Assert-True (Test-Path (Join-Path $script:b1 'service-qc.txt')) 'service configuration saved'
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $script:b1)).Code -eq 0) '-Verify passes (5.1)'
        if ($ps7) { Assert-True ((Run-Tool $ps7 $bak @('-Verify', $script:b1)).Code -eq 0) '-Verify passes (7)' }
    }
    Scenario 'B-03' 'backup with the service stopped equals the live content' {
        Stop-Agent
        $live = Inspect $db
        $b = New-Backup
        Assert-True ((Get-Service $svc).Status -eq 'Stopped') 'a stopped service stays stopped'
        $i = Inspect (Join-Path $b 'data\kindora.db')
        Assert-True ((Field $i 'content_hash') -eq (Field $live 'content_hash')) 'content hash of the backup equals the live database'
        Assert-True ((Sha (Join-Path $b 'data\kindora.db')) -eq (Sha $db)) 'file hash equals the live file'
        $null = Start-Agent
    }
    $script:tampered = Join-Path $work 'tampered'
    Scenario 'B-04' 'a damaged or incomplete backup fails verification' {
        Copy-Item $script:b1 $script:tampered -Recurse
        $f = Join-Path $script:tampered 'data\kindora.db'
        $bytes = [IO.File]::ReadAllBytes($f)
        $bytes[$bytes.Length - 1] = $bytes[$bytes.Length - 1] -bxor 0xFF
        [IO.File]::WriteAllBytes($f, $bytes)
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $script:tampered)).Code -eq 1) 'one changed byte -> verification fails'
        $missing = Join-Path $work 'missing'
        Copy-Item $script:b1 $missing -Recurse
        Remove-Item (Join-Path $missing 'program\kindora-agent.exe')
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $missing)).Code -eq 1) 'a missing file -> verification fails'
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $work)).Code -eq 1) 'a folder without MANIFEST.txt -> verification fails'
    }
    $script:walBackup = $null
    Scenario 'B-05' 'backup of a database with leftover -wal/-shm (agent killed)' {
        Start-Sleep -Seconds 20   # at least one flush into the WAL
        Kill-Agent
        Assert-True (Test-Path "$db-wal") "-wal is left behind ($((Get-Item "$db-wal").Length) bytes)"
        $live = Inspect $db
        $before = @((Sha $db), (Sha "$db-wal"))
        $script:walBackup = New-Backup
        Assert-True ((Get-Service $svc).Status -eq 'Stopped') 'a stopped service stays stopped'
        Assert-True (Test-Path (Join-Path $script:walBackup 'data\kindora.db-wal')) '-wal is part of the backup'
        Assert-True ((Get-Content (Join-Path $script:walBackup 'MANIFEST.txt') | Out-String) -match 'data\\kindora\.db-wal') '-wal is in the manifest'
        Assert-True ((Sha $db) -eq $before[0] -and (Sha "$db-wal") -eq $before[1]) 'live files are unchanged'
        $i = Inspect (Join-Path $script:walBackup 'data\kindora.db')
        Write-Host "  backup: $i"
        Assert-True ($i -match 'user_version=1 integrity=ok') 'backup (with its WAL) is an intact schema v1 database'
        Assert-True ((Field $i 'content_hash') -eq (Field $live 'content_hash')) 'content hash equals the live database'
        Assert-True ((Field $i 'agent_starts') -ne (Field $i 'agent_stops')) 'the unclean end is visible (a start without a stop)'
        $null = Start-Agent
    }

    Scenario 'D-01' 'dev-mode -Status is read-only (5.1 and 7)' {
        $fp = Fingerprint
        Assert-True ((Run-Tool $ps5 $dev @('-Status')).Code -eq 0) '-Status exits 0 (5.1)'
        if ($ps7) { Assert-True ((Run-Tool $ps7 $dev @('-Status')).Code -eq 0) '-Status exits 0 (7)' }
        Assert-True ((Fingerprint) -eq $fp) 'nothing changed'
    }
    Scenario 'D-02' 'dev-mode -Enable refuses every unsafe precondition' {
        $bin = Get-BinPath; $id = Get-AgentPid; $ev = Count-Feature
        $fresh = New-Backup
        $id = Get-AgentPid
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes')) 'no backup' $bin $id $ev
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $script:tampered)) 'damaged backup' $bin $id $ev
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes', '-BackupDir', $fresh)) 'schema v1 without -AllowMigration' $bin $id $ev
        $old = Join-Path $work 'old'
        Copy-Item $fresh $old -Recurse
        $m = Join-Path $old 'MANIFEST.txt'
        (Get-Content $m) -replace '^created_utc=.*$', 'created_utc=20200101-000000' | Set-Content $m -Encoding ASCII
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $old)) 'backup older than 24 h' $bin $id $ev
        Write-Control '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"release","request_id":1}'
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $fresh)) 'DEV control file present' $bin $id $ev
        Remove-Item $control
        $out = & icacls.exe $dir /grant '*S-1-5-32-545:(OI)(CI)(M)' /Q 2>&1
        Assert-True ($LASTEXITCODE -eq 0) "icacls grant Users modify ($out)"
        Assert-Refused (Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $fresh)) 'install folder writable by Users' $bin $id $ev
        $out = & icacls.exe $dir /remove:g '*S-1-5-32-545' /Q 2>&1
        $out = & icacls.exe $dir /grant '*S-1-5-32-545:(OI)(CI)(RX)' /Q 2>&1
        Assert-True ($LASTEXITCODE -eq 0) "icacls restore Users read ($out)"
        $r = Run-Tool $ps5 $dev @('-Enable', '-AllowMigration', '-BackupDir', $fresh)
        Assert-True ($r.Code -ne 0 -and (Get-BinPath) -eq $bin -and (Get-AgentPid) -eq $id) 'no typed confirmation -> nothing changed'
    }
    Scenario 'D-03' 'a migration that cannot run leaves the database v1 and removes the flags' {
        Start-Sleep -Seconds 16
        Kill-Agent                      # -wal/-shm stay, so the agent can still open the store
        $out = & icacls.exe $dataDir /deny '*S-1-5-19:(WD)' /Q 2>&1    # LocalService cannot create files here
        Assert-True ($LASTEXITCODE -eq 0) "icacls deny create-file for LocalService ($out)"
        $fresh = New-Backup
        $bakBefore = @(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count
        $lines = (Get-AgentLog).Count
        $r = Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $fresh)
        $new = @(Get-AgentLog | Select-Object -Skip $lines)
        $new | Where-Object { $_ -match 'kind=(DB_|RESTRICTION_)' } | ForEach-Object { Write-Host "  agent: $_" }
        Assert-True ($r.Code -eq 1) 'enable reports failure (exit 1)'
        Assert-True (@($new | Where-Object { $_ -match 'kind=DB_MIGRATED ' }).Count -eq 0) 'no migration happened'
        Assert-True (@($new | Where-Object { $_ -match 'kind=(DB_BACKUP_FAILED|RESTRICTION_DISABLED) ' }).Count -ge 1) 'the agent recorded why (backup failed / feature disabled)'
        Assert-True (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -eq 0) 'the feature never came up'
        Assert-True ((Get-BinPath) -eq $plain) 'the flags were removed again'
        Stop-Agent
        $out = & icacls.exe $dataDir /remove:d '*S-1-5-19' /Q 2>&1
        Assert-True ($LASTEXITCODE -eq 0) "icacls remove the deny entry ($out)"
        Assert-True (@(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count -eq $bakBefore) 'no partial backup file is left'
        $i = Inspect $db
        Write-Host "  live: $i"
        Assert-True ($i -match 'user_version=1 integrity=ok') 'database is still an intact schema v1 database'
        $null = Start-Agent
    }
    $script:preMigration = $null
    Scenario 'D-04' 'dev-mode -Enable with a verified backup migrates v1 -> v2 once' {
        $script:preMigration = New-Backup
        $pre = Inspect (Join-Path $script:preMigration 'data\kindora.db')
        $lines = (Get-AgentLog).Count
        $r = Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $script:preMigration)
        Assert-True ($r.Code -eq 0) 'enable exits 0'
        $new = @(Get-AgentLog | Select-Object -Skip $lines)
        $created = @($new | Where-Object { $_ -match 'kind=DB_BACKUP_CREATED ' })
        Assert-True ($created.Count -eq 1) 'the agent took exactly one verified backup'
        Assert-True (@($new | Where-Object { $_ -match 'kind=DB_MIGRATED .*from=1 to=2' }).Count -eq 1) 'exactly one migration v1 -> v2'
        Assert-True (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -eq 2) 'feature came up with and then without the migrate flag'
        Assert-True (@($new | Where-Object { $_ -match 'kind=RESTRICTION_APPLIED ' }).Count -eq 0) 'no restriction was applied'
        Assert-True ((Get-BinPath) -eq ($plain + ' --dev-restriction')) "binPath has --dev-restriction only ($(Get-BinPath))"
        Assert-True (-not (Test-Path $control)) 'no DEV control file was written'
        Assert-True ($created[0] -match 'file=(\S+) content_hash=([0-9a-f]+)') 'backup event names file and content hash'
        $agentBak = Join-Path $dataDir $Matches[1]; $agentHash = $Matches[2]
        $bi = Inspect $agentBak
        Write-Host "  agent backup: $bi"
        Assert-True ($bi -match 'user_version=1 integrity=ok' -and (Field $bi 'content_hash') -eq $agentHash) 'agent backup is intact v1 and matches its recorded hash'
        Assert-True ([int](Field $bi 'agent_starts') -ge [int](Field $pre 'agent_starts')) 'agent backup holds everything the cold backup holds'
        Stop-Agent
        $i = Inspect $db
        Write-Host "  live: $i"
        Assert-True ($i -match 'user_version=2 integrity=ok') 'live database is an intact schema v2 database'
        # +3: the restart at the end of the cold backup and the two starts of the enable.
        Assert-True ([int](Field $i 'agent_starts') -eq [int](Field $pre 'agent_starts') + 3) 'every earlier start is still there after the migration (+3 later starts)'
        Assert-True ([int](Field $i 'agent_starts') -eq [int](Field $bi 'agent_starts') + 2) 'the migrated database continues the agent backup (+2 starts)'
        Assert-True ($i -match 'last_request_id=0 restricted=false') 'no request was processed, not restricted'
        $null = Start-Agent
        $inv2 = Run-Tool $ps5 $inv
        Assert-True ($inv2.Text -match 'schema_user_version=2 ') 'inventory reads schema v2'
        Assert-True ($inv2.Text -match 'dev_restriction_flag=True migrate_flag=False') 'inventory shows the DEV flag without the migrate flag'
        Assert-True ($inv2.Text -match 'restriction: exit=0 .*FREE') 'restriction state is FREE'
    }
    Scenario 'D-05' 'dev-mode -Enable on schema v2 is idempotent (no migration, no new backup)' {
        $baks = @(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count
        $fresh = New-Backup
        $lines = (Get-AgentLog).Count
        $r = Run-Tool $ps5 $dev @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $fresh)
        Assert-True ($r.Code -eq 0) 'enable exits 0'
        $new = @(Get-AgentLog | Select-Object -Skip $lines)
        Assert-True (@($new | Where-Object { $_ -match 'kind=(DB_BACKUP_CREATED|DB_MIGRATED) ' }).Count -eq 0) 'no backup and no migration on v2'
        Assert-True (@(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count -eq $baks) 'no new .bak file'
        Assert-True ((Get-BinPath) -eq ($plain + ' --dev-restriction')) 'binPath has --dev-restriction only'
    }
    Scenario 'D-06' 'dev-mode -Disable returns to the flagless service and keeps the data (G-A)' {
        $bin = Get-BinPath; $id = Get-AgentPid
        $r = Run-Tool $ps5 $dev @('-Disable')
        Assert-True ($r.Code -ne 0 -and (Get-BinPath) -eq $bin -and (Get-AgentPid) -eq $id) 'no typed confirmation -> nothing changed'
        Write-Control '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"release","request_id":1}'
        $lines = (Get-AgentLog).Count
        $r = Run-Tool $ps5 $dev @('-Disable', '-Yes')
        Assert-True ($r.Code -eq 0) 'disable exits 0'
        Assert-True ((Get-BinPath) -eq $plain) 'binPath is flagless'
        Assert-True (-not (Test-Path $control)) 'DEV control file removed'
        $new = @(Get-AgentLog | Select-Object -Skip $lines)
        Assert-True (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -eq 0) 'feature is off after the restart'
        Assert-True (@($new | Where-Object { $_ -match 'kind=AGENT_START .*persistent=true' }).Count -eq 1) 'flagless agent keeps a persistent store on schema v2'
        $inv3 = Run-Tool $ps5 $inv
        Assert-True ($inv3.Text -match 'restriction: exit=0 .*DISABLED') 'restriction state is DISABLED again'
    }

    Scenario 'R-01' 'restore refuses a damaged backup' {
        $id = Get-AgentPid
        $r = Run-Tool $ps5 $res @('-BackupDir', $script:tampered, '-Yes')
        Assert-True ($r.Code -eq 1 -and (Get-AgentPid) -eq $id) 'refused; the service was not touched'
        $r = Run-Tool $ps5 $res @('-BackupDir', $script:preMigration)
        Assert-True ($r.Code -ne 0 -and (Get-AgentPid) -eq $id) 'no typed confirmation -> nothing changed'
    }
    Scenario 'R-02' 'restore of the pre-migration backup: v2 data is kept aside, v1 content is back (G-C)' {
        Stop-Agent
        $liveV2 = Inspect $db
        $want = Inspect (Join-Path $script:preMigration 'data\kindora.db')
        $ownerBefore = (Get-Acl $db).Owner
        $r = Run-Tool $ps5 $res @('-BackupDir', $script:preMigration, '-Yes', '-NoStart')
        Assert-True ($r.Code -eq 0) 'restore exits 0'
        $aside = @(Get-ChildItem $backupRoot -Directory -Filter 'replaced-*' | Sort-Object Name)[-1].FullName
        $kept = Inspect (Join-Path $aside 'data\kindora.db')
        Assert-True ((Field $kept 'content_hash') -eq (Field $liveV2 'content_hash') -and $kept -match 'user_version=2 integrity=ok') 'the replaced v2 database is kept intact'
        $i = Inspect $db
        Write-Host "  live: $i"
        Assert-True ($i -match 'user_version=1 integrity=ok') 'live database is schema v1 again'
        Assert-True ((Field $i 'content_hash') -eq (Field $want 'content_hash')) 'live content equals the backup'
        Assert-True ((Get-Acl $db).Owner -eq $ownerBefore) "database file kept its owner ($ownerBefore)"
        Assert-True ((Get-BinPath) -eq $plain) 'binPath is flagless'
        $null = Start-Agent
        Stop-Agent
        $after = Inspect $db
        Assert-True ([int](Field $after 'agent_starts') -eq [int](Field $want 'agent_starts') + 1) 'the agent writes to the restored database (NOTE-012)'
        $null = Start-Agent
    }
    Scenario 'R-03' 'restore of a backup that has -wal/-shm; the agent opens files created by the restore' {
        $want = Inspect (Join-Path $script:walBackup 'data\kindora.db')
        $r = Run-Tool $ps5 $res @('-BackupDir', $script:walBackup, '-Yes', '-NoStart')
        Assert-True ($r.Code -eq 0) 'restore exits 0'
        Assert-True (Test-Path "$db-wal") '-wal was restored'
        $i = Inspect $db
        Assert-True ($i -match 'user_version=1 integrity=ok' -and (Field $i 'content_hash') -eq (Field $want 'content_hash')) 'live content equals the WAL backup'
        Write-Host ("  db  sddl={0}" -f (Get-Acl $db).Sddl)
        Write-Host ("  wal sddl={0}" -f (Get-Acl "$db-wal").Sddl)
        Assert-True ((Get-Acl "$db-wal").Owner -eq (Get-Acl $db).Owner) 'the restored -wal has the owner of the database file'
        $null = Start-Agent
        Stop-Agent
        $after = Inspect $db
        Assert-True ($after -match 'user_version=1 integrity=ok' -and [int](Field $after 'agent_starts') -eq [int](Field $want 'agent_starts') + 1) 'the agent recovered the WAL and writes persistently'
        $null = Start-Agent
    }
    Scenario 'R-04' 'restore with -RestoreProgram puts the backed-up program files back and starts the service' {
        $r = Run-Tool $ps5 $res @('-BackupDir', $script:b1, '-Yes', '-RestoreProgram')
        Assert-True ($r.Code -eq 0) 'restore exits 0'
        foreach ($f in Get-ChildItem (Join-Path $script:b1 'program') -File) { Assert-True ((Sha (Join-Path $dir $f.Name)) -eq (Sha $f.FullName)) "$($f.Name) equals the backup" }
        Assert-True ((Get-Service $svc).Status -eq 'Running') 'service is running'
        Assert-True (@(Get-Events 'AGENT_START')[-1] -match 'persistent=true') 'store is persistent'
    }
    Scenario 'Z-01' 'final inventory still works and nothing is restricted' {
        $r = Run-Tool $ps5 $inv @('-ShowUsageTotals')
        Assert-True ($r.Code -eq 0 -and $r.Text -notmatch 'ERROR:') 'inventory ok'
        Assert-True ($r.Text -match 'today: active=\d+s') '-ShowUsageTotals prints the totals'
        Assert-True (@(Get-Events 'RESTRICTION_APPLIED').Count -eq 0) 'no restriction was ever applied by these tools'
    }

    # ---- O-2 on a machine WITHOUT the service (the real Lenovo state) --------
    function Remove-Install {
        $s = Get-Service $svc -ErrorAction SilentlyContinue
        if ($s) {
            sc.exe delete $svc | Out-Null
            Wait-Until { $null -eq (Get-Service $svc -ErrorAction SilentlyContinue) } 20000 'service deleted'
        }
        if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    }
    function Data-State {
        return (@(Get-ChildItem $dataDir -Force | Sort-Object Name | ForEach-Object { "$($_.Name)|$($_.Length)|$($_.LastWriteTimeUtc.Ticks)|$(Sha $_.FullName)" }) -join "`n")
    }
    function Backup-Count {
        if (-not (Test-Path $backupRoot)) { return 0 }
        return @(Get-ChildItem $backupRoot -Directory).Count
    }
    function Assert-NoServiceUntouched {
        Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'no service was created'
        Assert-True (-not (Test-Path $dir)) 'no install folder was created'
        Assert-True (@(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0) 'no agent was started'
    }

    Stop-Agent
    Remove-Install
    Scenario 'N-01' 'no service installed, clean database: cold backup works and creates nothing else' {
        Assert-True (-not (Test-Path "$db-wal")) 'precondition: no -wal after the clean stop'
        $state = Data-State
        $live = Inspect $db
        $r = Run-Tool $ps5 $bak
        Assert-True ($r.Code -ne 0 -and (Data-State) -eq $state) 'no typed confirmation -> nothing changed'
        Start-Sleep -Seconds 2
        $r = Run-Tool $ps5 $bak @('-Yes')
        Assert-True ($r.Code -eq 0) 'backup exits 0'
        $b = Backup-Dir $r
        Assert-NoServiceUntouched
        Assert-True ((Data-State) -eq $state) 'live data files are byte-identical with unchanged size and time'
        $i = Inspect (Join-Path $b 'data\kindora.db')
        Write-Host "  backup: $i"
        Assert-True ($i -match 'integrity=ok' -and (Field $i 'content_hash') -eq (Field $live 'content_hash')) 'backup is intact and equals the live content'
        Assert-True ((Field $i 'user_version') -eq (Field $live 'user_version')) 'same schema version'
        $m = (Get-Content (Join-Path $b 'MANIFEST.txt') | Out-String)
        Assert-True ($m -match 'service_installed=False' -and $m -match 'service_was_running=False') 'manifest records that no service was installed'
        Assert-True (-not (Test-Path (Join-Path $b 'service-qc.txt'))) 'no service configuration file is invented'
        $sddl = (Get-Acl $b).Sddl
        Assert-True ($sddl -match '^O:BA.*D:P(AI)?\(A;OICI;FA;;;SY\)\(A;OICI;FA;;;BA\)$') "backup folder: SYSTEM and Administrators only ($sddl)"
        Assert-True ((Get-Acl (Join-Path $b 'data\kindora.db')).Sddl -notmatch ';;;(BU|AU|WD|IU|LS)\)') 'the copied database is not readable by Users or LocalService'
        $state2 = Data-State
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $b)).Code -eq 0) '-Verify passes (5.1)'
        if ($ps7) { Assert-True ((Run-Tool $ps7 $bak @('-Verify', $b)).Code -eq 0) '-Verify passes (7)' }
        Assert-True ((Data-State) -eq $state2 -and (Backup-Count) -ge 1) '-Verify changed nothing'
        Assert-NoServiceUntouched
    }
    Scenario 'N-02' 'no service installed: refuse while another handle has the database open' {
        $state = Data-State; $count = Backup-Count
        $hold = New-Object IO.FileStream($db, [IO.FileMode]::Open, [IO.FileAccess]::Read, ([IO.FileShare]'ReadWrite, Delete'))
        try {
            Start-Sleep -Seconds 2
            $r = Run-Tool $ps5 $bak @('-Yes')
        }
        finally { $hold.Close() }
        Assert-True ($r.Code -eq 1) 'refused (exit 1)'
        Assert-True ((Backup-Count) -eq $count) 'no backup folder is left behind'
        Assert-True ((Data-State) -eq $state) 'live data unchanged'
        Assert-NoServiceUntouched
    }
    Scenario 'N-03' 'no service installed: refuse while a Kindora process is running' {
        $state = Data-State; $count = Backup-Count
        $fake = Join-Path $work 'kindora-agent.exe'
        Copy-Item (Join-Path $env:SystemRoot 'System32\cmd.exe') $fake
        $p = Start-Process -FilePath $fake -ArgumentList '/c', 'ping -n 60 127.0.0.1 > nul' -PassThru -WindowStyle Hidden
        try {
            Start-Sleep -Seconds 2
            Assert-True (-not $p.HasExited) 'a process named kindora-agent.exe is running'
            $r = Run-Tool $ps5 $bak @('-Yes')
        }
        finally { & taskkill.exe /F /T /PID $p.Id 2>&1 | Out-Null }
        Assert-True ($r.Code -eq 1 -and $r.Text -match 'Kindora sureci calisiyor') 'refused (exit 1) and says why'
        Assert-True ((Backup-Count) -eq $count) 'no backup folder is left behind'
        Assert-True ((Data-State) -eq $state) 'live data unchanged'
        Wait-Until { @(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0 } 10000 'fake process gone'
    }
    Scenario 'N-04' 'no service installed, leftover -wal/-shm: all files are kept together' {
        # Produce the leftover files with the real agent, then remove the service again.
        New-Item -ItemType Directory $dir | Out-Null
        Copy-Item (Join-Path $BinDir 'kindora-agent.exe'), (Join-Path $BinDir 'kindora-helper.exe') $dir
        sc.exe --% create KindoraAgentDev binPath= "\"C:\Program Files\KindoraDev\kindora-agent.exe\" service" start= demand obj= "NT AUTHORITY\LocalService" DisplayName= "Kindora Agent (DEV TEST)"
        Assert-True ($LASTEXITCODE -eq 0) 'sc.exe create'
        $null = Start-Agent
        Start-Sleep -Seconds 20
        Kill-Agent
        Remove-Install
        Assert-True (Test-Path "$db-wal") "precondition: -wal is left behind ($((Get-Item "$db-wal").Length) bytes)"
        $state = Data-State
        $live = Inspect $db
        Start-Sleep -Seconds 2
        $r = Run-Tool $ps5 $bak @('-Yes')
        Assert-True ($r.Code -eq 0) 'backup exits 0'
        $b = Backup-Dir $r
        Assert-NoServiceUntouched
        Assert-True ((Data-State) -eq $state) 'live database, -wal and -shm are unchanged'
        foreach ($f in Get-ChildItem $dataDir -Force -File | Where-Object { $_.Name -match '^kindora\.db(-wal|-shm)?$' }) {
            Assert-True ((Sha (Join-Path $b "data\$($f.Name)")) -eq (Sha $f.FullName)) "$($f.Name) is in the backup, byte-identical"
        }
        $i = Inspect (Join-Path $b 'data\kindora.db')
        Write-Host "  backup: $i"
        Assert-True ($i -match 'integrity=ok' -and (Field $i 'content_hash') -eq (Field $live 'content_hash')) 'backup with its WAL is intact and equals the live content'
        Assert-True ((Run-Tool $ps5 $bak @('-Verify', $b)).Code -eq 0) '-Verify passes'
    }
    Scenario 'N-05' 'no service installed: the inventory still reports the database (read-only)' {
        $state = Data-State
        $r = Run-Tool $ps5 $inv
        Assert-True ($r.Code -eq 0 -and $r.Text -notmatch 'ERROR:') 'inventory ok'
        Assert-True ($r.Text -match 'No Kindora service is installed' -and $r.Text -match 'sqlite_magic_ok=True schema_user_version=\d ') 'no service, database header read'
        Assert-True ((Data-State) -eq $state) 'live data unchanged'
    }
}
finally {
    $ErrorActionPreference = 'Continue'
    Write-Host ''
    Write-Host '== agent log (database / restriction, last 40) =='
    Get-AgentLog | Where-Object { $_ -match 'kind=(AGENT_ST|DB_|RESTRICTION_)' } | Select-Object -Last 40 | ForEach-Object { Write-Host $_ }
    if (Test-Path $dataDir) { & icacls.exe $dataDir /remove:d '*S-1-5-19' /Q 2>&1 | Out-Null }
    $s = Get-Service $svc -ErrorAction SilentlyContinue
    if ($s) {
        if ($s.Status -ne 'Stopped') { sc.exe stop $svc | Out-Null; Start-Sleep -Seconds 3 }
        sc.exe delete $svc | Out-Null
    }
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir -ErrorAction SilentlyContinue }
    if ($createdData -and (Test-Path $dataDir)) { Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue }
    if (Test-Path $agentLog) { Remove-Item -Force $agentLog -ErrorAction SilentlyContinue }
    if (Test-Path $backupRoot) { Remove-Item -Recurse -Force $backupRoot -ErrorAction SilentlyContinue }
    if (Test-Path $work) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue }
    Write-Host ''
    Write-Host '== RESULTS (synthetic Windows CI; not the Lenovo) =='
    $script:results | ForEach-Object { Write-Host $_ }
}
if ($script:failed) { exit 1 }
exit 0
