# Kindora P1E.6B.2 - the Windows test PACKAGE, exercised the way the README
# of the package describes an update on a machine that already holds SQLite
# schema v2 data and a DEV-enabled service (the reported Lenovo state):
#
#   U-01  install from the package, v1 -> v2 through the documented DEV
#         activation, one processed request (the data that must survive)
#   U-02  DEV off (G-A), cold backup, install-kindora-test.ps1 AGAIN (update):
#         no migration, no agent backup, data intact, flagless service
#   U-03  DEV on again with the fresh backup and WITHOUT -AllowMigration
#   U-04  default helper flags: one normal window, multi-monitor mode is OFF
#   U-05  --dev-surface-all-monitors: one window per real monitor work area,
#         released on DEV release
#   U-06  rollback: DEV off (G-A), then restore of the cold backup with the
#         program files (G-C); the replaced data is kept aside
#
# Synthetic data on a GitHub runner with ONE virtual display. This is NOT the
# Lenovo acceptance and proves nothing about that device or about a second
# physical monitor. The script removes only what it created.
# Runs under Windows PowerShell 5.1. Kept ASCII-only.
param(
    [Parameter(Mandatory = $true)][string]$PackageDir,
    [Parameter(Mandatory = $true)][string]$Fixture
)
$BinDir = $PackageDir
$WorkName = 'p1e6b2-package'
. (Join-Path $PSScriptRoot 'p1e6b0a-common.ps1')
$PackageDir = $BinDir
$backupRoot = 'C:\KindoraDevBackup'
$ps5 = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
$plain = '"' + $agentExe + '" service'
$results = New-Object System.Collections.Generic.List[string]

