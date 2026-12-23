# Kindora P1.E.6B.1 - Lenovo acceptance: cold backup of the screen time
# database and of the installed DEV files (plan: Y-1).
#
# What it does (administrator PowerShell; it does not elevate itself):
#   1. stops the service KindoraAgentDev when it is installed and running
#      (measurement pauses for a short time). When the service is NOT
#      installed, nothing is created or started: the backup is taken only if no
#      Kindora process runs and no Kindora service exists under another name,
#   2. opens kindora.db (+ -wal, -shm when present) EXCLUSIVELY for reading -
#      this fails while any other process has one of them open, and then
#      nothing is copied - and copies them together, byte for byte, into
#      <BackupRoot>\<UTC time>\data, readable by SYSTEM and Administrators only,
#   3. copies the installed files into ...\program and saves the service
#      configuration and the \Kindora\ task definitions,
#   4. writes MANIFEST.txt (SHA-256 of every file) and verifies: every source
#      and copy hash is equal, the copy starts with a SQLite header,
#   5. starts the service again if it was running before.
# The database is never opened with SQLite (NOTE-012), never written to, and
# nothing is deleted.
# An integrity_check is NOT possible here (no SQLite tool on the device); the
# agent runs one on its own backup when a migration is enabled.
#
#   -Verify <folder>   re-checks an existing backup against its MANIFEST.txt
#                      (read-only, no service stop).
#   -Yes               no typed confirmation (CI only).
# Exit codes: 0 ok, 1 failed, 2 not confirmed, 3 nothing to back up.
# Kept ASCII-only: Windows PowerShell 5.1 reads BOM-less scripts as ANSI.

param(
    [string]$BackupRoot = 'C:\KindoraDevBackup',
    [string]$Verify = '',
    [switch]$Yes
)

$ErrorActionPreference = 'Stop'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$taskPath = '\Kindora\'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$dbName = 'kindora.db'
$adminOnly = 'O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)'

function Say([string]$m) { Write-Host "[kindora-backup] $m" }
function Sha([string]$p) { return (Get-FileHash -LiteralPath $p -Algorithm SHA256).Hash.ToLower() }
function Hex([byte[]]$b) { return (($b | ForEach-Object { $_.ToString('x2') }) -join '') }
# Copies the database files while holding every one of them open with NO
# sharing. The open fails if any other process has a handle to a file, so a
# successful open proves that nobody else reads or writes the database during
# the copy. Read access only: the live files are not modified.
# Returns the manifest lines; throws without copying anything on any doubt.
function Copy-Exclusive([string[]]$sources, [string]$outDir) {
    $handles = @()
    $lines = @()
    try {
        foreach ($src in $sources) {
            $h = $null
            for ($try = 1; $try -le 6 -and -not $h; $try++) {
                try { $h = New-Object IO.FileStream($src, [IO.FileMode]::Open, [IO.FileAccess]::Read, [IO.FileShare]::None) }
                catch { if ($try -eq 6) { throw "dosya baska bir surec tarafindan kullaniliyor olabilir (tek basina acilamadi): $(Split-Path $src -Leaf) - $($_.Exception.InnerException.Message)" }; Start-Sleep -Milliseconds 500 }
            }
            $handles += $h
        }
        $sha = [Security.Cryptography.SHA256]::Create()
        for ($i = 0; $i -lt $sources.Count; $i++) {
            $name = Split-Path $sources[$i] -Leaf
            $h = $handles[$i]
            $before = Hex ($sha.ComputeHash($h))
            $null = $h.Seek(0, [IO.SeekOrigin]::Begin)
            $dst = Join-Path $outDir $name
            $out = New-Object IO.FileStream($dst, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write, [IO.FileShare]::None)
            try { $h.CopyTo($out) } finally { $out.Close() }
            $copy = Sha $dst
            $null = $h.Seek(0, [IO.SeekOrigin]::Begin)
            $after = Hex ($sha.ComputeHash($h))
            if ($before -ne $copy -or $before -ne $after) { throw "kopya kaynakla ayni degil: $name" }
            $lines += "$copy  data\$name"
            Say ("kopyalandi: {0} ({1} bayt) sha256={2}" -f $name, $h.Length, $copy)
        }
    }
    finally { foreach ($h in $handles) { if ($h) { $h.Close() } } }
    return , $lines
}
function Wait-Service([string]$state, [int]$ms) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ((Get-Service $svc).Status -eq $state) { return $true }
        Start-Sleep -Milliseconds 250
    }
    return $false
}
function Read-Header([string]$p) {
    $fs = New-Object IO.FileStream($p, [IO.FileMode]::Open, [IO.FileAccess]::Read, ([IO.FileShare]'ReadWrite, Delete'))
    try { $buf = New-Object byte[] 100; $n = $fs.Read($buf, 0, 100) } finally { $fs.Close() }
    if ($n -ne 100) { return @{ Ok = $false; Version = -1 } }
    $magic = [Text.Encoding]::ASCII.GetString($buf, 0, 15)
    $uv = ([int]$buf[60] -shl 24) -bor ([int]$buf[61] -shl 16) -bor ([int]$buf[62] -shl 8) -bor [int]$buf[63]
    return @{ Ok = ($magic -eq 'SQLite format 3'); Version = $uv }
}
function Count-Starts {
    if (-not (Test-Path -LiteralPath $agentLog)) { return 0 }
    return @(Get-Content -LiteralPath $agentLog | Where-Object { $_ -match 'kind=AGENT_START ' }).Count
}
# Re-hashes every file named in MANIFEST.txt. Returns $true when all match.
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
    $dbCopy = Join-Path $folder "data\$dbName"
    if (-not (Test-Path -LiteralPath $dbCopy)) { Say 'EKSIK: data\kindora.db'; return $false }
    $h = Read-Header $dbCopy
    if (-not $h.Ok) { Say 'data\kindora.db bir SQLite dosyasi degil'; $ok = $false }
    if ($files -eq 0) { Say 'MANIFEST.txt icinde dosya yok'; $ok = $false }
    if ($ok) { Say "Dogrulandi: $files dosya, sema surumu (baslik) = $($h.Version)" }
    return $ok
}

