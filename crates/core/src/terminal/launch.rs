//! How a terminal's shell starts: with the IDE's integration script (OSC 633 marks, conception phase 3 §7) when the
//! shell is known and « Intégration du shell » is on, else as in Phase 1. No file of the user's is written: the
//! scripts live in `<données>/shell/`, and each one reads the user's own configuration first.

use std::path::{Path, PathBuf};

use portable_pty::CommandBuilder;
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    /// Windows PowerShell 5.1 and pwsh 7.
    PowerShell,
    Bash,
    Zsh,
    Fish,
    Other,
}

impl ShellKind {
    pub fn of(shell: &Path) -> Self {
        match shell.file_stem().map(|s| s.to_string_lossy().to_lowercase()).as_deref() {
            Some("powershell" | "pwsh") => Self::PowerShell,
            Some("bash") => Self::Bash,
            Some("zsh") => Self::Zsh,
            Some("fish") => Self::Fish,
            _ => Self::Other,
        }
    }
}

pub(crate) const POWERSHELL: &str = include_str!("integration/absinthe.ps1");
const BASH: &str = include_str!("integration/absinthe.bash");
const ZSH: &str = include_str!("integration/zshrc");
const FISH: &str = include_str!("integration/absinthe.fish");

/// The scripts read from `<données>/shell/` (PowerShell's goes on its command line).
const FILES: [(&str, &str); 3] = [("absinthe.bash", BASH), ("zsh/.zshrc", ZSH), ("absinthe.fish", FISH)];

/// Writes the scripts into `dir` (`<données>/shell/`), those that differ only.
pub fn install(dir: &Path) -> std::io::Result<()> {
    for (name, text) in FILES {
        let file = dir.join(name);
        if std::fs::read(&file).ok().as_deref() != Some(text.as_bytes()) {
            std::fs::create_dir_all(file.parent().unwrap_or(dir))?;
            std::fs::write(&file, text)?;
        }
    }
    Ok(())
}

/// Windows PowerShell refuses every script by default (`Restricted`): `npm run dev` fails with PSSecurityException
/// because `npm` is `npm.ps1`. The shells the IDE starts accept the machine's own scripts (`RemoteSigned`, for this
/// process only: nothing is written to the user's settings, a downloaded unsigned script is still refused). A policy
/// the user or their organisation set for the process (`PSExecutionPolicyPreference`) is left alone.
pub fn allow_local_scripts(cmd: &mut CommandBuilder) {
    let is_powershell = cmd.get_argv().first().and_then(|a| Path::new(a).file_stem().map(|s| s.to_string_lossy().to_lowercase())).is_some_and(|s| s == "powershell" || s == "pwsh");
    if is_powershell && cfg!(windows) && cmd.get_env("PSExecutionPolicyPreference").is_none() && std::env::var_os("PSExecutionPolicyPreference").is_none() {
        cmd.env("PSExecutionPolicyPreference", "RemoteSigned");
    }
}

/// The terminal the shell is told it runs in: xterm's, which is what the emulator speaks. An app started from the Finder or
/// the Dock has no `TERM` (or `dumb`): zsh then turns its line editor off (arrows do nothing, Backspace types a space).
/// Always set: a `TERM` inherited from the launching terminal (`tmux`, `screen`…) would be wrong here. The project's own
/// environment is applied after, and can still change it.
pub fn identify_terminal(cmd: &mut CommandBuilder) {
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "Absinthe");
}

