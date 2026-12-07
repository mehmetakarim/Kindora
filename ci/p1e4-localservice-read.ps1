# Kindora P1E.4 - LocalService (agent hesabi) guvenli DEV denetim dosyasini
# okuyabilir ama degistiremez. Gercek bir "NT AUTHORITY\LOCAL SERVICE"
# sureci Zamanlanmis Gorev ile baslatilir. Hicbir kisitlama baslatilmaz;
# yalniz bu betigin olusturdugu klasor ve gorev silinir.
#
# Kullanim: powershell -File ci/p1e4-localservice-read.ps1 -Check <p1e4_check.exe>
param(
    [Parameter(Mandatory = $true)][string]$Check
)

$ErrorActionPreference = 'Stop'
$failures = 0
function Check-That([string]$name, [bool]$ok, [string]$detail = '') {
    if ($ok) { Write-Host "PASS  $name $detail" }
    else { Write-Host "FAIL  $name $detail"; $script:failures++ }
}
function Invoke-Icacls {
    $out = & icacls.exe @args 2>&1
    if ($LASTEXITCODE -ne 0) { throw "icacls $args : $out" }
}

$Check = (Resolve-Path $Check).Path
$root = Join-Path $env:SystemDrive ("kindora-p1e4-ls-" + $PID)
$install = Join-Path $root 'install'
$outDir = Join-Path $root 'out'
$taskName = "KindoraP1E4LocalService-$PID"
$fileName = 'kindora-dev-restriction.json'
$pfProbe = Join-Path $env:ProgramFiles ("KindoraP1E4Probe-" + $PID)

