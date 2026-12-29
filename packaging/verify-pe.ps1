[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable, [ValidatePattern('^\d+\.\d+\.\d+$')][string]$ExpectedVersion='1.0.1')
$ErrorActionPreference='Stop'; Set-StrictMode -Version 2.0
$f=[IO.File]::OpenRead((Resolve-Path -LiteralPath $Executable).Path)
$r=[IO.BinaryReader]::new($f)
try {
    function U16([long]$off){$f.Position=$off; return [int]$r.ReadUInt16()}
    function U32([long]$off){$f.Position=$off; return [long]$r.ReadUInt32()}
    if ((U16 0) -ne 0x5A4D){throw 'Not an executable.'}
    $pe=U32 60
    if((U32 $pe) -ne 0x4550 -or (U16 ($pe+4)) -ne 0x8664){throw 'Nexus release must be a 64-bit x64 PE.'}
    $opt=$pe+24
    if((U16 $opt) -ne 0x20B -or (U16 ($opt+68)) -ne 2){throw 'Nexus release must be a GUI application, not a console binary.'}
    $n=U16 ($pe+6);$first=$opt+(U16 ($pe+20))
    $sections=@(for($i=0;$i -lt $n;$i++){
        $s=$first+$i*40
        [PSCustomObject]@{ Rva=U32 ($s+12); Raw=U32 ($s+20); Size=U32 ($s+16) }
    })
    function Offset([long]$a){
        foreach($sec in $sections){if($a -ge $sec.Rva -and $a -lt $sec.Rva+$sec.Size){ return ($sec.Raw+$a-$sec.Rva) }}
        throw "Invalid PE import address: $a"
    }
    function ImportName([long]$addr){
        $f.Position=Offset $addr
        $buf=[Collections.Generic.List[byte]]::new()
        while($buf.Count -lt 512){$b=$r.ReadByte();if($b -eq 0){return [Text.Encoding]::ASCII.GetString($buf.ToArray())};$buf.Add($b)}
        throw 'Invalid DLL name in PE import table.'
    }
    $dlls=@(foreach($index in @(1,13)){
        $d=$opt+112+$index*8;$a=U32 $d;$bytes=U32 ($d+4)
        if(-not $a -or -not $bytes){continue}
        $p=Offset $a
        $stride=if($index -eq 1){20}else{32}
        $nameField=if($index -eq 1){12}else{4}
        for($pos=0;$pos -lt $bytes -and $pos -lt 1048576;$pos+=$stride){
            $namePtr=U32 ($p+$pos+$nameField)
            if(-not $namePtr){break}
            ImportName $namePtr
        }
    })
    if(-not $dlls.Count){throw 'Missing PE import table.'}
    $unexpected=@($dlls | Where-Object {$_ -match '^(vcruntime|msvcp|concrt)\d+.*\.dll$'})
    if($unexpected.Count){throw ('This EXE requires an external Visual C++ runtime: '+($unexpected -join ', ')+'. Rebuild with the checked-in static CRT configuration.')}
    $version=([Diagnostics.FileVersionInfo]::GetVersionInfo($f.Name))
    if($version.ProductName -cne 'Nexus' -or $version.FileVersion -ne $ExpectedVersion){throw 'Nexus icon/version resources are missing or stale.'}
    Write-Host ('PE OK: x64 GUI app, Nexus '+$version.FileVersion+'; imports: '+(($dlls|Sort-Object -Unique) -join ', '))
} finally {$r.Dispose()}
