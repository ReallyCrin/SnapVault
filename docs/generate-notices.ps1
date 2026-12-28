[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$registry = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME 'registry\src' } else { Join-Path $env:USERPROFILE '.cargo\registry\src' }
$cargo = $null; $cargoInfo=Get-Command cargo -ErrorAction SilentlyContinue; if($cargoInfo){$cargo=$cargoInfo.Source}
if (!$cargo) { $cargo=Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe' }
$rustc = Join-Path (Split-Path -Parent $cargo) 'rustc.exe'
$utf8 = New-Object System.Text.UTF8Encoding($false)
$sources = @(
  @{ names=@('ecolor','eframe','egui','egui_glow','egui-winit','emath','epaint','epaint_default_fonts'); repo='emilk/egui'; files=@('LICENSE-MIT','LICENSE-APACHE') },
  @{ names=@('profiling'); repo='aclysma/profiling'; files=@('LICENSE-MIT','LICENSE-APACHE') },
  @{ names=@('gl_generator','khronos_api'); repo='brendanzab/gl-rs'; files=@('LICENSE') },
  @{ names=@('clipboard-win'); repo='DoumanAsh/clipboard-win'; files=@('LICENSE') }
)
$remoteCache=@{}; $seen=@{}; $notices=New-Object System.Collections.Generic.List[object]; $index=New-Object System.Collections.Generic.List[string]
function Add-Notice([string]$origin,[string]$body) {
  if ([string]::IsNullOrWhiteSpace($body)) { throw "Empty notice: $origin" }
  $clean=$body.Replace([char]65279,' ').Replace("`r`n","`n").Trim()
  $sha=[Security.Cryptography.SHA256]::Create()
  try {$hash=[BitConverter]::ToString($sha.ComputeHash($utf8.GetBytes($clean))).Replace('-','')} finally {$sha.Dispose()}
  if (!$seen.ContainsKey($hash)) {
    $n=$notices.Count+1; $seen[$hash]=$n
    $notices.Add(@{ n=$n; content=$clean })
  }
  $index.Add(('  [{0:D3}] {1}' -f [int]$seen[$hash],$origin))
}
function UInt16Be([byte[]]$b,[int]$i) {return [int]$b[$i]*256+$b[$i+1]}
function UInt32Be([byte[]]$b,[int]$i) {return ((UInt16Be $b $i)*65536)+(UInt16Be $b ($i+2))}
function Font-Attribution([string]$path) {
  $b=[IO.File]::ReadAllBytes($path); $offset=-1
  for ($i=0;$i -lt (UInt16Be $b 4);$i++) {
    $q=12+16*$i; if ([Text.Encoding]::ASCII.GetString($b,$q,4) -eq 'name') { $offset=UInt32Be $b ($q+8); break }
  }
  if ($offset -lt 0) { throw "Missing name table in $path" }
  $base=$offset+(UInt16Be $b ($offset+4));$lines=@()
  for($i=0;$i -lt (UInt16Be $b ($offset+2));$i++){
    $q=$offset+6+12*$i; $p=UInt16Be $b $q;$lang=UInt16Be $b ($q+4);$id=UInt16Be $b ($q+6)
    if (($p -notin 0,3) -or ($lang -notin 0,1033) -or ($id -notin 0,7,13,14)) {continue}
    $len=UInt16Be $b ($q+8); $off=$base+(UInt16Be $b ($q+10))
    $v=[Text.Encoding]::BigEndianUnicode.GetString($b,$off,$len).Trim()
    if ($v -and ($v -notin $lines)) {$lines+=$v}
  }
  return ($lines -join [Environment]::NewLine)
}
$manifest=Join-Path $root 'Cargo.toml'
$deps=& $cargo tree --manifest-path $manifest --locked --offline --target x86_64-pc-windows-msvc --edges 'normal,build' --prefix none --format '{p}|{l}'
if($LASTEXITCODE -ne 0){throw 'Run the locked Windows build first to populate the registry cache.'}
$packages=@($deps | ForEach-Object {
  if($_ -match '^([\w-]+) v([^\s|]+)(?: [^|]*)?\|(.+?)(?: \(\*\))?$') {
    [pscustomobject]@{name=$Matches[1];version=$Matches[2];license=$Matches[3]}
  } else {throw "Unexpected dependency identifier: $_"}
} | Sort-Object name,version -Unique)
$regRoots=@(Get-ChildItem -LiteralPath $registry -Directory)
foreach($pkg in $packages) {
  $id="$($pkg.name)-$($pkg.version)"
  $dir=$null; foreach($rr in $regRoots){$try=Join-Path $rr.FullName $id;if(Test-Path -LiteralPath $try -PathType Container){$dir=$try;break}}
  if(!$dir){
    if($pkg.name -eq 'snapvault-core' -or $pkg.name -eq 'nexus'){ continue }
    throw "No local registry copy of $id"
  }
  $index.Add(''); $index.Add("$($pkg.name) $($pkg.version) | $($pkg.license) | https://crates.io/crates/$($pkg.name)/$($pkg.version)")
  $files=@(Get-ChildItem -LiteralPath $dir -Recurse -File | Where-Object { $_.Name -match '^(licen[sc]e|copying|unlicense|notice|copyright)([-_.]|$)' -and $_.Extension -notin @('.rs','.c','.h') } | Sort-Object FullName)
  foreach($f in $files){Add-Notice $f.FullName.Substring($dir.Length+1).Replace('\','/') ([IO.File]::ReadAllText($f.FullName))}
  if(!($files|Where-Object DirectoryName -eq $dir)){
    $s=@($sources|Where-Object {$_.names -contains $pkg.name})
    if($s.Count -ne 1){throw "No text or reviewed source fallback for $id"}
    $vcs=Get-Content -LiteralPath (Join-Path $dir '.cargo_vcs_info.json') -Raw | ConvertFrom-Json
    $commit=$vcs.git.sha1; if($commit -notmatch '^[0-9a-f]{40}$'){throw "Invalid upstream commit for $id"}
    foreach($f in $s[0].files){
      $url='https://raw.githubusercontent.com/'+$s[0].repo+'/'+$commit+'/'+$f
      if(!$remoteCache.ContainsKey($url)) { $remoteCache[$url]=(Invoke-WebRequest -UseBasicParsing -Uri $url).Content; if($remoteCache[$url] -is [byte[]]) {$remoteCache[$url]=$utf8.GetString($remoteCache[$url])} }
      Add-Notice $url ([string]$remoteCache[$url])
    }
  }
  if($pkg.name -eq 'epaint_default_fonts'){
    foreach($fontfile in @(Get-ChildItem -LiteralPath (Join-Path $dir 'fonts') -File | Sort-Object Name)){
      if($fontfile.Extension -eq '.txt'){Add-Notice "fonts/$($fontfile.Name)" ([IO.File]::ReadAllText($fontfile.FullName))}
      if($fontfile.Extension -eq '.ttf'){$v=Font-Attribution $fontfile.FullName;if($v){Add-Notice "fonts/$($fontfile.Name) (embedded attribution fields)" $v}}
    }
  }
  if($pkg.name -eq 'khronos_api'){
    foreach($x in @(Get-ChildItem -LiteralPath (Join-Path $dir 'api\xml') -Filter '*.xml' -File | Sort-Object Name)){
      $m=[regex]::Match([IO.File]::ReadAllText($x.FullName),'<comment>([\s\S]*?)</comment>')
      if($m.Success){Add-Notice "api/xml/$($x.Name) registry notice" $m.Groups[1].Value}
    }
  }
}
$sysroot=& $rustc --print sysroot; if($LASTEXITCODE -ne 0){throw 'Could not read Rust sysroot.'}
$std=Join-Path $sysroot 'share\doc\rust\COPYRIGHT-library.html'
if(!(Test-Path -LiteralPath $std)){throw 'Install the Rust rust-docs component to include the standard-library notices.'}
$rv=& $rustc --version; $index.Add(''); $index.Add("Rust library notices from $rv")
$h=[Regex]::Replace([IO.File]::ReadAllText($std),'<(style|script)\b[^>]*>[\s\S]*?</\1>','')
$h=[regex]::Replace($h,'<[^>]+>','')
Add-Notice 'rust-docs/share/doc/rust/COPYRIGHT-library.html (decoded text)' ([Net.WebUtility]::HtmlDecode($h))
$indexText=$index.ToArray() -join "`n"
$sb=New-Object Text.StringBuilder
[void]$sb.AppendLine("NEXUS | THIRD-PARTY NOTICES`n")
[void]$sb.AppendLine('Includes the Windows x86_64 dependency and build-tool tree, bundled default fonts, and Rust standard-library notices. An entry does not imply every optional component is used. The index points to verbatim license texts; identical notices are printed once.')
[void]$sb.AppendLine($indexText)
foreach($item in $notices){[void]$sb.AppendLine(("`n==================== NOTICE {0:D3} ====================`n" -f [int]$item.n));[void]$sb.AppendLine($item.content)}
$out=Join-Path $root 'docs\THIRD-PARTY-NOTICES.txt'
[IO.File]::WriteAllText($out,$sb.ToString().Replace("`r`n","`n"),$utf8)
"Created $out with $($notices.Count) unique notices."
