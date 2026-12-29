[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version='1.0.1',
    [string]$PreviousMsi, [string]$PackageDirectory
)
# Isolated fixture. Never displace a current installation or existing auto-start setting.
$ErrorActionPreference='Stop'
Set-StrictMode -Version 2.0
$root=Split-Path $PSScriptRoot -Parent
$dist=if($PackageDirectory){$PackageDirectory}else{Join-Path $root "dist\$Version"}
$msi=Join-Path $dist "Nexus-$Version-x64.msi"
$standalone=Join-Path $dist 'Nexus.exe'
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
$product=MsiProperty $db 'ProductCode'; $upgrade=MsiProperty $db 'UpgradeCode'
if ((MsiProperty $db 'ProductName') -cne 'Nexus' -or (MsiProperty $db 'ProductVersion') -ne $Version -or
    $product -notmatch '^\{[A-Fa-f0-9-]{36}\}$' -or $upgrade -ine '{B0761843-38D2-47F5-B7F0-BCE34EB4AC43}') {throw 'Unexpected MSI identity.'}
$previousProduct=$null
if($PreviousMsi) {
    $PreviousMsi=(Resolve-Path -LiteralPath $PreviousMsi).Path
    $oldDb=M $wi 'OpenDatabase' @($PreviousMsi,0)
    $previousProduct=MsiProperty $oldDb 'ProductCode'
    if ((MsiProperty $oldDb 'UpgradeCode') -ine $upgrade -or $previousProduct -ieq $product -or
        [version](MsiProperty $oldDb 'ProductVersion') -ge [version]$Version){throw 'Not an older version of this MSI family.'}
}
$runKey='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$runName='Crin.Nexus'
function StartupCommand {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Run')
    if($key){try{return $key.GetValue($runName,$null)}finally{$key.Dispose()}}
}
function CaptureConsent {
    $key=[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Software\Crin\Nexus')
    if($key){try{return $key.GetValue('CaptureAtSignIn',$null)}finally{$key.Dispose()}}
}
$already=P $wi 'RelatedProducts' @($upgrade)
if ((P $already 'Count' @()) -ne 0 -or (Test-Path 'HKCU:\Software\Crin\Nexus\Installer') -or $null -ne (StartupCommand) -or $null -ne (CaptureConsent)) {
    throw 'Existing Nexus installation or startup preference found. No changes made; test on a clean Windows user account.'
}
$fixture=Join-Path $root ('.build\msi-smoke-' + [Guid]::NewGuid().ToString('N'))
$homeDir=Join-Path $fixture 'application'; $menu=Join-Path $fixture 'start-menu'
$exe=Join-Path $homeDir 'Nexus.exe'; $link=Join-Path $menu 'Nexus.lnk'
$expectedRun='"'+$exe+'" --background'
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
function AssertData {
    if([IO.File]::ReadAllText($unowned) -ne $testFlag -or (Get-FileHash -LiteralPath $sample -Algorithm SHA256).Hash -cne $sampleHash){
        throw 'Installer touched an unowned file or sample screenshot.'
    }
}
$msiexec=Join-Path $env:windir 'System32\msiexec.exe'
$attempted=[Collections.Generic.List[string]]::new()
try {
    if($previousProduct) {
        $attempted.Add($previousProduct)
        $oldLog=Join-Path $fixture 'previous-install.log'
        RunChecked $msiexec ('/i "{0}" /qn /norestart /l*v "{1}" INSTALLFOLDER="{2}" APPLICATIONPROGRAMSFOLDER="{3}"' -f $PreviousMsi,$oldLog,$homeDir,$menu)
        if((P $wi 'ProductState' @($previousProduct)) -ne 5 -or -not(Test-Path -LiteralPath $exe)){throw 'Old product failed to install in fixture.'}
        AssertData
    }
    $attempted.Add($product)
    $installLog=Join-Path $fixture 'install.log'
    if($previousProduct) {
        # Deliberately omit folder arguments; a real double-click update must recover them.
        RunChecked $msiexec ('/i "{0}" /qn /norestart /l*v "{1}"' -f $msi,$installLog)
        if((P $wi 'ProductState' @($previousProduct)) -eq 5){throw 'Previous version was not removed by upgrade.'}
    } else {
        RunChecked $msiexec ('/i "{0}" /qn /norestart /l*v "{1}" INSTALLFOLDER="{2}" APPLICATIONPROGRAMSFOLDER="{3}"' -f $msi,$installLog,$homeDir,$menu)
    }
    if((Get-FileHash -Algorithm SHA256 -LiteralPath $exe).Hash -ne (Get-FileHash -Algorithm SHA256 -LiteralPath $standalone).Hash) {throw 'Installed binary differs from release.'}
    foreach($expected in @($link,(Join-Path $homeDir 'LICENSE.txt'),(Join-Path $homeDir 'THIRD-PARTY-NOTICES.txt'))) {
        if(-not(Test-Path -LiteralPath $expected -PathType Leaf)){throw "Missing installed file: $expected"}
    }
    $shell=New-Object -ComObject WScript.Shell
    if($shell.CreateShortcut($link).TargetPath -ine $exe) {throw 'Shortcut does not point to the installed EXE.'}
    if((P $wi 'ProductState' @($product)) -ne 5) {throw 'Product not registered as installed.'}
    if((StartupCommand) -cne $expectedRun){throw 'Startup command missing or not quoted correctly.'}
    if((CaptureConsent) -isnot [int] -or (CaptureConsent) -ne 0){throw 'Installer must never enable capture by default.'}
    AssertData
    if($previousProduct){ Write-Host 'PASS: MSI major upgrade preserved the previous custom location, shortcut, and data; superseded product unregistered.'}
    # Exercise app opt-out by removing only our temporary fixture registration; repair must not undo it.
    Remove-ItemProperty -LiteralPath $runKey -Name $runName
    $repairLog=Join-Path $fixture 'repair.log'
    RunChecked $msiexec ('/fa {0} /qn /norestart /l*v "{1}"' -f $product,$repairLog)
    if($null -ne (StartupCommand)){throw 'Repair unexpectedly re-enabled a disabled startup preference.'}
    if($shell.CreateShortcut($link).TargetPath -ine $exe){throw 'Repair damaged the Start shortcut.'}
    AssertData
    # Simulate opt-in again so uninstall cleanup is tested.
    Set-ItemProperty -LiteralPath $runKey -Name $runName -Value $expectedRun -Type String
    RunChecked $exe '--self-test'
    RunChecked $exe '--ui-smoke'
    Write-Host 'PASS: x64 per-user MSI installed and repaired; startup registration and opt-out preserved; installed EXE passed synthetic self-test and GUI smoke.'
} finally {
    for($i=$attempted.Count-1;$i -ge 0;$i--){
        $id=$attempted[$i]
        if((P $wi 'ProductState' @($id)) -eq 5) {
            $log=Join-Path $fixture ('uninstall-'+$i+'.log')
            RunChecked $msiexec ('/x {0} /qn /norestart /l*v "{1}"' -f $id,$log)
        }
    }
    if((Test-Path -LiteralPath $exe) -or (Test-Path -LiteralPath $link)){throw 'Uninstaller left MSI-owned app binary or shortcut.'}
    if($null -ne (StartupCommand)){throw 'Uninstaller left Nexus startup registration.'}
    if($null -ne (CaptureConsent)){throw 'Uninstaller left Nexus capture-at-sign-in value.'}
    AssertData
    Write-Host "PASS: uninstalled cleanly, removed Windows startup entry, preserved unowned file/sample PNG. Logs: $fixture"
}