/// `shell` started in the terminal; with `integration`, reading its script from `dir` (see `install`).
pub fn shell_command(shell: &Path, kind: ShellKind, integration: bool, dir: &Path) -> CommandBuilder {
    let mut cmd = CommandBuilder::new(shell);
    if !integration {
        return cmd;
    }
    match kind {
        ShellKind::PowerShell => {
            cmd.args(["-NoLogo", "-NoExit", "-EncodedCommand", &encoded(POWERSHELL)]);
        }
        ShellKind::Bash => {
            cmd.arg("--init-file");
            cmd.arg(dir.join("absinthe.bash"));
        }
        ShellKind::Zsh => {
            // The IDE's .zshrc gives it back (unset when it was).
            if let Some(theirs) = std::env::var_os("ZDOTDIR") {
                cmd.env("ABSINTHE_USER_ZDOTDIR", theirs);
            }
            cmd.env("ZDOTDIR", dir.join("zsh"));
        }
        ShellKind::Fish => {
            // fish's single quotes: only \\ and \' are escapes.
            let file: PathBuf = dir.join("absinthe.fish");
            let quoted = file.to_string_lossy().replace('\\', "\\\\").replace('\'', "\\'");
            cmd.args(["--init-command", &format!("source '{quoted}'")]);
        }
        ShellKind::Other => {}
    }
    cmd
}

/// A shell offered in « Réglages › Terminal ».
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ShellChoice {
    pub label: String,
    pub path: String,
}

/// The shells offered in « Réglages › Terminal »: the default one first, then those found on this machine.
pub fn shells() -> Vec<ShellChoice> {
    let on_path = |exe: &str| std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(exe)).find(|f| f.is_file());
    let default = super::default_shell_path();
    let name = if cfg!(windows) { "PowerShell".to_string() } else { default.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()) };
    let mut list = vec![(name, default)];
    list.extend(on_path(if cfg!(windows) { "pwsh.exe" } else { "pwsh" }).map(|p| ("PowerShell 7".to_string(), p)));
    if cfg!(windows) {
        // Git's own bash (`Git/cmd/git.exe` → `Git/bin/bash.exe`), never WSL's `bash.exe`.
        let beside_git = on_path("git.exe").and_then(|g| Some(g.parent()?.parent()?.join("bin").join("bash.exe")));
        let program_files = std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Git").join("bin").join("bash.exe"));
        list.extend([beside_git, program_files].into_iter().flatten().find(|b| b.is_file()).map(|b| ("Git Bash".to_string(), b)));
    }
    list.into_iter().map(|(label, path)| ShellChoice { label, path: path.to_string_lossy().into_owned() }).collect()
}

