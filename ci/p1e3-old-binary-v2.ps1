# Kindora P1E.3 - does the PUBLISHED P1D agent leave a schema v2 database intact?
#
# Downloads the released p1d-windows-test.1 package (SHA-256 pinned), creates a
# synthetic v2 database (v1 fixture -> v2 migration -> active restriction
# record) and starts the old kindora-agent.exe on it. Expected:
#   - the old agent reports storage.persistent=false, schema_version=2
#     (in-memory mode; usage time is NOT persisted while it runs),
#   - it logs DB_NEWER_SCHEMA and does not quarantine the file,
#   - after it ran past a flush interval and was terminated, the database
#     file bytes, logical content, user_version and restriction row are
#     unchanged and the integrity check passes.
# The synthetic database contains no real usage data.
# Kept ASCII-only for Windows PowerShell 5.1.

param(
    [Parameter(Mandatory = $true)][string]$Fixture,
    [string]$SummaryFile = ''
)

$ErrorActionPreference = 'Stop'
$tag = 'p1d-windows-test.1'
$zipName = 'Kindora-P1D-Windows-x64.zip'
$zipSha = '1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9'
$summary = New-Object System.Collections.Generic.List[string]

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}

$fixtureExe = (Resolve-Path $Fixture).Path
$work = Join-Path $env:RUNNER_TEMP 'p1e3-old'
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $work | Out-Null
$old = Join-Path $work 'p1d'
$data = Join-Path $work 'data'
$db = Join-Path $data 'kindora.db'

Write-Host '== 1. published P1D package =='
$zip = Join-Path $work $zipName
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Invoke-WebRequest -Uri "https://github.com/mehmetakarim/Kindora/releases/download/$tag/$zipName" -OutFile $zip -UseBasicParsing
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
Assert-True ($hash -eq $zipSha) "release zip SHA-256 matches the recorded value ($hash)"
Expand-Archive $zip -DestinationPath $old -Force
$agent = Join-Path $old 'kindora-agent.exe'
$helper = Join-Path $old 'kindora-helper.exe'
Assert-True ((Test-Path $agent) -and (Test-Path $helper)) 'old agent and helper present'
Get-Content (Join-Path $old 'BUILD-INFO.txt') | Select-Object -First 2 | ForEach-Object { Write-Host $_ }

Write-Host '== 2. synthetic schema v2 database =='
$made = & $fixtureExe make $data | Out-String
Assert-True ($LASTEXITCODE -eq 0) "fixture created: $($made.Trim())"
$before = (& $fixtureExe digest $db | Out-String).Trim()
Write-Host "before: $before"
Assert-True ($before -match 'user_version=2 .*restriction_rows=1 integrity=ok') 'v2 database with one restriction record'
$bytesBefore = (Get-FileHash $db -Algorithm SHA256).Hash

Write-Host '== 3. old P1D agent on the v2 database =='
$errLog = Join-Path $work 'old-agent.log'
$p = Start-Process -FilePath $agent -ArgumentList 'console', '--data-dir', "`"$data`"" -PassThru -NoNewWindow -RedirectStandardError $errLog
try {
    $st = $null
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while (-not $st) {
        $out = & $helper screen-time 2>$null | Out-String
        if ($LASTEXITCODE -eq 0) { $st = ($out | ConvertFrom-Json).payload }
        elseif ($sw.ElapsedMilliseconds -gt 30000) { throw "TIMEOUT: old agent did not answer ($out)" }
        else { Start-Sleep -Milliseconds 500 }
    }
    Write-Host "old agent storage: persistent=$($st.storage.persistent) schema_version=$($st.storage.schema_version) recovered=$($st.storage.recovered)"
    Assert-True ($st.storage.persistent -eq $false) 'old agent runs in memory (does not persist into the newer schema)'
    Assert-True ([int]$st.storage.schema_version -eq 2) 'old agent reports the newer schema version 2'
    Assert-True ($st.storage.recovered -eq $false) 'old agent did not treat the v2 file as corrupt'
    # Let it run past its 15 s flush interval, with activity reports.
    for ($i = 0; $i -lt 10; $i++) { $null = & $helper report-activity 2>$null; Start-Sleep -Seconds 2 }
    $st2 = (& $helper screen-time | Out-String | ConvertFrom-Json).payload
    Assert-True ($st2.storage.persistent -eq $false) 'still in memory after a flush interval'
}
finally {
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue; $null = $p.WaitForExit(5000) }
    Write-Host '== old agent log =='
    if (Test-Path $errLog) { Get-Content $errLog | ForEach-Object { Write-Host $_ } }
}
Assert-True (@(Get-Content $errLog | Where-Object { $_ -match 'DB_NEWER_SCHEMA' -and $_ -match 'found=2' }).Count -ge 1) 'old agent logged DB_NEWER_SCHEMA found=2'

Write-Host '== 4. database after the old agent =='
Start-Sleep -Milliseconds 500
$after = (& $fixtureExe digest $db | Out-String).Trim()
Write-Host "after:  $after"
Assert-True ($after -eq $before) 'user_version, content hash, file hash, restriction record and integrity unchanged'
Assert-True ((Get-FileHash $db -Algorithm SHA256).Hash -eq $bytesBefore) 'database file SHA-256 unchanged'
Assert-True (@(Get-ChildItem $data -Filter '*corrupt*').Count -eq 0) 'no quarantine copy created'

$summary.Add("P1E3 published P1D binary ($tag, zip sha256 ok) on schema v2: persistent=false schema_version=2, DB_NEWER_SCHEMA logged; database unchanged ($after)")
if ($SummaryFile) { $summary | Add-Content -Path $SummaryFile -Encoding ASCII }
$summary | ForEach-Object { Write-Host $_ }
$global:LASTEXITCODE = 0
