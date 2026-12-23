# Kindora P1.E.6B.1 - Lenovo acceptance: full rollback to a cold backup
# (plan: G-C). Use dev-mode-kindora-lenovo.ps1 -Disable for the ordinary
# rollback; this script is only for returning to the backed-up database.
#
# What it does (administrator PowerShell; it does not elevate itself):
#   1. verifies the backup against its MANIFEST.txt (refuses otherwise),
#   2. stops the service and removes the DEV flags and the DEV control file,
#   3. COPIES the current kindora.db (+ -wal, -shm) to
#      <BackupDir>\..\replaced-<UTC time>\data and verifies the copy
#      (the current data is never deleted without a verified copy),
#   4. writes the backup OVER the existing database file, so the file keeps
#      its owner and permissions (NOTE-012); -wal/-shm are replaced by the
#      backup's, or removed when the backup has none,
#   5. with -RestoreProgram: puts the backed-up program files back,
#   6. starts the service (unless -NoStart) and checks persistent=true.
# Usage time recorded after the backup is no longer in the live database (it
# stays in the "replaced-..." copy).
# -Yes: CI only. Exit codes: 0 ok, 1 failed/refused, 2 not confirmed.
# Kept ASCII-only: Windows PowerShell 5.1 reads BOM-less scripts as ANSI.

param(
    [Parameter(Mandatory = $true)][string]$BackupDir,
    [switch]$RestoreProgram,
    [switch]$NoStart,
    [switch]$Yes
)

$ErrorActionPreference = 'Stop'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$agentExe = Join-Path $dir 'kindora-agent.exe'
$control = Join-Path $dir 'kindora-dev-restriction.json'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$dbName = 'kindora.db'
$db = Join-Path $dataDir $dbName
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$plain = '"' + $agentExe + '" service'
$adminOnly = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'
$sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'

