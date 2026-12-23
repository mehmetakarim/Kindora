# Kindora P1.E.6B.1 - Lenovo acceptance: switch the DEV restriction feature of
# the agent service on or off (plan: O-4 and rollback G-A).
#
#   -Status    read-only: service flags, schema version (file header), DEV file.
#   -Enable    -BackupDir <verified cold backup> [-AllowMigration]
#              Refuses unless ALL of these hold: the backup verifies against its
#              MANIFEST.txt and is younger than 24 h; the installed agent knows
#              --dev-restriction; the install folder passes the owner/ACL
#              pre-check (P1.E.4); the schema is v2, or v1 with -AllowMigration.
#              Then: service binPath gets --dev-restriction (plus, ONLY for a v1
#              database, --dev-restriction-migrate for one start), the result is
#              read from the agent log, and the migrate flag is removed again.
#              If the feature does not come up, the flags are removed again.
#   -Disable   removes the DEV control file, removes the flags, restarts the
#              service, stops a helper started with --dev-restriction-surface
#              and restarts the logon task(s) when present. Data is not touched.
#
# This script never applies a restriction: it never writes the DEV control
# file. It never opens the database with SQLite (NOTE-012) and deletes no data.
# A v1 -> v2 migration cannot be undone except by restoring a backup.
# Administrator PowerShell; it does not elevate itself. -Yes: CI only.
# Exit codes: 0 ok, 1 failed/refused, 2 not confirmed.
# Kept ASCII-only: Windows PowerShell 5.1 reads BOM-less scripts as ANSI.

param(
    [switch]$Status,
    [switch]$Enable,
    [switch]$Disable,
    [string]$BackupDir = '',
    [switch]$AllowMigration,
    [switch]$Yes
)

$ErrorActionPreference = 'Stop'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$agentExe = Join-Path $dir 'kindora-agent.exe'
$control = Join-Path $dir 'kindora-dev-restriction.json'
$taskPath = '\Kindora\'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$db = Join-Path $dataDir 'kindora.db'
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$plain = '"' + $agentExe + '" service'

