# Kindora BUG-012 - deterministic reproduction of the screen time start race
# on real Windows, and verification of the fix.
#
# The new agent is started with --dev-engine-start-gate: its screen time engine
# does not publish a status until the gate file exists, so GET_SCREEN_TIME
# returns UNAVAILABLE for as long as the test wants (no timing assumptions).
#
#   Part 1 (reproduction): the PUBLISHED P1D helper (p1d-windows-test.1) runs
#     as the desktop bridge against that agent. After the gate opens, its
#     snapshots must STILL carry no screen time: the old helper treats
#     UNAVAILABLE as "unsupported" for the whole connection (BUG-012).
#   Part 2 (fix): the new helper in the same situation shows screen time on
#     the SAME connection, repeated -Rounds times.
#
# Only processes started by this script are stopped.
# Kept ASCII-only for Windows PowerShell 5.1.

param(
    [Parameter(Mandatory = $true)][string]$BinDir,
    [int]$Rounds = 5,
    [string]$SummaryFile = ''
)

$ErrorActionPreference = 'Stop'
$tag = 'p1d-windows-test.1'
$zipName = 'Kindora-P1D-Windows-x64.zip'
$zipSha = '1bcfa4d903c96ad169a23b210803e2879d52b85e3fca2d6f956dfbeccf768ca9'
$summary = New-Object System.Collections.Generic.List[string]
$started = New-Object System.Collections.Generic.List[System.Diagnostics.Process]

function Assert-True($cond, [string]$msg) {
    if (-not $cond) { throw "FAILED: $msg" }
    Write-Host "OK: $msg"
}

$bin = (Resolve-Path $BinDir).Path
$work = Join-Path $env:RUNNER_TEMP 'bug012'
Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory $work | Out-Null

function Start-Agent([string]$dir, [string]$gate, [string]$data) {
    $p = Start-Process -FilePath (Join-Path $dir 'kindora-agent.exe') -ArgumentList 'console', '--data-dir', "`"$data`"", '--dev-engine-start-gate', "`"$gate`"" -PassThru -NoNewWindow -RedirectStandardError (Join-Path $dir 'agent.log')
    $started.Add($p)
    return $p
}

function Start-Bridge([string]$dir) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = Join-Path $dir 'kindora-helper.exe'
    $psi.Arguments = 'bridge'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    $p.BeginErrorReadLine()
    $started.Add($p)
    return $p
}

# Reads bridge stdout lines for up to $ms or until $until returns true.
# One pending ReadLineAsync is kept across calls.
$script:pending = $null
function Read-Bridge($bridge, [int]$ms, [scriptblock]$until) {
    $lines = New-Object System.Collections.Generic.List[string]
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) {
        if ($null -eq $script:pending) { $script:pending = $bridge.StandardOutput.ReadLineAsync() }
        $left = [Math]::Max(1, $ms - [int]$sw.ElapsedMilliseconds)
        if (-not $script:pending.Wait([Math]::Min($left, 500))) { continue }
        $l = $script:pending.Result
        $script:pending = $null
        if ($null -eq $l) { break }
        $lines.Add($l)
        if ($until -and (& $until $lines)) { break }
    }
    return , $lines
}

function Count-Match($lines, [string]$regex) { return @($lines | Where-Object { $_ -match $regex }).Count }

$snapNoSt = '"type":"snapshot"(?!.*"screen_time")'
$snapSt = '"type":"snapshot".*"screen_time":\{'
$connected = '"type":"link","state":"connected"'

