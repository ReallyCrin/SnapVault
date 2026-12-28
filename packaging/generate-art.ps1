[CmdletBinding()]param()
# Builds original multi-size icon and wizard artwork with the same three-stroke mark as the app.
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
$root=Split-Path $PSScriptRoot -Parent
$assets=Join-Path $root 'assets'
New-Item -ItemType Directory -Force $assets|Out-Null
$dark=[Drawing.ColorTranslator]::FromHtml('#131B20')
$lime=[Drawing.ColorTranslator]::FromHtml('#C3F77A')
$accentBrush=[Drawing.SolidBrush]::new($lime)
function Mark($g,[single]$x,[single]$y,[single]$size,[Drawing.Brush]$brush){
    $state=$g.Save()
    try{
        $g.TranslateTransform($x,$y);$g.ScaleTransform($size/32,$size/32)
        foreach($xy in @('2,7;7,2;7,26;2,31','8,3;27,22;23,26;8,11','25,6;30,1;30,25;25,30')){
            $points=[Drawing.PointF[]]@($xy.Split(';') | ForEach-Object{$v=$_.Split(',');[Drawing.PointF]::new([single]$v[0],[single]$v[1])})
            $g.FillPolygon($brush,$points)
        }
    } finally {$g.Restore($state)}
}
$sizes=@(16,20,24,32,40,48,64,96,128,256)
$frames=@()
foreach($s in $sizes){
    $bmp=[Drawing.Bitmap]::new($s,$s,[Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g=[Drawing.Graphics]::FromImage($bmp);$g.SmoothingMode='AntiAlias';$g.Clear($dark)
    Mark $g ($s*.125) ($s*.125) ($s*.75) $accentBrush
    $mem=[IO.MemoryStream]::new();$bmp.Save($mem,[Drawing.Imaging.ImageFormat]::Png)
    $frames+=,($mem.ToArray());$mem.Dispose();$g.Dispose();$bmp.Dispose()
}
$stream=[IO.File]::Create((Join-Path $assets 'nexus.ico'))
$bw=[IO.BinaryWriter]::new($stream)
try{
    $bw.Write([uint16]0);$bw.Write([uint16]1);$bw.Write([uint16]$sizes.Length);$offset=6+16*$sizes.Length
    for($i=0;$i -lt $sizes.Length;$i++){
        $s=[byte]($sizes[$i]%256);$bw.Write($s);$bw.Write($s);$bw.Write([byte]0);$bw.Write([byte]0);$bw.Write([uint16]1);$bw.Write([uint16]32)
        $bw.Write([uint32]$frames[$i].Length);$bw.Write([uint32]$offset);$offset+=$frames[$i].Length
    }
    foreach($frame in $frames){$bw.Write([byte[]]$frame)}
}finally{$bw.Dispose()}
foreach($kind in 'dialog','banner'){
    $width=493; $height=if($kind -eq 'dialog'){312}else{58}
    $canvas=[Drawing.Bitmap]::new($width,$height,[Drawing.Imaging.PixelFormat]::Format24bppRgb)
    $draw=[Drawing.Graphics]::FromImage($canvas);$draw.SmoothingMode='AntiAlias';$draw.Clear([Drawing.Color]::White)
    $darkbrush=[Drawing.SolidBrush]::new($dark)
    $grid=[Drawing.Pen]::new([Drawing.ColorTranslator]::FromHtml('#263439'),1)
    if($kind -eq 'dialog'){
        $draw.SetClip([Drawing.Rectangle]::new(0,0,162,$height))
        $draw.FillRectangle($darkbrush,0,0,162,$height)
        for($i=0;$i -lt 180;$i+=18){$draw.DrawLine($grid,$i,0,$i,$height)}
        for($i=0;$i -lt 320;$i+=18){$draw.DrawLine($grid,0,$i,162,$i)}
        $draw.FillRectangle($darkbrush,14,22,134,122); Mark $draw 33 33 92 $accentBrush
        $font=[Drawing.Font]::new('Segoe UI',22,[Drawing.FontStyle]::Bold,[Drawing.GraphicsUnit]::Pixel)
        $small=[Drawing.Font]::new('Segoe UI',9,[Drawing.FontStyle]::Regular,[Drawing.GraphicsUnit]::Pixel)
        $draw.DrawString('NEXUS',$font,[Drawing.Brushes]::White,18,239)
        $draw.DrawString('LOCAL CAPTURE LIBRARY',$small,$accentBrush,19,270)
        $font.Dispose();$small.Dispose()
    }else{
        $draw.FillRectangle($darkbrush,430,6,43,43); Mark $draw 435.5 11.5 32 $accentBrush
    }
    $canvas.Save((Join-Path $PSScriptRoot "wizard-$kind.bmp"),[Drawing.Imaging.ImageFormat]::Bmp)
    $grid.Dispose();$darkbrush.Dispose();$draw.Dispose();$canvas.Dispose()
}
$accentBrush.Dispose()
