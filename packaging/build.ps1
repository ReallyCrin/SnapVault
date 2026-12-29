[CmdletBinding()]
param(
    [ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version = '1.0.1',
    [switch]$SkipAppBuild,
    [switch]$SkipMsiValidation
)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version 2.0
if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'Run this builder on Windows x64 with the Rust MSVC toolchain installed.'
}
$root = Split-Path $PSScriptRoot -Parent
Push-Location -LiteralPath $root
try {
    $cpuTarget = 'x86_64-pc-windows-msvc'
    $toolsDir = Join-Path $root '.build\installer-tools'
    $wixDir = Join-Path $toolsDir 'wix314'
    $stage = Join-Path $root ('.build\package-' + [guid]::NewGuid().ToString('N'))
    $dist = Join-Path $root "dist\$Version"
    New-Item -ItemType Directory -Force -Path $stage,$dist,$toolsDir | Out-Null
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    $payload = Join-Path $stage 'portable'
    New-Item -ItemType Directory $payload | Out-Null

    # Resolve the locked graph for this target, not private paths or the developer's home directory.
    $metaRaw = & cargo metadata --locked --format-version 1 --filter-platform $cpuTarget
    if ($LASTEXITCODE) {throw 'cargo metadata failed; check the committed Cargo.lock and Rust toolchain.'}
    $meta = ($metaRaw -join [Environment]::NewLine) | ConvertFrom-Json
    $workspacePackage = @($meta.packages | Where-Object { $_.id -in $meta.workspace_members -and 'Nexus' -cin @($_.targets.name) })
    if ($workspacePackage.Count -ne 1 -or $workspacePackage[0].version -ne $Version) {
        throw "The checkout must define a Nexus binary at package version $Version."
    }
    $primaryManifest = $workspacePackage[0].manifest_path
    $hostTriple = (& rustc -vV | Where-Object { $_ -like 'host: *' } | Select-Object -First 1)
    if ($hostTriple -ne "host: $cpuTarget") {throw "Use native $cpuTarget Rust to produce the Windows release."}
    if (-not $SkipAppBuild) {
        & cargo build --release --locked --bin Nexus --manifest-path $primaryManifest
        if ($LASTEXITCODE) { throw 'Release compilation failed.' }
    }
    $binary = Join-Path $meta.target_directory 'release\Nexus.exe'
    if (-not(Test-Path -LiteralPath $binary -PathType Leaf)) { throw "Missing Windows x64 binary: $binary" }
    & (Join-Path $PSScriptRoot 'verify-pe.ps1') -Executable $binary -ExpectedVersion $Version
    $exeCopy=Join-Path $payload 'Nexus.exe'
    Copy-Item -LiteralPath $binary -Destination $exeCopy
    $lic=Join-Path $payload 'LICENSE.txt'
    Copy-Item -LiteralPath (Join-Path $root 'LICENSE') -Destination $lic

    $notice=Join-Path $payload 'THIRD-PARTY-NOTICES.txt'
    $curated=Join-Path $root 'docs\THIRD-PARTY-NOTICES.txt'
    if(-not(Test-Path -LiteralPath $curated -PathType Leaf)) {throw 'Run docs/generate-notices.ps1 before building a release.'}
    Copy-Item -LiteralPath $curated -Destination $notice
    # Pin the archive externally; the compiler is a build-time dependency only.
    $expected='6AC824E1642D6F7277D0ED7EA09411A508F6116BA6FAE0AA5F2C7DAA2FF43D31'
    $zip=Join-Path $toolsDir 'wix314-binaries.zip'
    if(-not(Test-Path -LiteralPath $zip)) {
        Invoke-WebRequest -UseBasicParsing -Uri 'https://github.com/wixtoolset/wix3/releases/download/wix3141rtm/wix314-binaries.zip' -OutFile $zip
    }
    if((Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash -ne $expected) {throw 'WiX archive checksum mismatch. No compiler was launched.'}
    # Re-extract from the checked archive rather than trusting a modified cached compiler.
    $wixDir=Join-Path $stage 'wix314'
    Expand-Archive -LiteralPath $zip -DestinationPath $wixDir
    $wixVersion=Get-Item -LiteralPath (Join-Path $wixDir 'candle.exe')
    Write-Host ("WiX " + $wixVersion.VersionInfo.FileVersion)
    $rtf=Join-Path $stage 'license.rtf'
    $licenseEsc=[IO.File]::ReadAllText($lic).Replace('\','\\').Replace('{','\{').Replace('}','\}')
    $licenseEsc=$licenseEsc -replace '\r?\n','\par '
    [IO.File]::WriteAllText($rtf, ('{\rtf1\ansi\deff0{\fonttbl{\f0 Segoe UI;}}\f0\fs18 '+$licenseEsc+'}'), $utf8)
    $icon=@('assets\nexus.ico','assets\Nexus.ico','assets\icon.ico') | ForEach-Object { Join-Path $root $_ } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
    if (-not $icon) { $icon=$exeCopy }
    # Fixed product code per version; choose a new GUID namespace only for a different app.
    $sha=[Security.Cryptography.SHA256]::Create()
    try { $digest=$sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("ReallyCrin.Nexus.Windows.x64/$Version")) } finally { $sha.Dispose() }
    [byte[]]$guidBytes=$digest[0..15]
    $guidBytes[7]=(($guidBytes[7] -band 0x0F) -bor 0x50)
    $guidBytes[8]=(($guidBytes[8] -band 0x3F) -bor 0x80)
    $product=[guid]::new($guidBytes).ToString('D').ToUpperInvariant()
    $obj=Join-Path $stage 'Nexus.wixobj'
    $msi=Join-Path $stage "Nexus-$Version-x64.msi"
    $def=@("-dArtworkDir=$PSScriptRoot","-dVersion=$Version","-dProductCode=$product","-dExeFile=$exeCopy","-dIconFile=$icon","-dLicenseFile=$lic","-dLicenseRtf=$rtf","-dNoticesFile=$notice")
    & (Join-Path $wixDir 'candle.exe') -nologo -arch x64 -out $obj @def (Join-Path $PSScriptRoot 'Nexus.wxs')
    if ($LASTEXITCODE) { throw 'WiX authoring compilation failed.' }
    $extensions=@('-ext',(Join-Path $wixDir 'WixUIExtension.dll'),'-ext',(Join-Path $wixDir 'WixUtilExtension.dll'))
    $options=@('-nologo','-cultures:en-us','-spdb')
    if ($SkipMsiValidation) { $options+='-sval' }
    & (Join-Path $wixDir 'light.exe') @options @extensions -out $msi $obj
    if ($LASTEXITCODE) {throw 'MSI linking/validation failed.'}
    $portable=Join-Path $stage "Nexus-$Version-portable-x64.zip"
    Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $portable -CompressionLevel Optimal
    foreach($item in @($exeCopy,$msi,$portable,$lic,$notice)) {
        Copy-Item -LiteralPath $item -Destination (Join-Path $dist (Split-Path $item -Leaf)) -Force
    }
    $hashes=@($exeCopy,$msi,$portable) | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash -Algorithm SHA256 -LiteralPath $_).Hash.ToLowerInvariant(),(Split-Path $_ -Leaf)
    }
    [IO.File]::WriteAllLines((Join-Path $dist 'SHA256SUMS.txt'),[string[]]$hashes,$utf8)
    Write-Host "Windows x64 deliverables: $dist"
    Write-Host "MSI product code: {$product}"
} finally { Pop-Location }