function Say([string]$m) { Write-Host "[kindora-dev] $m" }
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
function Get-Lines {
    if (Test-Path -LiteralPath $agentLog) { return @(Get-Content -LiteralPath $agentLog) }
    return @()
}
function Wait-Service([string]$state, [int]$ms) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ((Get-Service $svc).Status -eq $state) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}
function Stop-Agent {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        if (-not (Wait-Service 'Stopped' 30000)) { throw "servis durmadi: $svc" }
    }
}
function Get-BinPath { return (Get-CimInstance Win32_Service -Filter "Name='$svc'").PathName }
# WMI instead of "sc.exe config": no quoting differences between PowerShell
# 5.1 and 7.
function Set-BinPath([string]$value) {
    $s = Get-CimInstance Win32_Service -Filter "Name='$svc'"
    $r = Invoke-CimMethod -InputObject $s -MethodName Change -Arguments @{ PathName = $value }
    if ($r.ReturnValue -ne 0) { throw "servis yapilandirilamadi (kod $($r.ReturnValue))" }
    if ((Get-BinPath) -ne $value) { throw "binPath uygulanmadi: $(Get-BinPath)" }
}
# Starts the service and returns the agent log lines written by this start.
# $until: regex of the line that ends the wait (besides the timeout).
function Start-Agent([string]$until, [int]$ms) {
    $before = (Get-Lines).Count
    sc.exe start $svc | Out-Null
    if (-not (Wait-Service 'Running' 20000)) { throw "servis baslamadi: $svc" }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $new = @()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        $all = Get-Lines
        if ($all.Count -gt $before) { $new = @($all[$before..($all.Count - 1)]) } else { $new = @() }
        if (@($new | Where-Object { $_ -match $until }).Count -gt 0) { break }
        Start-Sleep -Milliseconds 500
    }
    return , $new
}
function Read-SchemaHeader {
    if (-not (Test-Path -LiteralPath $db)) { return -1 }
    $fs = New-Object IO.FileStream($db, [IO.FileMode]::Open, [IO.FileAccess]::Read, ([IO.FileShare]'ReadWrite, Delete'))
    try { $buf = New-Object byte[] 100; $n = $fs.Read($buf, 0, 100) } finally { $fs.Close() }
    if ($n -ne 100 -or [Text.Encoding]::ASCII.GetString($buf, 0, 15) -ne 'SQLite format 3') { return -1 }
    return ([int]$buf[60] -shl 24) -bor ([int]$buf[61] -shl 16) -bor ([int]$buf[62] -shl 8) -bor [int]$buf[63]
}
# Same re-hash as backup-kindora-lenovo.ps1 -Verify.
function Test-Backup([string]$folder) {
    $manifest = Join-Path $folder 'MANIFEST.txt'
    if (-not (Test-Path -LiteralPath $manifest)) { Say "MANIFEST.txt yok: $folder"; return $false }
    $ok = $true
    $files = 0
    foreach ($l in Get-Content -LiteralPath $manifest) {
        if ($l -notmatch '^([0-9a-f]{64})  (.+)$') { continue }
        $files++
        $p = Join-Path $folder $Matches[2]
        if (-not (Test-Path -LiteralPath $p)) { Say "EKSIK: $($Matches[2])"; $ok = $false; continue }
        if ((Sha $p) -ne $Matches[1]) { Say "SHA-256 UYUSMUYOR: $($Matches[2])"; $ok = $false }
    }
    if (-not (Test-Path -LiteralPath (Join-Path $folder 'data\kindora.db'))) { Say 'EKSIK: data\kindora.db'; $ok = $false }
    if ($files -eq 0) { $ok = $false }
    return $ok
}
function Get-BackupAgeHours([string]$folder) {
    foreach ($l in Get-Content -LiteralPath (Join-Path $folder 'MANIFEST.txt')) {
        if ($l -match '^created_utc=(\d{8}-\d{6})$') {
            $t = [DateTime]::ParseExact($Matches[1], 'yyyyMMdd-HHmmss', [Globalization.CultureInfo]::InvariantCulture, [Globalization.DateTimeStyles]'AssumeUniversal, AdjustToUniversal')
            return ([DateTime]::UtcNow - $t).TotalHours
        }
    }
    return 1e9
}
# Pre-check of the P1.E.4 trust model (the agent's own check is the authority):
# trusted owner, and no write-type right for anyone but SYSTEM, Administrators,
# TrustedInstaller, CREATOR OWNER and OWNER RIGHTS.
function Test-Trust([string]$path) {
    $owners = @('S-1-5-18', 'S-1-5-32-544', 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464')
    $writers = $owners + @('S-1-3-0', 'S-1-3-4')
    $writeMask = 0x2 -bor 0x4 -bor 0x10 -bor 0x40 -bor 0x100 -bor 0x10000 -bor 0x40000 -bor 0x80000 -bor 0x10000000 -bor 0x40000000
    $sidType = [Security.Principal.SecurityIdentifier]
    $acl = Get-Acl -LiteralPath $path
    $owner = $acl.GetOwner($sidType).Value
    $ok = $true
    if ($owners -notcontains $owner) { Say "GUVENSIZ sahip ($owner): $path"; $ok = $false }
    foreach ($r in $acl.GetAccessRules($true, $true, $sidType)) {
        if ($r.AccessControlType -ne 'Allow') { continue }
        if ($r.PropagationFlags -band [Security.AccessControl.PropagationFlags]::InheritOnly) { continue }
        if (([int]$r.FileSystemRights -band $writeMask) -eq 0) { continue }
        if ($writers -notcontains $r.IdentityReference.Value) { Say "GUVENSIZ yazma hakki ($($r.IdentityReference.Value)): $path"; $ok = $false }
    }
    return $ok
}
function Get-AgentUsage {
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $agentExe
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $p = [Diagnostics.Process]::Start($psi)
    $text = $p.StandardOutput.ReadToEnd() + $p.StandardError.ReadToEnd()
    $p.WaitForExit()
    return $text
}
function Show-Status {
    $bin = Get-BinPath
    Say ("servis={0} binPath={1}" -f (Get-Service $svc).Status, $bin)
    Say ("dev_restriction_flag={0} migrate_flag={1}" -f ($bin -match '--dev-restriction( |$)'), ($bin -match '--dev-restriction-migrate'))
    Say ("schema_user_version_header={0} (-1: dosya yok/okunamadi)" -f (Read-SchemaHeader))
    Say ("dev_control_file_present={0}" -f (Test-Path -LiteralPath $control))
    Get-Lines | Where-Object { $_ -match 'kind=(AGENT_START|DB_|RESTRICTION_(ENABLED|DISABLED))' } | Select-Object -Last 6 | ForEach-Object { Say "  $_" }
}

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Say 'HATA: yonetici PowerShell gerekir. Betik kendini yukseltmez.'
    exit 1
}
if (@($Status, $Enable, $Disable | Where-Object { $_ }).Count -ne 1) { Say 'HATA: -Status, -Enable veya -Disable seceneklerinden tam biri verilmeli.'; exit 1 }
if (-not (Get-Service $svc -ErrorAction SilentlyContinue)) { Say "HATA: servis bulunamadi: $svc"; exit 1 }