# One scenario: agent with a closed gate, bridge connects, gate opens.
function Invoke-Scenario([string]$dir, [string]$label, [int]$afterGateMs) {
    $gate = Join-Path $dir 'engine.gate'
    $data = Join-Path $dir 'data'
    Remove-Item $gate, $data -Recurse -Force -ErrorAction SilentlyContinue
    $script:pending = $null
    $agent = Start-Agent $dir $gate $data
    $bridge = Start-Bridge $dir
    try {
        $all = New-Object System.Collections.Generic.List[string]
        $before = Read-Bridge $bridge 40000 { param($ls) (Count-Match $ls $snapNoSt) -ge 3 }
        $all.AddRange($before)
        $n = Count-Match $before $snapNoSt
        Assert-True ($n -ge 3) "[$label] race reproduced: $n snapshots without screen time while the engine is gated"
        Assert-True ((Count-Match $before $snapSt) -eq 0) "[$label] no screen time before the gate opens"
        Set-Content -Path $gate -Value 'go' -Encoding ASCII
        $sw = [Diagnostics.Stopwatch]::StartNew()
        $after = Read-Bridge $bridge $afterGateMs { param($ls) (Count-Match $ls $snapSt) -ge 1 }
        $all.AddRange($after)
        return @{
            Shown       = (Count-Match $after $snapSt)
            AfterSnaps  = (Count-Match $after '"type":"snapshot"')
            Connections = (Count-Match $all $connected)
            Ms          = $sw.ElapsedMilliseconds
        }
    }
    finally {
        try { $bridge.StandardInput.Close() } catch { }
        if (-not $bridge.WaitForExit(5000)) { Stop-Process -Id $bridge.Id -Force -ErrorAction SilentlyContinue }
        if (-not $agent.HasExited) { Stop-Process -Id $agent.Id -Force -ErrorAction SilentlyContinue; $null = $agent.WaitForExit(5000) }
    }
}

try {
    Write-Host '== Part 1: published P1D helper (old code) against the gated agent =='
    $zip = Join-Path $work $zipName
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri "https://github.com/mehmetakarim/Kindora/releases/download/$tag/$zipName" -OutFile $zip -UseBasicParsing
    Assert-True ((Get-FileHash $zip -Algorithm SHA256).Hash.ToLower() -eq $zipSha) 'release zip SHA-256 matches the recorded value'
    $pkg = Join-Path $work 'p1d'
    Expand-Archive $zip -DestinationPath $pkg -Force
    # The agent only accepts kindora-helper.exe from its own directory.
    $oldDir = Join-Path $work 'old-helper'
    New-Item -ItemType Directory $oldDir | Out-Null
    Copy-Item (Join-Path $bin 'kindora-agent.exe') $oldDir
    Copy-Item (Join-Path $pkg 'kindora-helper.exe') $oldDir
    $r = Invoke-Scenario $oldDir 'old helper' 20000
    Write-Host "old helper: after gate snapshots=$($r.AfterSnaps) with_screen_time=$($r.Shown) connections=$($r.Connections)"
    Assert-True ($r.AfterSnaps -ge 3) 'old helper kept polling after the gate opened'
    Assert-True ($r.Shown -eq 0) 'BUG-012 reproduced: old helper never shows screen time on that connection'
    $summary.Add("BUG012 reproduction (published $tag helper): $($r.AfterSnaps) snapshots in 20 s after the engine started, 0 with screen time")

    Write-Host "== Part 2: fixed helper, $Rounds rounds =="
    $newDir = Join-Path $work 'new-helper'
    New-Item -ItemType Directory $newDir | Out-Null
    Copy-Item (Join-Path $bin 'kindora-agent.exe'), (Join-Path $bin 'kindora-helper.exe') $newDir
    $times = New-Object System.Collections.Generic.List[int]
    for ($i = 1; $i -le $Rounds; $i++) {
        $r = Invoke-Scenario $newDir "fixed helper round $i" 30000
        Write-Host "round $i : screen time after $($r.Ms) ms, connections=$($r.Connections)"
        Assert-True ($r.Shown -ge 1) "[round $i] screen time shown after the engine started"
        Assert-True ($r.Connections -eq 1) "[round $i] recovered on the same connection (no reconnect)"
        $times.Add([int]$r.Ms)
    }
    $summary.Add("BUG012 fix: $Rounds/$Rounds rounds show screen time on the same connection; ms after engine start: $($times -join ', ')")
}
finally {
    $ErrorActionPreference = 'Continue'
    foreach ($p in $started) { if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } }
}

if ($SummaryFile) { $summary | Add-Content -Path $SummaryFile -Encoding ASCII }
$summary | ForEach-Object { Write-Host $_ }
$global:LASTEXITCODE = 0