/// `script` for PowerShell's `-EncodedCommand`: base64 of its UTF-16LE.
pub(crate) fn encoded(script: &str) -> String {
    base64(&script.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>())
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, &b)| acc | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_always_knows_its_terminal() {
        let mut cmd = CommandBuilder::new("/bin/zsh");
        cmd.env("TERM", "dumb");
        identify_terminal(&mut cmd);
        assert_eq!(cmd.get_env("TERM").and_then(|v| v.to_str()), Some("xterm-256color"));
        assert_eq!(cmd.get_env("COLORTERM").and_then(|v| v.to_str()), Some("truecolor"));
    }

    fn argv(cmd: &CommandBuilder) -> Vec<String> {
        cmd.get_argv().iter().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    fn base64_decode(s: &str) -> Vec<u8> {
        let val = |c: u8| "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".bytes().position(|x| x == c).unwrap() as u32;
        s.as_bytes()
            .chunks(4)
            .flat_map(|q| {
                let n = q.iter().filter(|&&c| c != b'=').count();
                let v = q.iter().filter(|&&c| c != b'=').fold(0, |acc, &c| (acc << 6) | val(c)) << (6 * (4 - n));
                v.to_be_bytes()[1..n].to_vec()
            })
            .collect()
    }

    #[cfg(windows)]
    #[test]
    fn powershell_accepts_local_scripts_for_its_process_only() {
        let mut ps = CommandBuilder::new("C:/Windows/System32/WindowsPowerShell/v1.0/powershell.exe");
        let inherited = std::env::var("PSExecutionPolicyPreference").ok();
        allow_local_scripts(&mut ps);
        // The environment's own choice (here or in the CI) wins; without one, RemoteSigned.
        assert_eq!(ps.get_env("PSExecutionPolicyPreference").and_then(|v| v.to_str()).map(String::from), Some(inherited.unwrap_or_else(|| "RemoteSigned".into())));
        let mut other = CommandBuilder::new("bash.exe");
        allow_local_scripts(&mut other);
        assert_eq!(other.get_env("PSExecutionPolicyPreference").and_then(|v| v.to_str()).map(String::from), std::env::var("PSExecutionPolicyPreference").ok(), "a shell that is not PowerShell gets nothing added");
    }

    #[test]
    fn powershell_args_use_encoded_command() {
        let dir = Path::new("/data/shell");
        for exe in ["powershell.exe", "C:/Program Files/PowerShell/7/pwsh.exe"] {
            assert_eq!(ShellKind::of(Path::new(exe)), ShellKind::PowerShell);
            let args = argv(&shell_command(Path::new(exe), ShellKind::PowerShell, true, dir));
            // A script file (`-File`, `. script.ps1`) would be refused by the default `Restricted` policy.
            assert_eq!(args[..4], [exe, "-NoLogo", "-NoExit", "-EncodedCommand"]);
            assert_eq!(args.len(), 5);
            let utf16: Vec<u16> = base64_decode(&args[4]).chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            assert_eq!(String::from_utf16(&utf16).unwrap(), POWERSHELL, "UTF-16LE, base64");
            // Phase 1: the shell alone.
            assert_eq!(argv(&shell_command(Path::new(exe), ShellKind::PowerShell, false, dir)), [exe]);
        }
        assert!(POWERSHELL.contains("$function:prompt") && POWERSHELL.contains("Set-PSReadLineKeyHandler -Chord Enter"), "wraps the prompt, binds Enter");
        assert!(!POWERSHELL.contains("$PROFILE"), "the user's profile is loaded by PowerShell itself, never touched");
    }

    #[test]
    fn bash_init_file_sources_user_rc() {
        let dir = Path::new("/data/shell");
        let args = argv(&shell_command(Path::new("/bin/bash"), ShellKind::Bash, true, dir));
        assert_eq!(args, ["/bin/bash".to_string(), "--init-file".into(), dir.join("absinthe.bash").to_string_lossy().into_owned()]);
        let code: Vec<&str> = BASH.lines().filter(|l| !l.starts_with('#')).take(3).collect();
        assert_eq!(code, ["__absinthe_nonce=$ABSINTHE_NONCE; unset ABSINTHE_NONCE", "if [[ $OSTYPE == msys ]]; then CHERE_INVOKING=1; . /etc/profile; fi", "if [ -r ~/.bashrc ]; then . ~/.bashrc; fi"], "the user's ~/.bashrc first (the nonce hidden from it)");
        assert_eq!(argv(&shell_command(Path::new("/bin/bash"), ShellKind::Bash, false, dir)), ["/bin/bash"]);
        assert_eq!(ShellKind::of(Path::new("C:/Program Files/Git/bin/bash.exe")), ShellKind::Bash);
    }

    /// A PROMPT_COMMAND array (bash 5.1): every element runs before our marks, none after.
    #[test]
    fn bash_prompt_command_array_is_kept() {
        let bash = if cfg!(windows) { PathBuf::from(r"C:\Program Files\Git\bin\bash.exe") } else { PathBuf::from("/bin/bash") };
        if !bash.is_file() {
            eprintln!("bash absent: test skipped");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        install(dir.path()).unwrap();
        let script = dir.path().join("absinthe.bash").to_string_lossy().replace('\\', "/");
        let probe = format!("HOME=/nonexistent; PROMPT_COMMAND=('echo one' 'echo two'); source '{script}'; declare -p PROMPT_COMMAND; eval \"$__absinthe_user_prompt_command\"");
        let out = std::process::Command::new(&bash).args(["--norc", "-c", &probe]).output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        assert!(out.contains("declare -- PROMPT_COMMAND=\"__absinthe_status;"), "one string again: {out}");
        assert!(out.contains("one\ntwo\n"), "both elements kept: {out}");
    }

    #[test]
    fn zsh_zdotdir_is_restored() {
        let dir = Path::new("/data/shell");
        let cmd = shell_command(Path::new("/bin/zsh"), ShellKind::Zsh, true, dir);
        assert_eq!(argv(&cmd), ["/bin/zsh"]);
        assert_eq!(cmd.get_env("ZDOTDIR"), Some(dir.join("zsh").as_os_str()), "zsh reads the IDE's .zshrc");
        assert_eq!(FILES.iter().find(|f| f.1 == ZSH).unwrap().0, "zsh/.zshrc");
        // Before anything else: the user's ZDOTDIR back (or none), then their files.
        let restore = ZSH.find("unset ZDOTDIR").unwrap();
        let theirs = ZSH.find("source \"${ZDOTDIR:-$HOME}/.zshrc\"").unwrap();
        assert!(restore < theirs);
        // macOS's /etc/zshrc already set HISTFILE inside the IDE's folder: the user's history file comes back
        // before their files are read (only when it points there: no history file where the user had none).
        let histfile = ZSH.find("HISTFILE=${ZDOTDIR:-$HOME}/.zsh_history").expect("HISTFILE restored");
        assert!(restore < histfile && histfile < ZSH.find("/.zshenv\"").unwrap(), "after ZDOTDIR, before the user's files");
        assert!(ZSH[..histfile].contains("[[ $HISTFILE == \"$__absinthe_zdotdir/.zsh_history\" ]]"), "only the IDE's history file is replaced");
        let code: Vec<&str> = ZSH.lines().filter(|l| !l.starts_with('#')).take(2).collect();
        assert_eq!(code, ["__absinthe_zdotdir=$ZDOTDIR", "if [[ -n ${ABSINTHE_USER_ZDOTDIR+set} ]]; then"], "ZDOTDIR given back first");
        assert!(shell_command(Path::new("/bin/zsh"), ShellKind::Zsh, false, dir).get_env("ZDOTDIR").is_none_or(|z| z != dir.join("zsh").as_os_str()));
    }

    #[test]
    fn fish_init_command_sources_script() {
        let dir = Path::new("/data/it's");
        let args = argv(&shell_command(Path::new("/usr/bin/fish"), ShellKind::Fish, true, dir));
        let file = dir.join("absinthe.fish").to_string_lossy().replace('\\', "\\\\").replace('\'', "\\'");
        assert_eq!(args, ["/usr/bin/fish".to_string(), "--init-command".into(), format!("source '{file}'")]);
        assert_eq!(argv(&shell_command(Path::new("/usr/bin/fish"), ShellKind::Fish, false, dir)), ["/usr/bin/fish"]);
        // Unknown shell: as in Phase 1.
        assert_eq!(argv(&shell_command(Path::new("/bin/nu"), ShellKind::of(Path::new("/bin/nu")), true, dir)), ["/bin/nu"]);
    }

    #[test]
    fn shells_start_with_the_default() {
        let list = shells();
        assert_eq!(Path::new(&list[0].path), super::super::default_shell_path());
        assert!(list[1..].iter().all(|s| Path::new(&s.path).is_file()), "{list:?}");
        // The Store's aliases hold WSL's `bash.exe`, but also a legitimate PowerShell 7.
        let wsl = |p: &str| p.to_lowercase().ends_with("bash.exe") && (p.to_lowercase().contains("windowsapps") || p.to_lowercase().contains("system32"));
        assert!(!list.iter().any(|s| wsl(&s.path)), "never WSL's bash: {list:?}");
    }

    #[test]
    fn scripts_are_installed_when_they_differ() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path()).unwrap();
        for (name, text) in FILES {
            assert_eq!(std::fs::read_to_string(dir.path().join(name)).unwrap(), text);
            // A Windows checkout must not turn them to CRLF (`.gitattributes`): bash would read `\r` in every line.
            assert!(!text.contains('\r'), "{name} has CRLF line ends");
        }
        let file = dir.path().join("absinthe.bash");
        std::fs::write(&file, "old").unwrap();
        install(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), BASH, "an older script is replaced");
    }
}