if ($Status) { Show-Status; exit 0 }

if ($Disable) {
    if (-not $Yes) {
        $answer = Read-Host "DEV kisitlama bayraklari kaldirilacak ve $svc yeniden baslatilacak. Onaylamak icin KAPAT yazin"
        if ($answer -cne 'KAPAT') { Say 'Onaylanmadi; hicbir sey degistirilmedi.'; exit 2 }
    }
    try {
        if (Test-Path -LiteralPath $control) { Remove-Item -LiteralPath $control -Force; Say 'DEV denetim dosyasi kaldirildi.' }
        $devHelpers = @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.CommandLine -match '--dev-restriction-surface' -or $_.CommandLine -match ' surface' })
        foreach ($p in $devHelpers) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue; Say "DEV helper durduruldu: pid=$($p.ProcessId)" }
        Stop-Agent
        Set-BinPath $plain
        $new = Start-Agent 'kind=AGENT_START ' 20000
        $start = @($new | Where-Object { $_ -match 'kind=AGENT_START ' }) | Select-Object -Last 1
        if (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -gt 0) { throw 'bayraksiz baslangicta RESTRICTION_ENABLED goruldu' }
        if ($start -notmatch 'persistent=true') { throw "kalici depo dogrulanamadi: $start" }
        foreach ($t in @(Get-ScheduledTask -TaskPath $taskPath -ErrorAction SilentlyContinue)) {
            if ($devHelpers.Count -gt 0) { Start-ScheduledTask -TaskPath $taskPath -TaskName $t.TaskName; Say "Gorev baslatildi: $($t.TaskName)" }
        }
        Say 'Bayraklar kaldirildi; servis bayraksiz calisiyor, kalici depo acik (persistent=true).'
        Show-Status
        exit 0
    }
    catch { Say "HATA: $($_.Exception.Message)"; Show-Status; exit 1 }
}

