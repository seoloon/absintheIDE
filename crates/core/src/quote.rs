//! A word typed into a shell, quoted for that shell: what the IDE types in a terminal must stay one word, whatever
//! the name (a file, a branch, a script of a cloned project). No process here: only text.

use crate::terminal::launch::ShellKind;

/// PowerShell's single quotes: the ASCII one and U+2018–U+201B (‘ ’ ‚ ‛), each closing a quoted word.
const PWSH_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// `s` as one word for `shell`: plain words stay as they are, anything else is single-quoted (no expansion of `$` or
/// backquotes in any of them). PowerShell doubles each of its quotes, POSIX shells close and reopen around `\'`, fish
/// escapes `\` and `'`. A control character is refused: the line is typed as keystrokes, it would edit the prompt.
pub fn shell_quote_for(shell: ShellKind, s: &str) -> Result<String, String> {
    if let Some(c) = s.chars().find(|&c| c < ' ' || c == '\x7f') {
        return Err(format!("« {} » contient un caractère de contrôle (U+{:04X}) : refusé dans une commande tapée au terminal.", s.escape_debug(), c as u32));
    }
    let ps = matches!(shell, ShellKind::PowerShell);
    // A backslash is a path separator for PowerShell, an escape for the others.
    let plain = |c: char| c.is_ascii_alphanumeric() || "_.:/-=+".contains(c) || (ps && c == '\\');
    if !s.is_empty() && s.chars().all(plain) {
        return Ok(s.to_string());
    }
    let mut out = String::from("'");
    for c in s.chars() {
        match (shell, c) {
            (ShellKind::PowerShell, c) if PWSH_QUOTES.contains(&c) => out.extend([c, c]),
            (ShellKind::Fish, '\'' | '\\') => out.extend(['\\', c]),
            (ShellKind::PowerShell | ShellKind::Fish, c) => out.push(c),
            (_, '\'') => out.push_str(r"'\''"),
            (_, c) => out.push(c),
        }
    }
    out.push('\'');
    Ok(out)
}

/// `s` as one word for the shell the IDE types its lines into (`terminal::default_shell_path`: PowerShell on Windows,
/// the user's login shell elsewhere, fish or pwsh included). Another shell (nu…) gets POSIX quoting: the IDE runs its
/// tasks through `/bin/sh` then (`tasks::shell_command`).
pub fn shell_quote(s: &str) -> Result<String, String> {
    shell_quote_for(ShellKind::of(&crate::terminal::default_shell_path()), s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_shell_gets_one_word() {
        let attack = "x'; calc; '";
        assert_eq!(shell_quote_for(ShellKind::PowerShell, attack).unwrap(), "'x''; calc; '''");
        assert_eq!(shell_quote_for(ShellKind::Bash, attack).unwrap(), r"'x'\''; calc; '\'''");
        assert_eq!(shell_quote_for(ShellKind::Zsh, attack).unwrap(), r"'x'\''; calc; '\'''");
        assert_eq!(shell_quote_for(ShellKind::Fish, attack).unwrap(), r"'x\'; calc; \''");
        // PowerShell closes a quoted word on ’ too (pwsh on macOS as well): doubled; the others keep it as text.
        let typographic = "x’; calc; ‘";
        assert_eq!(shell_quote_for(ShellKind::PowerShell, typographic).unwrap(), "'x’’; calc; ‘‘'");
        assert_eq!(shell_quote_for(ShellKind::Bash, typographic).unwrap(), "'x’; calc; ‘'");
        // `\` is plain in PowerShell, quoted (it escapes) in the others.
        assert_eq!(shell_quote_for(ShellKind::PowerShell, r"a\b").unwrap(), r"a\b");
        assert_eq!(shell_quote_for(ShellKind::Bash, r"a\b").unwrap(), r"'a\b'");
        assert_eq!(shell_quote_for(ShellKind::Fish, r"a\b").unwrap(), r"'a\\b'");
        assert!(shell_quote_for(ShellKind::Bash, "a\nb").is_err() && shell_quote_for(ShellKind::PowerShell, "a\x1bb").is_err());
    }

    /// Lines typed into the default terminal follow its shell, on every platform: pwsh's quoting for pwsh (macOS
    /// included), POSIX for bash, fish's for fish.
    #[test]
    fn the_default_shell_decides() {
        let word = "l'été ’x’ $HOME";
        for (shell, kind) in [("powershell.exe", ShellKind::PowerShell), ("/usr/local/bin/pwsh", ShellKind::PowerShell), ("/bin/bash", ShellKind::Bash), ("/usr/bin/fish", ShellKind::Fish), ("/bin/nu", ShellKind::Other)] {
            assert_eq!(ShellKind::of(std::path::Path::new(shell)), kind, "{shell}");
        }
        assert_eq!(shell_quote_for(ShellKind::PowerShell, word).unwrap(), "'l''été ’’x’’ $HOME'");
        assert_eq!(shell_quote_for(ShellKind::Bash, word).unwrap(), r"'l'\''été ’x’ $HOME'");
        assert_eq!(shell_quote_for(ShellKind::Other, word), shell_quote_for(ShellKind::Bash, word), "POSIX for another shell");
        assert_eq!(shell_quote(word), shell_quote_for(ShellKind::of(&crate::terminal::default_shell_path()), word));
    }
}