$principal = New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
if (-not $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    Say 'HATA: yonetici PowerShell gerekir. Betik kendini yukseltmez.'
    exit 1
}

if ($Verify -ne '') {
    if (Test-Backup $Verify) { exit 0 }
    exit 1
}

$service = Get-Service $svc -ErrorAction SilentlyContinue
$installed = [bool]$service
$db = Join-Path $dataDir $dbName
if (-not (Test-Path -LiteralPath $db)) { Say "Yedeklenecek veritabani yok: $db"; exit 3 }

if (-not $installed) {
    # No service: nothing is created or started. Refuse on any sign that
    # something could still be using the database.
    $procs = @(Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'kindora*' })
    if ($procs.Count -gt 0) {
        Say ("RET: servis kurulu degil ama Kindora sureci calisiyor: " + (($procs | ForEach-Object { "$($_.Name) pid=$($_.ProcessId)" }) -join ', ') + ". Hicbir sey degistirilmedi.")
        exit 1
    }
    $other = @(Get-CimInstance Win32_Service | Where-Object { $_.Name -like '*kindora*' -or $_.PathName -like '*kindora*' })
    if ($other.Count -gt 0) {
        Say ("RET: baska adla bir Kindora servisi var: " + (($other | ForEach-Object { $_.Name }) -join ', ') + ". Hicbir sey degistirilmedi.")
        exit 1
    }
    Say "Servis $svc kurulu degil: servis olusturulmayacak ve baslatilmayacak."
}

if (-not $Yes) {
    if ($installed) { Write-Host "Servis $svc kisa sure DURDURULACAK (olcum bu surede yapilmaz) ve veritabani kopyalanacak:" }
    else { Write-Host "Servis $svc kurulu degil. Veritabani yalniz okunarak kopyalanacak; hicbir servis olusturulmaz veya baslatilmaz:" }
    Write-Host "  kaynak: $dataDir"
    Write-Host "  hedef : $BackupRoot"
    $answer = Read-Host 'Onaylamak icin YEDEK yazin'
    if ($answer -cne 'YEDEK') { Say 'Onaylanmadi; hicbir sey degistirilmedi.'; exit 2 }
}