# ---- Enable -----------------------------------------------------------------
if ($BackupDir -eq '') { Say 'RET: -BackupDir verilmedi. Once backup-kindora-lenovo.ps1 calistirilmali.'; exit 1 }
if (-not (Test-Backup $BackupDir)) { Say 'RET: yedek dogrulanamadi.'; exit 1 }
$age = Get-BackupAgeHours $BackupDir
if ($age -gt 24 -or $age -lt -1) { Say ("RET: yedek 24 saatten eski ({0:N1} sa). Yeni yedek alin." -f $age); exit 1 }
if (-not (Test-Path -LiteralPath $agentExe)) { Say "RET: bulunamadi: $agentExe"; exit 1 }
if ((Get-AgentUsage) -notmatch '--dev-restriction-migrate') { Say 'RET: kurulu agent --dev-restriction bayragini tanimiyor (eski surum). Once yeni ikililer kurulmali.'; exit 1 }
if (-not ((Test-Trust $dir) -and (Test-Trust $agentExe))) { Say 'RET: kurulum klasoru P1.E.4 sahip/ACL on denetimini gecmedi. Hicbir sey degistirilmedi.'; exit 1 }
if (Test-Path -LiteralPath $control) { Say 'RET: klasorde bir DEV denetim dosyasi var. Once kaldirilmali (bu betik kisitlama uygulamaz).'; exit 1 }
$schema = Read-SchemaHeader
$migrate = $false
if ($schema -eq 1) {
    if (-not $AllowMigration) { Say 'RET: veritabani sema v1. v2 gecisi geri alinamaz; -AllowMigration ile acikca izin verilmeli.'; exit 1 }
    $migrate = $true
}
elseif ($schema -ne 2) { Say "RET: beklenmeyen sema surumu (baslik): $schema"; exit 1 }

if (-not $Yes) {
    Write-Host "Servis $svc --dev-restriction ile yeniden baslatilacak."
    if ($migrate) { Write-Host 'Veritabani sema v1 -> v2 GECIRILECEK. Bu geri alinamaz; donus yalniz yedekle olur.' }
    $answer = Read-Host 'Onaylamak icin DEV yazin'
    if ($answer -cne 'DEV') { Say 'Onaylanmadi; hicbir sey degistirilmedi.'; exit 2 }
}

$ok = $false
try {
    Stop-Agent
    $flags = ' --dev-restriction'
    if ($migrate) { $flags += ' --dev-restriction-migrate' }
    Set-BinPath ($plain + $flags)
    $new = Start-Agent 'kind=RESTRICTION_(ENABLED|DISABLED) ' 30000
    $new | Where-Object { $_ -match 'kind=(AGENT_START|DB_|RESTRICTION_(ENABLED|DISABLED))' } | ForEach-Object { Say "  $_" }
    if (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -eq 0) { throw 'ozellik acilmadi (RESTRICTION_ENABLED yok)' }
    if ($migrate) {
        if (@($new | Where-Object { $_ -match 'kind=DB_MIGRATED ' }).Count -gt 0) {
            if (@($new | Where-Object { $_ -match 'kind=DB_BACKUP_CREATED ' }).Count -eq 0) { throw 'gecis yedek olayi olmadan goruldu' }
            Say 'Gecis tamamlandi (agent yedegi dogrulandi, v1 -> v2).'
        }
        else { Say 'Not: agent gecis yapmadi (veritabani zaten v2 idi).' }
        # The migrate flag is only needed once.
        Stop-Agent
        Set-BinPath ($plain + ' --dev-restriction')
        $new = Start-Agent 'kind=RESTRICTION_(ENABLED|DISABLED) ' 30000
        if (@($new | Where-Object { $_ -match 'kind=RESTRICTION_ENABLED ' }).Count -eq 0) { throw 'gecis bayragi kaldirildiktan sonra ozellik acilmadi' }
    }
    $start = @($new | Where-Object { $_ -match 'kind=AGENT_START ' }) | Select-Object -Last 1
    if ($start -notmatch 'persistent=true') { throw "kalici depo dogrulanamadi: $start" }
    $ok = $true
}
catch { Say "HATA: $($_.Exception.Message)" }

if (-not $ok) {
    # Fail safe: back to the flagless service. The database is left as it is.
    try {
        Stop-Agent
        Set-BinPath $plain
        $null = Start-Agent 'kind=AGENT_START ' 20000
        Say 'Bayraklar geri alindi; servis bayraksiz calisiyor.'
    }
    catch { Say "UYARI: bayraklar geri alinamadi: $($_.Exception.Message)" }
    Show-Status
    exit 1
}
Say 'DEV kisitlama ozelligi ACIK (kisitlama uygulanmadi; DEV denetim dosyasi yok).'
Show-Status
exit 0