try {
    New-Item -ItemType Directory -Path $install, $outDir | Out-Null

    # Kurulum klasoru: Program Files benzeri, SDDL ile birebir kurulur
    # (devralma kapali). LocalService icin OZEL izin yok; yalniz Users /
    # Authenticated Users oku-calistir.
    $sections = [System.Security.AccessControl.AccessControlSections]'Owner, Access'
    $dirAcl = New-Object System.Security.AccessControl.DirectorySecurity
    $dirAcl.SetSecurityDescriptorSddlForm('O:BAD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)(A;OICI;0x1200a9;;;AU)', $sections)
    [System.IO.Directory]::SetAccessControl($install, $dirAcl)

    Copy-Item $Check (Join-Path $install 'p1e4_check.exe')
    $json = '{"kind":"kindora-dev-restriction","dev_only":true,"version":1,"action":"apply","request_id":42,"duration_secs":300}'
    [System.IO.File]::WriteAllText((Join-Path $install $fileName), $json, (New-Object System.Text.UTF8Encoding($false)))
    foreach ($name in @('p1e4_check.exe', $fileName)) {
        $fileAcl = New-Object System.Security.AccessControl.FileSecurity
        $fileAcl.SetSecurityDescriptorSddlForm('O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x1200a9;;;BU)(A;;0x1200a9;;;AU)', $sections)
        [System.IO.File]::SetAccessControl((Join-Path $install $name), $fileAcl)
    }
    # Cikti klasoru: LocalService yazabilir (yalniz sonuc dosyasi icin).
    Invoke-Icacls $outDir /grant '*S-1-5-19:(OI)(CI)(M)' /Q

    $acl = (& icacls.exe (Join-Path $install $fileName)) -join "`n"
    Write-Host $acl
    Check-That 'dosya ACL: LocalService icin ozel izin yok' (-not ($acl -match 'LOCAL SERVICE'))

    $result = Join-Path $outDir 'result.txt'
    $action = New-ScheduledTaskAction -Execute (Join-Path $install 'p1e4_check.exe') -Argument ('"' + $install + '" "' + $result + '"')
    $principal = New-ScheduledTaskPrincipal -UserId 'NT AUTHORITY\LOCAL SERVICE' -LogonType ServiceAccount
    Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal | Out-Null
    Start-ScheduledTask -TaskName $taskName

    $deadline = (Get-Date).AddSeconds(60)
    while (-not (Test-Path $result) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
    Check-That 'LocalService sureci sonuc yazdi' (Test-Path $result)
    if (Test-Path $result) {
        Start-Sleep -Milliseconds 500
        $lines = @(Get-Content $result)
        $lines | ForEach-Object { Write-Host "  $_" }
        Check-That 'surec gercekten LocalService (S-1-5-19)' ($lines -contains 'user_sid=S-1-5-19')
        Check-That 'LocalService guvenli dosyayi dogrulayip okudu' ($lines -contains 'load=ok apply 42 300')
        Check-That 'LocalService dosyaya yazamaz' ($lines -contains 'write_file=denied:5')
        Check-That 'LocalService klasore dosya koyamaz' ($lines -contains 'create_file=denied:5')
    } else {
        $info = Get-ScheduledTaskInfo -TaskName $taskName
        Write-Host ("LastTaskResult=0x{0:X}" -f $info.LastTaskResult)
    }

    # Karsi ornek: LocalService'e yazma izni verilirse dosya reddedilir.
    Remove-Item $result -ErrorAction SilentlyContinue
    Invoke-Icacls (Join-Path $install $fileName) /grant '*S-1-5-19:(M)' /Q
    Start-ScheduledTask -TaskName $taskName
    $deadline = (Get-Date).AddSeconds(60)
    while (-not (Test-Path $result) -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 500 }
    Check-That 'LocalService sureci ikinci sonucu yazdi' (Test-Path $result)
    if (Test-Path $result) {
        Start-Sleep -Milliseconds 500
        $lines = @(Get-Content $result)
        $lines | ForEach-Object { Write-Host "  $_" }
        $load = @($lines | Where-Object { $_ -like 'load=*' })
        Check-That 'LocalService yazabiliyorsa dosya reddedilir' (($load.Count -eq 1) -and ($load[0] -like 'load=error file_insecure: writable_by_untrusted: S-1-5-19*')) ($load -join ' ')
        Check-That 'karsi ornekte yazma gercekten acik' ($lines -contains 'write_file=ALLOWED')
    }

    # Bilgi (gecme/kalma degil): gercek Program Files altinda, HICBIR ACL
    # ayari yapilmadan olusturulan klasor ve dosyanin varsayilan sahibi ve
    # degerlendirme sonucu. Kurulum betiginin (E.8) sahipligi acikca
    # ayarlamasi gerekip gerekmedigini gosterir.
    New-Item -ItemType Directory -Path $pfProbe | Out-Null
    [System.IO.File]::WriteAllText((Join-Path $pfProbe $fileName), $json, (New-Object System.Text.UTF8Encoding($false)))
    $pfOut = Join-Path $outDir 'program-files.txt'
    & $Check $pfProbe $pfOut | Out-Null
    $dirSd = (Get-Acl $pfProbe).GetSecurityDescriptorSddlForm('Owner, Access')
    $fileSd = (Get-Acl (Join-Path $pfProbe $fileName)).GetSecurityDescriptorSddlForm('Owner, Access')
    Write-Host "BILGI Program Files varsayilan klasor SDDL: $dirSd"
    Write-Host "BILGI Program Files varsayilan dosya SDDL: $fileSd"
    if (Test-Path $pfOut) { @(Get-Content $pfOut) | Where-Object { $_ -like 'load=*' -or $_ -like 'user_sid=*' } | ForEach-Object { Write-Host "BILGI Program Files varsayilan: $_" } }
}
finally {
    if (Test-Path $pfProbe) { Remove-Item -Recurse -Force $pfProbe -ErrorAction SilentlyContinue }
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    if (Test-Path $root) {
        & icacls.exe $root /reset /T /C /Q | Out-Null
        Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
    }
}

if ($failures -gt 0) { Write-Host "SONUC: $failures basarisiz"; exit 1 }
Write-Host 'SONUC: tum denetimler gecti'
exit 0