function Run-Pkg([string]$name, [string[]]$list = @()) {
    $old = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $out = (& $ps5 -NoProfile -NonInteractive -ExecutionPolicy Bypass -File (Join-Path $PackageDir $name) @list 2>&1 | ForEach-Object { "$_" } | Out-String)
        $code = $LASTEXITCODE
    }
    finally { $ErrorActionPreference = $old }
    Write-Host $out
    return @{ Code = $code; Text = $out }
}
function Field([string]$text, [string]$name) {
    if ($text -match ("(^| )" + $name + "=(\S+)")) { return $Matches[2] }
    throw "field $name not in: $text"
}
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
function Get-BinPath { return (Get-CimInstance Win32_Service -Filter "Name='$svc'").PathName }
function Feature-Events { return @(Get-AgentLog | Where-Object { $_ -match 'kind=(DB_BACKUP|DB_MIGRAT)' }).Count }
function Wait-Persistent([int]$startsBefore) {
    $null = Wait-Until { (Get-Service $svc).Status -eq 'Running' } 20000 'service Running' 250
    $null = Wait-Until { @(Get-Events 'AGENT_START').Count -gt $startsBefore } 20000 'AGENT_START event' 250
    $last = @(Get-Events 'AGENT_START')[-1]
    Assert-True ($last -match 'persistent=true') "agent store is persistent ($last)"
}
function Live-Inspect {
    Stop-Agent
    $null = Wait-Until { @(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0 } 10000 'agent process gone' 250
    $i = Inspect $db
    $n = @(Get-Events 'AGENT_START').Count
    sc.exe start $svc | Out-Null
    Wait-Persistent $n
    return $i
}
function New-Backup {
    Start-Sleep -Seconds 2   # backup folders are named by the second
    $r = Run-Pkg 'backup-kindora-lenovo.ps1' @('-Yes')
    Assert-True ($r.Code -eq 0) 'cold backup exits 0'
    if ($r.Text -match 'backup_dir=(\S+)') { return $Matches[1] }
    throw 'backup_dir not reported'
}
function Step([string]$id, [string]$name) {
    $results.Add("PASS     $id  $name")
    Write-Host "== PASS $id $name =="
}

try {
    Start-SafetyNet 25
    $session = (Get-Process -Id $PID).SessionId
    Assert-True ($session -ne 0) 'runner is in an interactive session'
    New-Item -ItemType Directory $work -Force | Out-Null
    $script:createdData = -not (Test-Path $dataDir)
    Assert-True (-not (Test-Path $dir)) 'install directory does not exist yet'
    Assert-True ($null -eq (Get-Service $svc -ErrorAction SilentlyContinue)) 'service does not exist yet'
    Assert-True (-not (Test-Path $backupRoot)) 'backup root does not exist yet'
    $pkgAgent = Sha (Join-Path $PackageDir 'kindora-agent.exe')
    $pkgHelper = Sha (Join-Path $PackageDir 'kindora-helper.exe')

    Write-Host ''
    Write-Host '== U-01 first install from the package, then the state reported from the Lenovo: schema v2, DEV on, one processed request =='
    $r = Run-Pkg 'install-kindora-test.ps1' @()
    Assert-True ($r.Code -eq 0) 'install exits 0'
    Wait-Persistent 0
    Assert-True ((Get-BinPath) -eq $plain) "install leaves a flagless service ($(Get-BinPath))"
    Assert-True (@(Get-ScheduledTask -TaskPath '\Kindora\' -ErrorAction SilentlyContinue).Count -eq 0) 'no logon task without -EnableHelperAutostart'
    $first = New-Backup
    $r = Run-Pkg 'dev-mode-kindora-lenovo.ps1' @('-Enable', '-Yes', '-AllowMigration', '-BackupDir', $first)
    Assert-True ($r.Code -eq 0) 'dev-mode -Enable (with migration) exits 0'
    Assert-True (@(Get-AgentLog | Where-Object { $_ -match 'kind=DB_MIGRATED .*from=1 to=2' }).Count -eq 1) 'exactly one migration v1 -> v2'
    Assert-True ((Get-BinPath) -eq ($plain + ' --dev-restriction')) 'binPath has --dev-restriction only'
    $marker = 7001
    Write-Control (Apply-Json $marker 600)
    $null = Wait-Event 'RESTRICTION_APPLIED' "request_id=$marker " 20000
    Write-Control (Release-Json ($marker + 1))
    $null = Wait-Event 'RESTRICTION_RELEASED' 'reason=dev_release' 20000
    $marker = $marker + 1
    $before = Live-Inspect
    Write-Host "  before the update: $before"
    Assert-True ($before -match 'user_version=2 integrity=ok') 'schema v2, intact'
    Assert-True ((Field $before 'last_request_id') -eq "$marker") "the processed request is stored (last_request_id=$marker)"
    Step 'U-01' 'package install, v1 -> v2, one processed request'

    Write-Host ''
    Write-Host '== U-02 update as the README says: DEV off, cold backup, install again =='
    $r = Run-Pkg 'dev-mode-kindora-lenovo.ps1' @('-Disable', '-Yes')
    Assert-True ($r.Code -eq 0) 'dev-mode -Disable exits 0'
    Assert-True ((Get-BinPath) -eq $plain) 'flagless before the update'
    $preUpdate = New-Backup
    $events = Feature-Events
    $baks = @(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count
    $starts = @(Get-Events 'AGENT_START').Count
    $r = Run-Pkg 'install-kindora-test.ps1' @()
    Assert-True ($r.Code -eq 0) 'install (update) exits 0'
    Wait-Persistent $starts
    Assert-True ((Get-BinPath) -eq $plain) 'the update leaves a flagless service'
    Assert-True ((Sha $agentExe) -eq $pkgAgent -and (Sha $helper) -eq $pkgHelper) 'installed EXE files equal the package (SHA-256)'
    Assert-True ((Feature-Events) -eq $events) 'the update caused no migration and no agent backup'
    Assert-True (@(Get-ChildItem $dataDir -Filter '*.bak' -Force).Count -eq $baks) 'no new .bak file'
    $after = Live-Inspect
    Write-Host "  after the update:  $after"
    Assert-True ($after -match 'user_version=2 integrity=ok') 'still an intact schema v2 database'
    Assert-True ((Field $after 'last_request_id') -eq "$marker") 'the stored request survived the update'
    Assert-True ([int](Field $after 'agent_starts') -gt [int](Field $before 'agent_starts')) 'earlier agent starts are still there and new ones were added'
    $bi = Inspect (Join-Path $preUpdate 'data\kindora.db')
    Assert-True ($bi -match 'user_version=2 integrity=ok' -and (Field $bi 'last_request_id') -eq "$marker") 'the cold backup taken before the update holds the same v2 data'
    Step 'U-02' 'update keeps the schema v2 data; no migration'

    Write-Host ''
    Write-Host '== U-03 DEV on again, without -AllowMigration =='
    $fresh = New-Backup
    $events = Feature-Events
    $r = Run-Pkg 'dev-mode-kindora-lenovo.ps1' @('-Enable', '-Yes', '-BackupDir', $fresh)
    Assert-True ($r.Code -eq 0) 'dev-mode -Enable exits 0 on schema v2 without -AllowMigration'
    Assert-True ((Get-BinPath) -eq ($plain + ' --dev-restriction')) 'binPath has --dev-restriction only'
    Assert-True ((Feature-Events) -eq $events) 'no migration and no agent backup'
    Assert-True ((Get-RestrictionState) -eq 'FREE') 'restriction state is FREE (nothing applied)'
    $script:starts = @(Get-Events 'AGENT_START').Count
    Step 'U-03' 'DEV feature on with a fresh backup, no migration'

    $wa = [KdSurface]::WorkArea()
    Write-Host ''
    Write-Host "== U-04 default helper flags: the multi-monitor mode is OFF (primary work area: $wa) =="
    $script:surfaceExtraArgs = @()
    Start-SurfaceHelper 'default'
    $null = Open-Surface ($marker + 10) 600
    $rects = [KdSurface]::AllRects($windowClass)
    Write-Host "  windows: $rects"
    Assert-True (@($rects -split ';').Count -eq 1) 'exactly one window'
    Assert-True ($rects -ne $wa) 'the window does not cover the work area (normal size)'
    Assert-True (@(Get-Surface 'surface_started' 'windows=normal').Count -ge 1) 'surface process reports windows=normal'
    Write-Control (Release-Json ($marker + 11))
    $null = Wait-Window $false 12000 'window removed on DEV release'
    Stop-Process -Id $script:hp.Id -Force
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 10000 'surface process gone with its helper'
    Step 'U-04' 'default: one normal window, released'

    Write-Host ''
    Write-Host '== U-05 --dev-surface-all-monitors with the real monitors of the runner =='
    $script:surfaceExtraArgs = @('--dev-surface-all-monitors')
    Start-SurfaceHelper 'allmon'
    $null = Open-Surface ($marker + 20) 600
    $null = Wait-Until { [KdSurface]::AllRects($windowClass) -eq $wa } 8000 'one window equal to the work area of the only monitor'
    Write-Host "  windows: $([KdSurface]::AllRects($windowClass))"
    Assert-True (@(Get-Surface 'surface_started' 'windows=all_monitors').Count -ge 1) 'surface process reports windows=all_monitors'
    Assert-True (@(Get-Surface 'surface_shown' 'source=windows ').Count -ge 1) 'the monitor list came from Windows, not from a file'
    Assert-True ([KdSurface]::ForegroundPid() -ne (Get-SurfacePid)) 'the window did not take the focus'
    Write-Control (Release-Json ($marker + 21))
    $null = Wait-Window $false 12000 'every window removed on DEV release'
    Stop-Process -Id $script:hp.Id -Force
    $null = Wait-Until { @(Get-SurfaceProcs).Count -eq 0 } 10000 'surface process gone with its helper'
    Step 'U-05' 'all-monitors mode on the real (single) monitor, released'

    Write-Host ''
    Write-Host '== U-06 rollback: DEV off (G-A), then restore of the pre-update backup with program files (G-C) =='
    $r = Run-Pkg 'dev-mode-kindora-lenovo.ps1' @('-Disable', '-Yes')
    Assert-True ($r.Code -eq 0) 'dev-mode -Disable exits 0'
    Assert-True ((Get-BinPath) -eq $plain -and -not (Test-Path $control)) 'flagless service, DEV control file removed'
    # Inspected with the agent stopped and NOT restarted: a start writes to the
    # database, and the copy kept aside must equal what was live at the restore.
    Stop-Agent
    $null = Wait-Until { @(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -eq 0 } 10000 'agent process gone' 250
    $live = Inspect $db
    Write-Host "  live before the restore: $live"
    Assert-True ((Field $live 'last_request_id') -eq "$($marker + 21)") 'the live database holds the requests of the test'
    $r = Run-Pkg 'restore-kindora-lenovo.ps1' @('-BackupDir', $preUpdate, '-RestoreProgram', '-Yes')
    Assert-True ($r.Code -eq 0) 'restore exits 0'
    $aside = @(Get-ChildItem $backupRoot -Directory -Filter 'replaced-*' | Sort-Object Name)[-1].FullName
    $kept = Inspect (Join-Path $aside 'data\kindora.db')
    Assert-True ($kept -match 'user_version=2 integrity=ok' -and (Field $kept 'content_hash') -eq (Field $live 'content_hash')) 'the replaced database is kept aside, intact'
    Assert-True ((Get-Service $svc).Status -eq 'Running') 'the restore started the service'
    $back = Live-Inspect
    Write-Host "  after the restore: $back"
    Assert-True ($back -match 'user_version=2 integrity=ok' -and (Field $back 'last_request_id') -eq "$marker") 'live data equals the pre-update backup (schema v2, stored request)'
    Assert-True ((Sha $agentExe) -eq $pkgAgent) 'program files are back from the backup'
    Step 'U-06' 'rollback G-A and G-C'

    $script:failed = $false
}
catch {
    Write-Host "FAIL: $($_.Exception.Message)"
    Write-Host $_.ScriptStackTrace
    Show-Logs
}
finally {
    Stop-SafetyNet
    Remove-Kindora { if (Test-Path $backupRoot) { Remove-Item -Recurse -Force $backupRoot -ErrorAction SilentlyContinue } }
    Write-Host ''
    Write-Host '== RESULTS (synthetic Windows CI, one virtual display; not the Lenovo) =='
    $results | ForEach-Object { Write-Host $_ }
    Write-Host 'NOT RUN  second physical monitor, real 125 % scale, update over binaries of an OLDER build, the Lenovo'
}
if ($script:failed -or -not $script:clean) { exit 1 }
exit 0
