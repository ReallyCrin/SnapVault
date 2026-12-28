[CmdletBinding()]
param([ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version='1.0.0')
# This test never displaces a current installation. It installs a temporary isolated copy,
# executes the synthetic --self-test and --ui-smoke paths, then removes only that MSI product.
$ErrorActionPreference='Stop'
Set-StrictMode -Version 2.0
$root=Split-Path $PSScriptRoot -Parent
$msi=Join-Path $root "dist\Nexus-$Version-x64.msi"
$standalone=Join-Path $root 'dist\Nexus.exe'
if(-not(Test-Path -LiteralPath $msi -PathType Leaf)) {throw "MSI missing: $msi"}
$wi=New-Object -ComObject WindowsInstaller.Installer
function M($obj,[string]$method,[object[]]$values) {
    $clean=[object[]]::new($values.Length)
    for($i=0;$i -lt $values.Length;$i++) { $clean[$i]=$values[$i].PSObject.BaseObject }
    return ,$obj.GetType().InvokeMember($method,'InvokeMethod',$null,$obj,$clean)
}
function P($obj,[string]$property,[object[]]$values) {
    $clean=[object[]]::new($values.Length)
    for($i=0;$i -lt $values.Length;$i++) { $clean[$i]=$values[$i].PSObject.BaseObject }
    return ,$obj.GetType().InvokeMember($property,'GetProperty',$null,$obj,$clean)
}
function MsiProperty($database,[string]$key) {
    $v=M $database 'OpenView' @("SELECT Value FROM Property WHERE Property = '$key'")
    M $v 'Execute' @() | Out-Null
    $r=M $v 'Fetch' @()
    $result=P $r 'StringData' @(1)
    M $v 'Close' @() | Out-Null
    return $result
}
$db=M $wi 'OpenDatabase' @($msi,0)
if ((MsiProperty $db 'ProductName') -cne 'Nexus') {throw 'Unexpected MSI product name.'}
$product=MsiProperty $db 'ProductCode'; $upgrade=MsiProperty $db 'UpgradeCode'
if ($product -notmatch '^\{[A-Fa-f0-9-]{36}\}$' -or $upgrade -ine '{B0761843-38D2-47F5-B7F0-BCE34EB4AC43}') {throw 'Unexpected MSI identity.'}
$already=P $wi 'RelatedProducts' @($upgrade)
if ((P $already 'Count' @()) -ne 0 -or (Test-Path 'HKCU:\Software\Crin\Nexus\Installer')) {
    throw 'Existing Nexus installation/registration found. No changes were made; test on a clean user account.'
}
$fixture=Join-Path $root ('.build\msi-smoke-' + [Guid]::NewGuid().ToString('N'))
$homeDir=Join-Path $fixture 'application'; $menu=Join-Path $fixture 'start-menu'
New-Item -ItemType Directory -Force -Path $homeDir,$menu | Out-Null
$unowned=Join-Path $homeDir 'user-owned-test.txt'
$testFlag=[Guid]::NewGuid().ToString()
[IO.File]::WriteAllText($unowned,$testFlag)
$sampleDir=Join-Path $fixture 'Pictures\Nexus\Synthetic app'
New-Item -ItemType Directory -Force -Path $sampleDir | Out-Null
$sample=Join-Path $sampleDir 'sample.png'
[IO.File]::WriteAllBytes($sample,[Convert]::FromBase64String('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aX1sAAAAASUVORK5CYII='))
$sampleHash=(Get-FileHash -LiteralPath $sample -Algorithm SHA256).Hash
function RunChecked([string]$path,[string]$arguments,[int]$timeoutMs=120000) {
    $start=[Diagnostics.ProcessStartInfo]::new()
    $start.FileName=$path; $start.Arguments=$arguments; $start.UseShellExecute=$false
    $start.WorkingDirectory=$fixture
    $proc=[Diagnostics.Process]::Start($start)
    try {
        if(-not $proc.WaitForExit($timeoutMs)){throw "Timed out: $([IO.Path]::GetFileName($path)). Check $fixture before retrying."}
        if($proc.ExitCode -ne 0){throw "$([IO.Path]::GetFileName($path)) exit $($proc.ExitCode). Logs: $fixture"}
    } finally { $proc.Dispose() }
}
$msiexec=Join-Path $env:windir 'System32\msiexec.exe'
$installed=$false
try {
    $installLog=Join-Path $fixture 'install.log'
    RunChecked $msiexec ('/i "{0}" /qn /norestart /l*v "{1}" INSTALLFOLDER="{2}" APPLICATIONPROGRAMSFOLDER="{3}"' -f $msi,$installLog,$homeDir,$menu)
    $installed=$true
    $exe=Join-Path $homeDir 'Nexus.exe'; $link=Join-Path $menu 'Nexus.lnk'
    if((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne (Get-FileHash -Algorithm SHA256 -LiteralPath $standalone).Hash) {throw 'Installed binary differs from release.'}
    foreach($expected in @($link,(Join-Path $homeDir 'LICENSE.txt'),(Join-Path $homeDir 'THIRD-PARTY-NOTICES.txt'))) {
        if(-not(Test-Path -LiteralPath $expected -PathType Leaf)){throw "Missing installed file: $expected"}
    }
    $shell=New-Object -ComObject WScript.Shell
    if($shell.CreateShortcut($link).TargetPath -ine $exe) {throw 'Shortcut does not point to the installed EXE.'}
    if((P $wi 'ProductState' @($product)) -ne 5) {throw 'Product not registered as installed.'}
    $repairLog=Join-Path $fixture 'repair.log'
    RunChecked $msiexec ('/fa {0} /qn /norestart /l*v "{1}"' -f $product,$repairLog)
    if((Get-FileHash -LiteralPath $sample).Hash -cne $sampleHash -or $shell.CreateShortcut($link).TargetPath -ine $exe){throw 'Repair damaged sample data or the Start shortcut.'}
    RunChecked $exe '--self-test'
    RunChecked $exe '--ui-smoke'
    Write-Host 'PASS: x64 per-user MSI installed and repaired; payload, notices and Start shortcut verified; installed EXE passed synthetic self-test and GUI smoke.'
} finally {
    if($installed) {
        $log=Join-Path $fixture 'uninstall.log'
        RunChecked $msiexec ('/x {0} /qn /norestart /l*v "{1}"' -f $product,$log)
        if((Test-Path -LiteralPath (Join-Path $homeDir 'Nexus.exe')) -or (Test-Path -LiteralPath (Join-Path $menu 'Nexus.lnk'))){throw 'Uninstaller left MSI-owned app binary or shortcut.'}
        if([IO.File]::ReadAllText($unowned) -ne $testFlag){throw 'Uninstaller touched an unowned file.'}
        if((Get-FileHash -LiteralPath $sample -Algorithm SHA256).Hash -cne $sampleHash){throw 'Sample screenshot altered by the uninstaller.'}
        Write-Host "PASS: uninstalled cleanly without touching the unowned file or sample PNG. Test logs: $fixture"
    }
}