function Say([string]$m) { Write-Host "[kindora-restore] $m" }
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
    if (-not (Test-Path -LiteralPath (Join-Path $folder "data\$dbName"))) { Say 'EKSIK: data\kindora.db'; $ok = $false }
    if ($files -eq 0) { $ok = $false }
    return $ok
}
# Gives a file created by this script the owner and permissions of the
# database file, so the LocalService agent can open it.
function Copy-Security([string]$from, [string]$to) {
    $sddl = [System.IO.File]::GetAccessControl($from, $sections).GetSecurityDescriptorSddlForm($sections)
    $acl = New-Object System.Security.AccessControl.FileSecurity
    try {
        $acl.SetSecurityDescriptorSddlForm($sddl, $sections)
        [System.IO.File]::SetAccessControl($to, $acl)
    }
    catch {
        # Owner could not be set: copy the permissions only.
        $access = [System.Security.AccessControl.AccessControlSections]::Access
        $acl = New-Object System.Security.AccessControl.FileSecurity
        $acl.SetSecurityDescriptorSddlForm([System.IO.File]::GetAccessControl($from, $access).GetSecurityDescriptorSddlForm($access), $access)
        [System.IO.File]::SetAccessControl($to, $acl)
        Say "Not: sahip kopyalanamadi, yalniz izinler kopyalandi: $(Split-Path $to -Leaf)"
    }
}

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Say 'HATA: yonetici PowerShell gerekir. Betik kendini yukseltmez.'
    exit 1
}
if (-not (Get-Service $svc -ErrorAction SilentlyContinue)) { Say "HATA: servis bulunamadi: $svc"; exit 1 }
$BackupDir = (Resolve-Path -LiteralPath $BackupDir).Path.TrimEnd('\')
if (-not (Test-Backup $BackupDir)) { Say 'RET: yedek dogrulanamadi. Hicbir sey degistirilmedi.'; exit 1 }
if (-not (Test-Path -LiteralPath $db)) { Say "RET: yerinde veritabani yok ($db); bu betik yalniz var olan dosyanin uzerine yazar."; exit 1 }

if (-not $Yes) {
    Write-Host "Veritabani su yedege GERI DONDURULECEK: $BackupDir"
    Write-Host 'Yedekten sonra kaydedilen kullanim suresi canli veritabaninda kalmaz (kopyasi "replaced-..." klasorunde saklanir).'
    $answer = Read-Host 'Onaylamak icin GERIYUKLE yazin'
    if ($answer -cne 'GERIYUKLE') { Say 'Onaylanmadi; hicbir sey degistirilmedi.'; exit 2 }
}

try {
    if ((Get-Service $svc).Status -ne 'Stopped') {
        sc.exe stop $svc | Out-Null
        if (-not (Wait-Service 'Stopped' 30000)) { throw "servis durmadi: $svc" }
    }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (@(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -gt 0 -and $sw.ElapsedMilliseconds -lt 10000) { Start-Sleep -Milliseconds 250 }
    if (@(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -gt 0) { throw 'kindora-agent sureci hala calisiyor' }
    foreach ($p in @(Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe'" | Where-Object { $_.CommandLine -match '--dev-restriction-surface' -or $_.CommandLine -match ' surface' })) {
        Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue
    }
    if (Test-Path -LiteralPath $control) { Remove-Item -LiteralPath $control -Force; Say 'DEV denetim dosyasi kaldirildi.' }
    $s = Get-CimInstance Win32_Service -Filter "Name='$svc'"
    if ($s.PathName -ne $plain) {
        $r = Invoke-CimMethod -InputObject $s -MethodName Change -Arguments @{ PathName = $plain }
        if ($r.ReturnValue -ne 0) { throw "servis yapilandirilamadi (kod $($r.ReturnValue))" }
        Say 'Servis bayraklari kaldirildi.'
    }

    # 3. Keep a verified copy of the current data.
    $stamp = [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss')
    $aside = Join-Path (Split-Path $BackupDir -Parent) "replaced-$stamp"
    if (Test-Path -LiteralPath $aside) { throw "hedef zaten var: $aside" }
    New-Item -ItemType Directory -Path $aside | Out-Null
    $acl = New-Object System.Security.AccessControl.DirectorySecurity
    $acl.SetSecurityDescriptorSddlForm($adminOnly, $sections)
    [System.IO.Directory]::SetAccessControl($aside, $acl)
    $asideData = Join-Path $aside 'data'
    New-Item -ItemType Directory -Path $asideData | Out-Null
    $lines = New-Object System.Collections.Generic.List[string]
    foreach ($suffix in @('', '-wal', '-shm')) {
        $src = $db + $suffix
        if (-not (Test-Path -LiteralPath $src)) { continue }
        $dst = Join-Path $asideData ($dbName + $suffix)
        Copy-Item -LiteralPath $src -Destination $dst
        $h = Sha $dst
        if ($h -ne (Sha $src)) { throw "guncel verinin kopyasi ayni degil: $dbName$suffix" }
        $lines.Add("$h  data\$dbName$suffix")
    }
    (@('Kindora: database that was live before a restore. Contains usage data: keep on this device.', "created_utc=$stamp", "restored_from=$BackupDir") + $lines) |
        Set-Content -LiteralPath (Join-Path $aside 'MANIFEST.txt') -Encoding ASCII
    Say "Guncel veri saklandi: $aside"

    # 4. Backup over the live files.
    foreach ($suffix in @('', '-wal', '-shm')) {
        $src = Join-Path $BackupDir ("data\" + $dbName + $suffix)
        $dst = $db + $suffix
        if (Test-Path -LiteralPath $src) {
            $existed = Test-Path -LiteralPath $dst
            Copy-Item -LiteralPath $src -Destination $dst -Force
            if (-not $existed) { Copy-Security $db $dst }
            if ((Sha $dst) -ne (Sha $src)) { throw "geri yuklenen dosya yedekle ayni degil: $dbName$suffix" }
        }
        elseif (Test-Path -LiteralPath $dst) { Remove-Item -LiteralPath $dst -Force }
    }
    Say 'Veritabani yedekten geri yuklendi.'

    $tasks = @()
    if ($RestoreProgram) {
        # Program files cannot be replaced while they run (same order as the
        # install script: tasks first, then the processes from this folder).
        $tasks = @(Get-ScheduledTask -TaskPath '\Kindora\' -ErrorAction SilentlyContinue)
        $tasks | Stop-ScheduledTask -ErrorAction SilentlyContinue
        Get-CimInstance Win32_Process -Filter "Name='kindora-helper.exe' OR Name='kindora-desktop.exe'" |
            Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($dir + '\', [StringComparison]::OrdinalIgnoreCase) } |
            ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }
        Start-Sleep -Seconds 1
        foreach ($f in Get-ChildItem -LiteralPath (Join-Path $BackupDir 'program') -File) {
            Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $dir $f.Name) -Force
            if ((Sha (Join-Path $dir $f.Name)) -ne (Sha $f.FullName)) { throw "program dosyasi geri yuklenemedi: $($f.Name)" }
        }
        Say 'Program dosyalari yedekten geri yuklendi.'
    }

    if ($NoStart) { Say 'Servis baslatilmadi (-NoStart).'; exit 0 }
    $before = (Get-Lines).Count
    sc.exe start $svc | Out-Null
    if (-not (Wait-Service 'Running' 20000)) { throw "servis baslamadi: $svc" }
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $start = ''
    while ($sw.ElapsedMilliseconds -lt 20000 -and -not $start) {
        $all = Get-Lines
        if ($all.Count -gt $before) { $start = @($all[$before..($all.Count - 1)] | Where-Object { $_ -match 'kind=AGENT_START ' }) | Select-Object -Last 1 }
        if (-not $start) { Start-Sleep -Milliseconds 500 }
    }
    if ($start -match 'persistent=true') { Say 'Servis calisiyor; kalici depo acildi (persistent=true).' }
    elseif ($start -match 'persistent=false') { throw 'servis calisiyor ama kalici depo ACILMADI (persistent=false)' }
    else { Say 'UYARI: servis calisiyor; kalici depo durumu kayittan dogrulanamadi (eski surum agent olabilir).' }
    foreach ($t in $tasks) { Start-ScheduledTask -TaskPath '\Kindora\' -TaskName $t.TaskName; Say "Gorev baslatildi: $($t.TaskName)" }
    exit 0
}
catch {
    Say "HATA: $($_.Exception.Message)"
    Say 'Guncel verinin kopyasi (alindiysa) "replaced-..." klasorundedir; canli dosyalari elle degistirmeden durumu bildirin.'
    exit 1
}
