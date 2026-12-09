param([string]$after = "", [string]$name = "gpui", [string]$folder = 'D:\DEV\AbsintheIDE\crates\core', [string]$exe = 'debug', [string]$keys = '', [string]$clicks = '')
$env:ABSINTHE_GPUI_EXE="D:\DEV\_build\absinthe\$exe\absinthe-gpui.exe"; $env:ABSINTHE_GPUI_OUT='D:\DEV\_build\scratch\out'
. D:\DEV\AbsintheIDE\scripts\test\gpui-driver.ps1
$args0 = if ($folder -eq 'none') { @() } else { @($folder) }
Start-Ui $args0 @{ ABSINTHE_DATA_DIR='D:\DEV\_build\scratch\data' }
Start-Sleep 3
if ($keys) { Send $keys; Start-Sleep 1 }
# clicks: "x,y;r:x,y;m:x,y" in client pixels (r: right button, m: move only, then wait for tooltips)
foreach ($c in ($clicks -split ';' | Where-Object { $_ })) {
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
