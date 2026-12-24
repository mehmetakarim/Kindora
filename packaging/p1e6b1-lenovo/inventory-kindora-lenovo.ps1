# Kindora P1.E.6B.1 - Lenovo acceptance, Gate L0: READ-ONLY inventory.
#
# Changes nothing: no file is written, no service/task/process is started,
# stopped or reconfigured, the database is never opened with SQLite (only the
# first 100 bytes of the file are read with full sharing, see NOTE-012).
# Output goes to the pipeline, so it can be saved by the operator:
#   powershell -NoProfile -ExecutionPolicy Bypass -File .\inventory-kindora-lenovo.ps1 | Tee-Object "$env:TEMP\kindora-inventory.txt"
#
# Run it twice if possible: once from a normal PowerShell (shows what the
# unelevated helper can see) and once from an administrator PowerShell (data
# folder, agent log). It does not elevate itself.
#
# Privacy: the Windows account name, the computer name and the middle part of
# SIDs are masked in the output. Usage totals are printed only with
# -ShowUsageTotals (they stay on the device otherwise).
# Kept ASCII-only: Windows PowerShell 5.1 reads BOM-less scripts as ANSI.

param(
    [switch]$ShowUsageTotals
)

$ErrorActionPreference = 'Continue'
$svc = 'KindoraAgentDev'
$dir = 'C:\Program Files\KindoraDev'
$taskPath = '\Kindora\'
$dataDir = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Kindora'
$db = Join-Path $dataDir 'kindora.db'
$agentLog = 'C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp\kindora-agent-dev.log'
$helper = Join-Path $dir 'kindora-helper.exe'
$helperLog = Join-Path $env:LOCALAPPDATA 'Kindora\helper\activity.log'

function Mask([string]$s) {
    if ($null -eq $s) { return '' }
    $o = $s
    if ($env:USERNAME) { $o = $o -ireplace [regex]::Escape($env:USERNAME), '<user>' }
    if ($env:COMPUTERNAME) { $o = $o -ireplace [regex]::Escape($env:COMPUTERNAME), '<pc>' }
    $o = $o -replace 'S-1-5-21-\d+-\d+-\d+-(\d+)', 'S-1-5-21-<masked>-$1'
    return $o
}
function Head([string]$m) { Write-Output ''; Write-Output "== $m ==" }
function Line([string]$m) { Write-Output (Mask $m) }
function Section([string]$name, [scriptblock]$body) {
    Head $name
    try { & $body } catch { Line "ERROR: $($_.Exception.Message)" }
}

$native = @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
public static class KdInv {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct MI { public int cb; public RECT m; public RECT w; public uint f; }
    delegate bool Cb(IntPtr h, IntPtr dc, IntPtr r, IntPtr d);
    [DllImport("user32.dll")] static extern bool EnumDisplayMonitors(IntPtr dc, IntPtr clip, Cb cb, IntPtr d);
    [DllImport("user32.dll")] static extern bool GetMonitorInfo(IntPtr h, ref MI mi);
    [DllImport("shcore.dll")] static extern int GetDpiForMonitor(IntPtr h, int t, out uint x, out uint y);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr c);
    [DllImport("kernel32.dll")] public static extern uint WTSGetActiveConsoleSessionId();
    public static List<string> Monitors() {
        List<string> o = new List<string>();
        IntPtr old = IntPtr.Zero;
        try { old = SetThreadDpiAwarenessContext(new IntPtr(-4)); } catch (Exception) { }
        Cb cb = delegate(IntPtr h, IntPtr dc, IntPtr r, IntPtr d) {
            MI mi = new MI(); mi.cb = Marshal.SizeOf(typeof(MI));
            uint x = 0, y = 0;
            string dpi = "?";
            if (GetMonitorInfo(h, ref mi)) {
                try { if (GetDpiForMonitor(h, 0, out x, out y) == 0) { dpi = x.ToString(); } } catch (Exception) { }
                o.Add(string.Format("primary={0} bounds={1},{2} {3}x{4} work_area={5},{6} {7}x{8} dpi={9} scale_pct={10}",
                    (mi.f & 1) != 0, mi.m.L, mi.m.T, mi.m.R - mi.m.L, mi.m.B - mi.m.T,
                    mi.w.L, mi.w.T, mi.w.R - mi.w.L, mi.w.B - mi.w.T, dpi, x == 0 ? "?" : (x * 100 / 96).ToString()));
            }
            return true;
        };
        EnumDisplayMonitors(IntPtr.Zero, IntPtr.Zero, cb, IntPtr.Zero);
        try { if (old != IntPtr.Zero) { SetThreadDpiAwarenessContext(old); } } catch (Exception) { }
        return o;
    }
}
'@
try { Add-Type -TypeDefinition $native -ErrorAction Stop } catch { }