$wasRunning = ($installed -and $service.Status -ne 'Stopped')
$startsBefore = Count-Starts
$stamp = [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss')
$target = Join-Path $BackupRoot $stamp
$failed = $false
try {
    if ($wasRunning) {
        sc.exe stop $svc | Out-Null
        if (-not (Wait-Service 'Stopped' 30000)) { throw "servis durmadi: $svc" }
    }
    # The agent process must be gone before the files are copied.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (@(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -gt 0 -and $sw.ElapsedMilliseconds -lt 10000) { Start-Sleep -Milliseconds 250 }
    if (@(Get-Process -Name 'kindora-agent' -ErrorAction SilentlyContinue).Count -gt 0) { throw 'kindora-agent sureci hala calisiyor' }

    if (Test-Path -LiteralPath $target) { throw "hedef zaten var: $target" }
    New-Item -ItemType Directory -Path $BackupRoot -Force | Out-Null
    New-Item -ItemType Directory -Path $target | Out-Null
    $acl = New-Object System.Security.AccessControl.DirectorySecurity
    $acl.SetSecurityDescriptorSddlForm($adminOnly, ([System.Security.AccessControl.AccessControlSections]'Owner, Access'))
    [System.IO.Directory]::SetAccessControl($target, $acl)
    $dataOut = Join-Path $target 'data'
    $progOut = Join-Path $target 'program'
    New-Item -ItemType Directory -Path $dataOut, $progOut | Out-Null

    $lines = New-Object System.Collections.Generic.List[string]
    $sources = @()
    foreach ($suffix in @('', '-wal', '-shm')) { if (Test-Path -LiteralPath ($db + $suffix)) { $sources += ($db + $suffix) } }
    $stateBefore = @($sources | ForEach-Object { $f = Get-Item -LiteralPath $_ -Force; "$($f.Name)|$($f.Length)|$($f.LastWriteTimeUtc.Ticks)" }) -join ';'
    foreach ($l in (Copy-Exclusive $sources $dataOut)) { $lines.Add($l) }
    $present = @()
    foreach ($suffix in @('', '-wal', '-shm')) { if (Test-Path -LiteralPath ($db + $suffix)) { $present += ($db + $suffix) } }
    $stateAfter = @($present | ForEach-Object { $f = Get-Item -LiteralPath $_ -Force; "$($f.Name)|$($f.Length)|$($f.LastWriteTimeUtc.Ticks)" }) -join ';'
    if ($stateBefore -ne $stateAfter) { throw 'canli veritabani dosyalari kopya sirasinda degisti' }
    $header = Read-Header (Join-Path $dataOut $dbName)
    if (-not $header.Ok) { throw 'kopya bir SQLite dosyasi degil' }

    if (Test-Path -LiteralPath $dir) {
        foreach ($f in Get-ChildItem -LiteralPath $dir -File) {
            $dst = Join-Path $progOut $f.Name
            Copy-Item -LiteralPath $f.FullName -Destination $dst
            $h = Sha $dst
            if ($h -ne (Sha $f.FullName)) { throw "program kopyasi ayni degil: $($f.Name)" }
            $lines.Add("$h  program\$($f.Name)")
        }
    }
    $binPath = '-'
    if ($installed) {
        $qc = Join-Path $target 'service-qc.txt'
        (sc.exe qc $svc | Out-String) + (sc.exe qfailure $svc | Out-String) | Set-Content -LiteralPath $qc -Encoding ASCII
        $lines.Add("$(Sha $qc)  service-qc.txt")
        $binPath = (Get-CimInstance Win32_Service -Filter "Name='$svc'").PathName
    }
    $n = 0
    foreach ($t in @(Get-ScheduledTask -TaskPath $taskPath -ErrorAction SilentlyContinue)) {
        $n++
        $x = Join-Path $target "task-$n.xml"
        Export-ScheduledTask -TaskPath $taskPath -TaskName $t.TaskName | Set-Content -LiteralPath $x -Encoding Unicode
        $lines.Add("$(Sha $x)  task-$n.xml")
    }
    $meta = @(
        'Kindora DEV cold backup (P1.E.6B.1 Lenovo acceptance, Y-1). Contains usage data: keep on this device.',
        "created_utc=$stamp",
        "schema_user_version_header=$($header.Version)",
        "service_installed=$installed",
        "service_was_running=$wasRunning",
        "service_bin_path=$binPath",
        "source_data_dir=$dataDir",
        "source_program_dir=$dir"
    )
    ($meta + $lines) | Set-Content -LiteralPath (Join-Path $target 'MANIFEST.txt') -Encoding ASCII
}
catch {
    $failed = $true
    Say "HATA: $($_.Exception.Message)"
    # A failed run leaves no folder that could be mistaken for a backup. Only
    # the folder created by this run is removed; the live data is not touched.
    if ((Test-Path -LiteralPath $target) -and -not (Test-Path -LiteralPath (Join-Path $target 'MANIFEST.txt'))) {
        Remove-Item -LiteralPath $target -Recurse -Force -ErrorAction SilentlyContinue
        Say 'Yarim kalan yedek klasoru kaldirildi; hicbir yedek alinmadi.'
    }
}
finally {
    if ($wasRunning) {
        sc.exe start $svc | Out-Null
        if (Wait-Service 'Running' 20000) {
            $sw = [Diagnostics.Stopwatch]::StartNew()
            while ((Count-Starts) -le $startsBefore -and $sw.ElapsedMilliseconds -lt 20000) { Start-Sleep -Milliseconds 500 }
            $last = ''
            if (Test-Path -LiteralPath $agentLog) { $last = @(Get-Content -LiteralPath $agentLog | Where-Object { $_ -match 'kind=AGENT_START ' }) | Select-Object -Last 1 }
            if ((Count-Starts) -gt $startsBefore -and $last -match 'persistent=true') { Say 'Servis yeniden calisiyor; kalici depo acildi (persistent=true).' }
            elseif ((Count-Starts) -gt $startsBefore -and $last -match 'persistent=false') { Say 'UYARI: servis calisiyor ama kalici depo ACILMADI (persistent=false). Devam etmeyin; durumu bildirin.'; $failed = $true }
            else { Say 'UYARI: servis calisiyor; kalici depo durumu kayittan dogrulanamadi.' }
        }
        else { Say "UYARI: servis yeniden BASLAMADI: $svc"; $failed = $true }
    }
    elseif ($installed) { Say 'Servis betikten once de durmustu; baslatilmadi.' }
    else { Say 'Servis kurulu degil; hicbir servis olusturulmadi veya baslatilmadi.' }
}
if ($failed) { exit 1 }
if (-not (Test-Backup $target)) { exit 1 }
Say "backup_dir=$target"
exit 0
