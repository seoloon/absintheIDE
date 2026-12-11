param([string]$after = "", [string]$name = "gpui", [string]$folder = 'D:\DEV\AbsintheIDE\crates\core', [string]$exe = 'debug', [string]$keys = '', [string]$clicks = '', [string]$data = 'D:\DEV\_build\scratch\data', [string]$userprofile = '')
$env:ABSINTHE_GPUI_EXE="D:\DEV\_build\absinthe\$exe\absinthe-gpui.exe"; $env:ABSINTHE_GPUI_OUT='D:\DEV\_build\scratch\out'
. D:\DEV\AbsintheIDE\scripts\test\gpui-driver.ps1
$args0 = if ($folder -eq 'none') { @() } else { @($folder) }
# -userprofile: the profile the app reads `~/.ssh` from (USERPROFILE and HOME), a scratch one for SSH tests.
$envs = @{ ABSINTHE_DATA_DIR=$data }
if ($userprofile) { $envs.USERPROFILE = $userprofile; $envs.HOME = $userprofile }
Start-Ui $args0 $envs
Start-Sleep 3
if ($keys) { Send $keys; Start-Sleep 1 }
# clicks: "x,y;r:x,y;m:x,y;w:x,y,n;t:text" in client pixels (r: right button, m: move only, then wait for tooltips; w: n wheel
# notches down at x,y, up when n < 0; h: the same sideways, right when n > 0; t: types text, {ENTER} etc. as Send does; close: WM_CLOSE;
# d:x1,y1,x2,y2 drags; dc:x,y / tc:x,y double / triple click; u:text types text as characters (WM_CHAR: capitals and
# `/` survive, unlike t:); x:command runs a PowerShell command while the app runs (no `;` in it: put several in a
# script), then waits 1.5 s; s:name takes a capture now (the last one is still -name's)
foreach ($c in ($clicks -split ';' | Where-Object { $_ })) {
  if ($c.StartsWith('x:')) { Invoke-Expression $c.Substring(2) | Out-Null; Start-Sleep -Milliseconds 1500; continue }
  if ($c.StartsWith('s:')) { Shot $c.Substring(2); continue }
  if ($c -eq 'close') { [WN]::PostMessage((Get-UiWindow), 0x10, [IntPtr]0, [IntPtr]0) | Out-Null; Start-Sleep -Milliseconds 900; continue }
  if ($c.StartsWith('u:')) { $h = Get-UiWindow; foreach ($ch in $c.Substring(2).ToCharArray()) { [WN]::PostMessage($h, 0x102, [IntPtr][int]$ch, [IntPtr]1) | Out-Null; Start-Sleep -Milliseconds 25 }; Start-Sleep -Milliseconds 700; continue }
  if ($c.StartsWith('t:')) { Send ($c.Substring(2)); Start-Sleep -Milliseconds 700; continue }
  if ($c.StartsWith('h:')) {
    $v = ($c.Substring(2)) -split ','; $h = Get-UiWindow
    $pt = New-Object PT; $pt.X = [int]$v[0]; $pt.Y = [int]$v[1]; [WN]::ClientToScreen($h, [ref]$pt) | Out-Null
    [WN]::PostMessage($h, 0x200, [IntPtr]0, (MakeLParam ([int]$v[0]) ([int]$v[1]))) | Out-Null; Start-Sleep -Milliseconds 100
    $n = [int]$v[2]; $delta = if ($n -lt 0) { -120 } else { 120 }
    for ($i = 0; $i -lt [math]::Abs($n); $i++) { [WN]::PostMessage($h, 0x20E, [IntPtr](($delta -band 0xFFFF) -shl 16), (MakeLParam $pt.X $pt.Y)) | Out-Null; Start-Sleep -Milliseconds 60 }
    Start-Sleep -Milliseconds 500; continue
  }
  if ($c.StartsWith('w:')) {
    $v = ($c.Substring(2)) -split ','; $h = Get-UiWindow
    $pt = New-Object PT; $pt.X = [int]$v[0]; $pt.Y = [int]$v[1]; [WN]::ClientToScreen($h, [ref]$pt) | Out-Null
    [WN]::PostMessage($h, 0x200, [IntPtr]0, (MakeLParam ([int]$v[0]) ([int]$v[1]))) | Out-Null; Start-Sleep -Milliseconds 100
    $n = [int]$v[2]; $delta = if ($n -lt 0) { 120 } else { -120 }
    for ($i = 0; $i -lt [math]::Abs($n); $i++) { [WN]::PostMessage($h, 0x20A, [IntPtr](($delta -band 0xFFFF) -shl 16), (MakeLParam $pt.X $pt.Y)) | Out-Null; Start-Sleep -Milliseconds 60 }
    Start-Sleep -Milliseconds 500; continue
  }
  if ($c.StartsWith('d:')) {
    # d:x1,y1,x2,y2: left button pressed at x1,y1, moved in 10 steps, released at x2,y2 (a drag selection).
    $v = ($c.Substring(2)) -split ',' | ForEach-Object { [int]$_ }; $h = Get-UiWindow
    [WN]::PostMessage($h, 0x200, [IntPtr]0, (MakeLParam $v[0] $v[1])) | Out-Null; Start-Sleep -Milliseconds 150
    [WN]::PostMessage($h, 0x201, [IntPtr]1, (MakeLParam $v[0] $v[1])) | Out-Null; Start-Sleep -Milliseconds 80
    for ($i = 1; $i -le 10; $i++) {
      $x = $v[0] + ($v[2] - $v[0]) * $i / 10; $y = $v[1] + ($v[3] - $v[1]) * $i / 10
      [WN]::PostMessage($h, 0x200, [IntPtr]1, (MakeLParam ([int]$x) ([int]$y))) | Out-Null; Start-Sleep -Milliseconds 40
    }
    [WN]::PostMessage($h, 0x202, [IntPtr]0, (MakeLParam $v[2] $v[3])) | Out-Null; Start-Sleep -Milliseconds 700; continue
  }
  if ($c -match '^(dc|tc):') {
    # dc:x,y / tc:x,y: a double or triple click.
    $n = if ($c.StartsWith('dc:')) { 2 } else { 3 }; $xy = ($c.Substring(3)) -split ','; $h = Get-UiWindow; $l = MakeLParam ([int]$xy[0]) ([int]$xy[1])
    [WN]::PostMessage($h, 0x200, [IntPtr]0, $l) | Out-Null; Start-Sleep -Milliseconds 150
    for ($i = 0; $i -lt $n; $i++) { [WN]::PostMessage($h, 0x201, [IntPtr]1, $l) | Out-Null; Start-Sleep -Milliseconds 30; [WN]::PostMessage($h, 0x202, [IntPtr]0, $l) | Out-Null; Start-Sleep -Milliseconds 60 }
    Start-Sleep -Milliseconds 700; continue
  }
  $right = $c.StartsWith('r:'); $move = $c.StartsWith('m:'); $xy = ($c -replace '^[rm]:', '') -split ','
  $h = Get-UiWindow; $l = MakeLParam ([int]$xy[0]) ([int]$xy[1])
  [WN]::PostMessage($h, 0x200, [IntPtr]0, $l) | Out-Null; Start-Sleep -Milliseconds 150
  if ($move) { Start-Sleep -Milliseconds 900; continue }
  if ($right) { [WN]::PostMessage($h, 0x204, [IntPtr]2, $l) | Out-Null; Start-Sleep -Milliseconds 80; [WN]::PostMessage($h, 0x205, [IntPtr]0, $l) | Out-Null }
  else { [WN]::PostMessage($h, 0x201, [IntPtr]1, $l) | Out-Null; Start-Sleep -Milliseconds 80; [WN]::PostMessage($h, 0x202, [IntPtr]0, $l) | Out-Null }
  Start-Sleep -Milliseconds 700
}
if ($after) { Send $after; Start-Sleep 2 }
Shot $name
$h = Get-UiWindow; $wr = New-Object RECT; [WN]::GetWindowRect($h, [ref]$wr) | Out-Null; $cr = New-Object RECT; [WN]::GetClientRect($h, [ref]$cr) | Out-Null
$pt = New-Object PT; [WN]::ClientToScreen($h, [ref]$pt) | Out-Null
"client $($cr.R)x$($cr.B) at offset $($pt.X - $wr.L),$($pt.Y - $wr.T)"
Stop-Ui