$id = [Security.Principal.WindowsIdentity]::GetCurrent()
$elevated = (New-Object Security.Principal.WindowsPrincipal($id)).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

Write-Output 'Kindora P1.E.6B.1 Lenovo inventory (read-only). Nothing was changed.'
Write-Output ("taken_utc={0} elevated={1} psversion={2}" -f [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ssZ'), $elevated, $PSVersionTable.PSVersion)

Section 'Windows' {
    $os = Get-CimInstance Win32_OperatingSystem
    $cv = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    Line ("caption={0} version={1} build={2}.{3} display_version={4} edition={5} arch={6} locale={7}" -f $os.Caption, $os.Version, $cv.CurrentBuildNumber, $cv.UBR, $cv.DisplayVersion, $cv.EditionID, $os.OSArchitecture, (Get-Culture).Name)
    Line ("last_boot_utc={0}" -f $os.LastBootUpTime.ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ'))
}

Section 'Account' {
    # S-1-5-32-544 is listed by whoami even when it is deny-only (UAC-filtered
    # administrator); an elevated token has it enabled.
    $groups = (whoami.exe /groups /fo csv | Out-String)
    $member = $groups -match 'S-1-5-32-544'
    $kind = if ($member) { 'Administrator (UAC)' } else { 'Standard' }
    Line ("account_type={0} administrators_member={1} this_shell_elevated={2}" -f $kind, $member, $elevated)
    Line ("user_sid={0}" -f $id.User.Value)
    $uac = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' -ErrorAction SilentlyContinue
    if ($uac) { Line ("uac_enabled={0} consent_prompt_admin={1}" -f $uac.EnableLUA, $uac.ConsentPromptBehaviorAdmin) }
}

Section 'Console session' {
    $mine = (Get-Process -Id $PID).SessionId
    $console = '?'
    try { $console = [KdInv]::WTSGetActiveConsoleSessionId() } catch { }
    $consoleUser = (Get-CimInstance Win32_ComputerSystem).UserName
    $same = ($consoleUser -and ($consoleUser -eq "$env:USERDOMAIN\$env:USERNAME"))
    Line ("this_session={0} active_console_session={1} this_is_console={2} console_user_is_this_user={3} session_name={4}" -f $mine, $console, ($mine -eq $console), $same, $env:SESSIONNAME)
    $sessions = @(Get-Process | Select-Object -ExpandProperty SessionId -Unique | Sort-Object)
    Line ("sessions_with_processes={0}" -f ($sessions -join ','))
}

Section 'Agent service' {
    $all = @(Get-CimInstance Win32_Service | Where-Object { $_.Name -like '*Kindora*' -or $_.PathName -like '*kindora*' })
    if ($all.Count -eq 0) { Line 'No Kindora service is installed.' }
    foreach ($s in $all) {
        Line ("name={0} state={1} start_mode={2} account={3} pid={4}" -f $s.Name, $s.State, $s.StartMode, $s.StartName, $s.ProcessId)
        Line ("  bin_path={0}" -f $s.PathName)
        Line ("  dev_restriction_flag={0} migrate_flag={1}" -f ($s.PathName -match '--dev-restriction( |$)'), ($s.PathName -match '--dev-restriction-migrate'))
        sc.exe qfailure $s.Name | Select-String 'RESTART|RESET' | ForEach-Object { Line ("  recovery: " + $_.Line.Trim()) }
    }
}

Section 'Session helper scheduled task(s)' {
    $tasks = @(Get-ScheduledTask -TaskPath $taskPath -ErrorAction SilentlyContinue)
    if ($tasks.Count -eq 0) { Line 'No task in \Kindora\ (the helper does not start at logon).' }
    foreach ($t in $tasks) {
        $i = Get-ScheduledTaskInfo -TaskPath $taskPath -TaskName $t.TaskName
        Line ("task={0} state={1} last_run={2} last_result=0x{3:X} next_run={4}" -f $t.TaskName, $t.State, $i.LastRunTime, $i.LastTaskResult, $i.NextRunTime)
        Line ("  principal={0} logon_type={1} run_level={2} for_this_user={3}" -f $t.Principal.UserId, $t.Principal.LogonType, $t.Principal.RunLevel, ($t.TaskName -like "*$($id.User.Value)"))
        foreach ($a in $t.Actions) { Line ("  action={0} {1}" -f $a.Execute, $a.Arguments) }
        foreach ($g in $t.Triggers) { Line ("  trigger={0} enabled={1} repetition={2}" -f $g.CimClass.CimClassName, $g.Enabled, $g.Repetition.Interval) }
        Line ("  multiple_instances={0} hidden={1} time_limit={2}" -f $t.Settings.MultipleInstances, $t.Settings.Hidden, $t.Settings.ExecutionTimeLimit)
    }
}

Section 'Installed files' {
    if (-not (Test-Path -LiteralPath $dir)) { Line "Not found: $dir"; return }
    $sums = @{}
    $sumFile = Join-Path $dir 'SHA256SUMS.txt'
    if (Test-Path -LiteralPath $sumFile) {
        foreach ($l in Get-Content -LiteralPath $sumFile) { $h, $n = $l -split '  ', 2; if ($n) { $sums[$n.Trim()] = $h.Trim() } }
    }
    foreach ($f in Get-ChildItem -LiteralPath $dir -File | Sort-Object Name) {
        $hash = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLower()
        $match = if ($sums.ContainsKey($f.Name)) { if ($sums[$f.Name] -eq $hash) { 'matches_SHA256SUMS' } else { 'DIFFERS_from_SHA256SUMS' } } else { 'not_listed' }
        $ver = $f.VersionInfo.FileVersion
        Line ("{0} bytes={1} modified_utc={2} version={3} sha256={4} {5}" -f $f.Name, $f.Length, $f.LastWriteTimeUtc.ToString('yyyy-MM-ddTHH:mm:ssZ'), $ver, $hash, $match)
    }
    $sub = @(Get-ChildItem -LiteralPath $dir -Directory)
    if ($sub.Count -gt 0) { Line ("subfolders={0}" -f (($sub | ForEach-Object { $_.Name }) -join ',')) }
    $info = Join-Path $dir 'BUILD-INFO.txt'
    if (Test-Path -LiteralPath $info) { Get-Content -LiteralPath $info | ForEach-Object { Line ("  build-info: $_") } }
    $ctl = Join-Path $dir 'kindora-dev-restriction.json'
    if (Test-Path -LiteralPath $ctl) { Line ("  DEV restriction file PRESENT: " + (Get-Content -LiteralPath $ctl -Raw)) } else { Line '  DEV restriction file: absent' }
}

Section 'Install folder owner and ACL (P1.E.4 trust model)' {
    $trusted = @('S-1-5-18', 'S-1-5-32-544', 'S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464')
    $paths = @('C:\Program Files', $dir)
    if (Test-Path -LiteralPath $dir) { $paths += @(Get-ChildItem -LiteralPath $dir -File | Where-Object { $_.Extension -in '.exe', '.json' } | ForEach-Object { $_.FullName }) }
    foreach ($p in $paths) {
        if (-not (Test-Path -LiteralPath $p)) { continue }
        $acl = Get-Acl -LiteralPath $p
        $ownerSid = '?'
        try { $ownerSid = (New-Object Security.Principal.NTAccount($acl.Owner)).Translate([Security.Principal.SecurityIdentifier]).Value } catch { }
        $item = Get-Item -LiteralPath $p -Force
        Line ("{0}" -f $p)
        Line ("  owner={0} owner_sid={1} owner_trusted={2} reparse_point={3}" -f $acl.Owner, $ownerSid, ($trusted -contains $ownerSid), [bool]($item.Attributes -band [IO.FileAttributes]::ReparsePoint))
        Line ("  sddl={0}" -f $acl.Sddl)
    }
}

Section 'Database (LocalService profile; header only, never opened with SQLite)' {
    if (-not $elevated) { Line 'SKIPPED: needs an administrator PowerShell (the LocalService profile is not readable otherwise).'; return }
    if (-not (Test-Path -LiteralPath $dataDir)) { Line "Not found: $dataDir"; return }
    foreach ($f in Get-ChildItem -LiteralPath $dataDir -Force -Recurse -File | Sort-Object FullName) {
        Line ("{0} bytes={1} modified_utc={2}" -f $f.FullName.Substring($dataDir.Length + 1), $f.Length, $f.LastWriteTimeUtc.ToString('yyyy-MM-ddTHH:mm:ssZ'))
    }
    if (Test-Path -LiteralPath $db) {
        $share = [IO.FileShare]'ReadWrite, Delete'
        $fs = New-Object IO.FileStream($db, [IO.FileMode]::Open, [IO.FileAccess]::Read, $share)
        try { $buf = New-Object byte[] 100; $n = $fs.Read($buf, 0, 100) } finally { $fs.Close() }
        if ($n -eq 100) {
            $magic = [Text.Encoding]::ASCII.GetString($buf, 0, 15)
            $uv = ([int]$buf[60] -shl 24) -bor ([int]$buf[61] -shl 16) -bor ([int]$buf[62] -shl 8) -bor [int]$buf[63]
            $page = ([int]$buf[16] -shl 8) -bor [int]$buf[17]
            Line ("sqlite_magic_ok={0} schema_user_version={1} journal_wal={2} page_size={3}" -f ($magic -eq 'SQLite format 3'), $uv, ($buf[18] -eq 2), $page)
            Line 'note: the header value can lag behind an un-checkpointed WAL; the agent log line below is the authority.'
        }
        else { Line "header: only $n bytes read" }
    }
    else { Line 'kindora.db: absent' }
    $acl = Get-Acl -LiteralPath $dataDir
    Line ("data_dir_owner={0}" -f $acl.Owner)
    Line ("data_dir_sddl={0}" -f $acl.Sddl)
}

Section 'Agent log (last start and restriction/database events)' {
    if (-not $elevated) { Line 'SKIPPED: needs an administrator PowerShell.'; return }
    if (-not (Test-Path -LiteralPath $agentLog)) { Line "Not found: $agentLog"; return }
    $lines = @(Get-Content -LiteralPath $agentLog)
    Line ("log_lines={0}" -f $lines.Count)
    $lines | Where-Object { $_ -match 'kind=AGENT_START ' } | Select-Object -Last 2 | ForEach-Object { Line $_ }
    $lines | Where-Object { $_ -match 'kind=(DB_|RESTRICTION_)' } | Select-Object -Last 8 | ForEach-Object { Line $_ }
}

Section 'Kindora processes' {
    $procs = @(Get-CimInstance Win32_Process | Where-Object { $_.Name -like 'kindora-*' })
    if ($procs.Count -eq 0) { Line 'No Kindora process is running.' }
    foreach ($p in $procs) {
        Line ("pid={0} parent={1} session={2} name={3} started={4}" -f $p.ProcessId, $p.ParentProcessId, $p.SessionId, $p.Name, $p.CreationDate)
        Line ("  path={0}" -f $p.ExecutablePath)
        Line ("  command_line={0}" -f $p.CommandLine)
    }
}

Section 'Agent over IPC (read-only one-shot helper commands)' {
    if (-not (Test-Path -LiteralPath $helper)) { Line "Not found: $helper"; return }
    foreach ($cmd in 'ping', 'status', 'restriction') {
        $out = (& $helper $cmd 2>$null | Out-String).Trim()
        Line ("{0}: exit={1} {2}" -f $cmd, $LASTEXITCODE, ($out -replace '\s+', ' '))
    }
    $out = (& $helper 'screen-time' 2>$null | Out-String).Trim()
    if ($LASTEXITCODE -eq 0) {
        $st = ($out | ConvertFrom-Json).payload
        $r = $st.measurement.reporter
        $rep = if ($r) { "reporter=$($r.kind) pid=$($r.pid) session=$($r.session_id)" } else { "reporter=NONE reason=$($st.measurement.unknown_reason)" }
        Line ("screen-time: exit=0 day={0} state={1} {2} last_report_age_ms={3}" -f $st.day, $st.state, $rep, $st.measurement.last_report_age_ms)
        if ($ShowUsageTotals) {
            $t = $st.today
            Line ("  today: active={0}s idle={1}s locked={2}s suspended={3}s unknown={4}s" -f $t.active_secs, $t.idle_secs, $t.locked_secs, $t.suspended_secs, $t.unknown_secs)
        }
        else { Line '  usage totals not printed (run with -ShowUsageTotals to see them on this device).' }
    }
    else { Line "screen-time: exit=$LASTEXITCODE" }
}

Section 'Helper log (this user, last 8 lines)' {
    if (Test-Path -LiteralPath $helperLog) { Get-Content -LiteralPath $helperLog -Tail 8 | ForEach-Object { Line $_ } } else { Line "Not found: $helperLog" }
}

Section 'Monitors and scaling' {
    $mons = @()
    try { $mons = @([KdInv]::Monitors()) } catch { Line "monitor enumeration failed: $($_.Exception.Message)" }
    Line ("monitor_count={0}" -f $mons.Count)
    foreach ($m in $mons) { Line ("  $m") }
    $applied = (Get-ItemProperty 'HKCU:\Control Panel\Desktop\WindowMetrics' -ErrorAction SilentlyContinue).AppliedDPI
    Line ("applied_dpi_registry={0}" -f $applied)
    foreach ($v in @(Get-CimInstance Win32_VideoController)) { Line ("  video={0} mode={1}x{2}@{3}Hz" -f $v.Name, $v.CurrentHorizontalResolution, $v.CurrentVerticalResolution, $v.CurrentRefreshRate) }
    $stuck = (Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StuckRects3' -ErrorAction SilentlyContinue).Settings
    if ($stuck -and $stuck.Length -gt 8) { Line ("taskbar_auto_hide={0}" -f [bool]($stuck[8] -band 1)) }
}

Section 'Power and lock (for the session tests; informational)' {
    $b = @(Get-CimInstance Win32_Battery -ErrorAction SilentlyContinue)
    Line ("battery_present={0}" -f ($b.Count -gt 0))
    Line ("pending_reboot={0}" -f (Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired'))
}

Write-Output ''
Write-Output 'End of inventory. Nothing was changed.'
