# Phase 7c: driver for the GPUI app (replaces the CDP method of the Tauri app, docs/migration-gpui.md).
# Usage: . scripts\test\gpui-driver.ps1; Start-Ui @('<folder>') @{ ABSINTHE_DATA_DIR = '<scratch>' }; Click 296 17; Send 'text{ENTER}'; Shot 'name'; Stop-Ui
# Driver for the GPUI app. Everything goes to the app's OWN window handle: clicks and keys are posted as window
# messages, the capture is the window's own rendering (PrintWindow). Nothing touches the desktop or other windows.
Add-Type @"
using System; using System.Runtime.InteropServices;
public struct RECT { public int L,T,R,B; }
public struct PT { public int X, Y; }
public class WN {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref PT p);
  [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr hdc, uint flags);
  [DllImport("user32.dll")] public static extern short VkKeyScan(char c);
  [DllImport("user32.dll")] public static extern uint MapVirtualKey(uint code, uint type);
}
"@
Add-Type -AssemblyName System.Drawing
# Set ABSINTHE_GPUI_EXE to the built `absinthe-gpui.exe` and ABSINTHE_GPUI_OUT to a folder for captures (never inside the repo).
$script:exe = $env:ABSINTHE_GPUI_EXE
$script:out = $env:ABSINTHE_GPUI_OUT
if (-not $script:exe -or -not $script:out) { throw 'set ABSINTHE_GPUI_EXE and ABSINTHE_GPUI_OUT' }
New-Item -ItemType Directory -Force $script:out | Out-Null
function Start-Ui([string[]]$ArgList = @(), [hashtable]$Env = @{}) {
  foreach ($k in $Env.Keys) { Set-Item "env:$k" $Env[$k] }
  $err = "$script:out\stderr.txt"; Remove-Item $err -ErrorAction SilentlyContinue
  $script:p = if ($ArgList.Count) { Start-Process $script:exe -ArgumentList $ArgList -PassThru -RedirectStandardError $err } else { Start-Process $script:exe -PassThru -RedirectStandardError $err }
  Start-Sleep 3; $script:p.Refresh()
}
function Get-UiWindow {
  $script:p.Refresh()
  if ($script:p.HasExited) { return [IntPtr]::Zero }
  $h = $script:p.MainWindowHandle
  if ($h -ne [IntPtr]::Zero -and [WN]::IsWindowVisible($h)) { return $h } else { return [IntPtr]::Zero }
}
function MakeLParam([int]$x, [int]$y) { [IntPtr](($y -shl 16) -bor ($x -band 0xFFFF)) }
# x, y are in the same pixels as a capture of the window (its top-left is 0,0)
function Click($x, $y) {
  $h = Get-UiWindow; if ($h -eq [IntPtr]::Zero) { "SKIPPED click: the app has no window"; return }
  $wr = New-Object RECT; [WN]::GetWindowRect($h, [ref]$wr) | Out-Null
  $pt = New-Object PT; [WN]::ClientToScreen($h, [ref]$pt) | Out-Null
  $cx = $x - ($pt.X - $wr.L); $cy = $y - ($pt.Y - $wr.T)
  [WN]::PostMessage($h, 0x200, [IntPtr]0, (MakeLParam $cx $cy)) | Out-Null; Start-Sleep -Milliseconds 150   # WM_MOUSEMOVE
  [WN]::PostMessage($h, 0x201, [IntPtr]1, (MakeLParam $cx $cy)) | Out-Null; Start-Sleep -Milliseconds 80    # WM_LBUTTONDOWN
  [WN]::PostMessage($h, 0x202, [IntPtr]0, (MakeLParam $cx $cy)) | Out-Null; Start-Sleep -Milliseconds 700   # WM_LBUTTONUP
}
$script:vk = @{ ENTER = 0x0D; TAB = 0x09; ESC = 0x1B; BACKSPACE = 0x08; UP = 0x26; DOWN = 0x28; LEFT = 0x25; RIGHT = 0x27; HOME = 0x24; END = 0x23; DELETE = 0x2E }
# Text is typed char by char (WM_CHAR); {NAME} is a key press (WM_KEYDOWN/UP).
function Send([string]$text) {
  $h = Get-UiWindow; if ($h -eq [IntPtr]::Zero) { "SKIPPED keys: the app has no window"; return }
  $i = 0
  while ($i -lt $text.Length) {
    if ($text[$i] -eq '{' -and $text.IndexOf('}', $i) -gt $i) {
      $name = $text.Substring($i + 1, $text.IndexOf('}', $i) - $i - 1); $i = $text.IndexOf('}', $i) + 1
      $code = $script:vk[$name]
      [WN]::PostMessage($h, 0x100, [IntPtr]$code, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 30
      if ($name -eq 'ENTER') { [WN]::PostMessage($h, 0x102, [IntPtr]13, [IntPtr]1) | Out-Null }
      [WN]::PostMessage($h, 0x101, [IntPtr]$code, [IntPtr]1) | Out-Null
    } else {
      # A real key press: key down, the character it makes, key up.
      $c = [char]$text[$i]; $vk = [WN]::VkKeyScan($c) -band 0xFF; $sc = [WN]::MapVirtualKey([uint32]$vk, 0); $lp = [IntPtr](1 -bor ($sc -shl 16))
      [WN]::PostMessage($h, 0x100, [IntPtr]$vk, $lp) | Out-Null
      [WN]::PostMessage($h, 0x102, [IntPtr][int]$c, $lp) | Out-Null
      [WN]::PostMessage($h, 0x101, [IntPtr]$vk, [IntPtr](1 -bor ($sc -shl 16) -bor 0xC0000000)) | Out-Null; $i++
    }
    Start-Sleep -Milliseconds 25
  }
  Start-Sleep -Milliseconds 500
}
function Shot($name) {
  $h = Get-UiWindow; if ($h -eq [IntPtr]::Zero) { "NO CAPTURE: the app has no window"; return }
  $r = New-Object RECT; [WN]::GetWindowRect($h, [ref]$r) | Out-Null
  $w = $r.R - $r.L; $hh = $r.B - $r.T
  $b = New-Object System.Drawing.Bitmap $w, $hh; $g = [System.Drawing.Graphics]::FromImage($b); $dc = $g.GetHdc()
  $ok = [WN]::PrintWindow($h, $dc, 2); $g.ReleaseHdc($dc)
  $b.Save("$script:out\$name.png"); "$script:out\$name.png (PrintWindow=$ok)"
}
function Stop-Ui { if ($script:p -and -not $script:p.HasExited) { taskkill /T /F /PID $script:p.Id | Out-Null } }
