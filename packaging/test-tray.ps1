# Run on an interactive Windows desktop after cargo build --release.
# No profile, real screenshots, clipboard, or startup settings are used.
# Finds only the windows of its own --tray-demo process. The production tray
# does not accept the synthetic quit message.
[CmdletBinding()]
param([string]$Exe = (Join-Path $PSScriptRoot '..\target\release\Nexus.exe'))
$ErrorActionPreference = 'Stop'
$fixtureExe = (Resolve-Path -LiteralPath $Exe).Path
if (-not ('FixtureUI' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class FixtureUI {
 delegate bool EnumCb(IntPtr h, IntPtr l);
 [DllImport("user32.dll")] static extern bool EnumWindows(EnumCb f, IntPtr l);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h,out uint id);
 [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowTextW(IntPtr h,StringBuilder b,int len);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
 [DllImport("user32.dll")] static extern bool PostMessageW(IntPtr h,uint m,IntPtr wp,IntPtr lp);
 public static IntPtr Find(uint pid,string caption,bool visible) {
  IntPtr hit=IntPtr.Zero;
  EnumWindows((h,l)=>{uint w;GetWindowThreadProcessId(h,out w);if(w!=pid)return true;
   var b=new StringBuilder(255);GetWindowTextW(h,b,255);
   if(b.ToString()==caption&& (!visible||IsWindowVisible(h))){hit=h;return false;}return true;
  },IntPtr.Zero);return hit;
 }
 public static bool PostTo(uint pid,IntPtr h,uint m){
 uint w;GetWindowThreadProcessId(h,out w);
 return h!=IntPtr.Zero&&w==pid&&PostMessageW(h,m,IntPtr.Zero,IntPtr.Zero);}
}
'@
}
function Test-NexusTray([switch]$HiddenQuit) {
$p = Start-Process -FilePath $fixtureExe -ArgumentList '--tray-demo' -PassThru
try{
 function MainWin { [FixtureUI]::Find($p.Id,'Nexus',$true) }
 function TrayWin { [FixtureUI]::Find($p.Id,'Nexus private capture controls',$false) }
 function Await([scriptblock]$ok,[string]$what){$timer=[diagnostics.stopwatch]::StartNew();while($timer.Elapsed.TotalSeconds -lt 8){if((& $ok)){Write-Host "PASS $what";return};Start-Sleep -Milliseconds 100};throw "FAILED $what"}
 Await {((MainWin) -ne [IntPtr]::Zero) -and ((TrayWin) -ne [IntPtr]::Zero)} 'owned visible window and native tray control present'
 Start-Sleep -Milliseconds 500
 if(![FixtureUI]::PostTo($p.Id,(MainWin),0x10)){throw 'could not close fixture window'}
 Await {((MainWin) -eq [IntPtr]::Zero) -and !$p.HasExited} 'Close hides fixture without exit'
 if(!$HiddenQuit) {
  if(![FixtureUI]::PostTo($p.Id,(TrayWin),0x801a)){throw 'could not deliver show'}
  Await {((MainWin) -ne [IntPtr]::Zero)} 'Show restores visible GUI'
 }
 if(![FixtureUI]::PostTo($p.Id,(TrayWin),0x801b)){throw 'could not deliver quit'}
 Await {$p.HasExited} 'Quit terminates app process'
 if ($p.ExitCode -ne 0){throw "unexpected exit code $($p.ExitCode)"};Write-Host 'PASS clean exit code zero'
}finally{
 if (!$p.HasExited -and $p.Path -eq $fixtureExe) {
   $p.Kill(); $p.WaitForExit(); Write-Warning 'Stopped only the disposable fixture.'
 }
 $p.Dispose()
}
}
Test-NexusTray
Test-NexusTray -HiddenQuit
