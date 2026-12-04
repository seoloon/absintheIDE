# AbsintheIDE : intégration du shell (marques OSC 633, conception phase 3 §7). Passé par -EncodedCommand, que la
# stratégie d'exécution Restricted permet ; lu après le profil de l'utilisateur, qui n'est pas modifié : sa fonction
# prompt est enveloppée, sa touche Entrée garde son action.

$global:__AbsinthePrompt = if ($function:prompt) { $function:prompt } else { { "PS $PWD> " } }
$global:__AbsintheRan = $false
# The terminal's secret (B and E marks carry it), kept from the commands this shell runs.
$global:__AbsintheNonce = $env:ABSINTHE_NONCE
Remove-Item Env:ABSINTHE_NONCE -ErrorAction Ignore

# The UTF-8 bytes of \, ; control and non-ASCII characters as \xHH: the IDE decodes them, it never runs them.
# ([Console]::Write would turn non-ASCII characters into the OEM code page's.)
function global:__AbsintheEscape([string]$s) {
    $out = New-Object System.Text.StringBuilder
    foreach ($b in [System.Text.Encoding]::UTF8.GetBytes($s)) {
        if ($b -lt 0x20 -or $b -ge 0x7f -or $b -eq 0x5c -or $b -eq 0x3b) { [void]$out.Append(('\x{0:x2}' -f $b)) } else { [void]$out.Append([char]$b) }
    }
    $out.ToString()
}

function global:prompt {
    $ok = $?
    $e = [char]27; $a = [char]7
    $marks = ''
    if ($global:__AbsintheRan) {
        $code = if ($ok) { 0 } elseif ($global:LASTEXITCODE) { $global:LASTEXITCODE } else { 1 }
        $marks += "$e]633;D;$code$a"
        $global:__AbsintheRan = $false
    }
    if ($PWD.Provider.Name -eq 'FileSystem') { $marks += "$e]633;P;Cwd=$(__AbsintheEscape $PWD.ProviderPath)$a" }
    $userPrompt = $global:__AbsinthePrompt
    # The user's prompt sees the last command's failure in $? as before (oh-my-posh, starship show it).
    if (-not $ok) { Write-Error 'absinthe' -ErrorAction Ignore }
    $user = -join (& $userPrompt)
    # B (typed input) only when a C will end it: our Enter handler, or a prompt that marks itself (its own handler).
    # Otherwise the shell stays at its prompt: nothing is offered while a command reads keys.
    $marked = $user.Contains("$e]133;B") -or $user.Contains("$e]633;B")
    $typing = if ($global:__AbsintheEnter -or $marked) { "$e]633;B;$global:__AbsintheNonce$a" } else { '' }
    "$marks$e]633;A$a$user$typing"
}

if (Get-Module PSReadLine) {
    try {
        $enter = (Get-PSReadLineKeyHandler | Where-Object { $_.Key -eq 'Enter' } | Select-Object -First 1).Function
        if (-not $enter) { $enter = 'AcceptLine' }
        # A handler of the user's own (a script block) is left as it is: no C and E marks then.
        if ([Microsoft.PowerShell.PSConsoleReadLine].GetMethod($enter)) {
            $global:__AbsintheEnter = $enter
            Set-PSReadLineKeyHandler -Chord Enter -ScriptBlock {
                $line = $null; $cursor = $null; $errors = $null
                [Microsoft.PowerShell.PSConsoleReadLine]::GetBufferState([ref]$line, [ref]$cursor)
                [void][System.Management.Automation.Language.Parser]::ParseInput($line, [ref]$null, [ref]$errors)
                # An unfinished line (an open brace) goes on to the next line: nothing runs yet.
                if ($line.Trim() -and -not ($errors | Where-Object { $_.IncompleteInput })) {
                    [Console]::Write("$([char]27)]633;E;$(__AbsintheEscape $line);$global:__AbsintheNonce$([char]7)$([char]27)]633;C$([char]7)")
                    $global:__AbsintheRan = $true
                }
                [Microsoft.PowerShell.PSConsoleReadLine]::($global:__AbsintheEnter)()
            }
        }
    } catch {}
}
