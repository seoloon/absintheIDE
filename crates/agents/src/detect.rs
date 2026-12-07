//! Is an agent installed, which version, is it signed in (conception §2.3). Each command is the agent's own
//! (`claude --version`, `claude auth status`), run without a console window and stopped after 10 s.

use absinthe_i18n::tr;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use serde::Serialize;

use crate::spec::{AgentSpec, AuthCheck};

pub const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Detection {
    Missing,
    Installed { version: Option<String>, path: PathBuf },
    NeedsAuth { version: Option<String>, path: PathBuf, login: Vec<String> },
    Broken { message: String },
}

/// Where the IDE's npm prefix (`<data>/agents/npm`, « Installer pour AbsintheIDE ») puts programs.
pub fn ide_bin(prefix: &Path) -> PathBuf {
    if cfg!(windows) { prefix.to_path_buf() } else { prefix.join("bin") }
}

/// `name` (a path, or a program of `path_env` — the IDE's `PATH` when `None` — then of the IDE's npm prefix), with
/// `PATHEXT` on Windows: npm agents are `codex.cmd` shims there.
pub fn find_program(name: &str, path_env: Option<&OsStr>, ide_prefix: Option<&Path>) -> Option<PathBuf> {
    let as_path = Path::new(name);
    if as_path.components().count() > 1 {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    let path = path_env.map(OsString::from).or_else(|| std::env::var_os("PATH")).unwrap_or_default();
    absinthe_project::detect::which_in(name, &path).or_else(|| absinthe_project::detect::which_in(name, ide_bin(ide_prefix?).as_os_str()))
}

/// The version in `stdout`: `version_regex` (its first group if it has one), or the first `x.y.z`.
pub fn parse_version(spec: &AgentSpec, stdout: &str) -> Option<String> {
    let re = regex::Regex::new(spec.version_regex.as_deref().unwrap_or(r"\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?")).ok()?;
    let caps = re.captures(stdout)?;
    Some(caps.get(1).or_else(|| caps.get(0))?.as_str().to_string())
}

/// `command` (program then arguments), its output, or why it could not give one.
async fn run(command: &[String], path_env: Option<&OsStr>, ide_prefix: Option<&Path>) -> Result<Output, String> {
    let (name, args) = command.split_first().ok_or(tr!("rs.agents.detect.empty_command"))?;
    let program = find_program(name, path_env, ide_prefix).ok_or_else(|| tr!("rs.agents.detect.was_not_found", name = name))?;
    let mut cmd = absinthe_core::process::command(&program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(path) = path_env {
        cmd.env("PATH", path);
    }
    let shown = command.join(" ");
    let child = cmd.spawn().map_err(|e| tr!("rs.agents.detect.does_not_start", shown = shown, e = e))?;
    // Dropped with the future on a timeout: the job ends what the command started (a `.cmd` shim's Node).
    let _job = absinthe_core::process::hold(&child);
    match tokio::time::timeout(TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(e)) => Err(format!("« {shown} » : {e}")),
        Err(_) => Err(tr!("rs.agents.detect.did_not_answer_within_s", shown = shown, a0 = TIMEOUT.as_secs())),
    }
}

fn signed_in(check: &AuthCheck, out: &Output) -> bool {
    out.status.success()
        && match check {
            AuthCheck::ExitZero => true,
            AuthCheck::JsonField(field) => {
                serde_json::from_slice::<serde_json::Value>(&out.stdout).ok().and_then(|v| v.get(field)?.as_bool()) == Some(true)
            }
        }
}

fn last_line(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string()
}

/// `spec`'s agent on this machine. `path_env`: the `PATH` its commands see (`None`: the IDE's).
pub async fn detect(spec: &AgentSpec, path_env: Option<&OsStr>, ide_prefix: Option<&Path>) -> Detection {
    let Some(program) = spec.program() else {
        return Detection::Broken { message: tr!("rs.agents.detect.unknown_agent_program_neither_command").into() };
    };
    let Some(path) = find_program(program, path_env, ide_prefix) else { return Detection::Missing };
    let version = match &spec.version_command {
        None => None,
        Some(command) => match run(command, path_env, ide_prefix).await {
            Err(message) => return Detection::Broken { message },
            Ok(out) if !out.status.success() => {
                return Detection::Broken { message: tr!("rs.agents.detect.failed", a0 = command.join(" "), a1 = out.status, a2 = last_line(&out.stderr)) };
            }
            Ok(out) => match parse_version(spec, &String::from_utf8_lossy(&out.stdout)) {
                Some(v) => Some(v),
                None => return Detection::Broken { message: tr!("rs.agents.detect.unreadable_version", a0 = last_line(&out.stdout)) },
            },
        },
    };
    if let Some(auth) = &spec.auth {
        match run(&auth.command, path_env, ide_prefix).await {
            Err(message) => return Detection::Broken { message },
            Ok(out) if !signed_in(&auth.logged_in, &out) => {
                return Detection::NeedsAuth { version, path, login: spec.login_command.clone().unwrap_or_default() };
            }
            Ok(_) => {}
        }
    }
    Detection::Installed { version, path }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{load_specs, BUILTIN};

    #[test]
    fn parses_versions() {
        let specs = load_specs(BUILTIN, None).unwrap();
        let spec = |id: &str| specs.iter().find(|s| s.id == id).unwrap();
        // Real: `claude --version` on this machine (2026-12-04, then 2026-12-05 after an auto-update).
        assert_eq!(parse_version(spec("claude-code"), "2.1.335 (Claude Code)\n").as_deref(), Some("2.1.335"));
        assert_eq!(parse_version(spec("claude-code"), "2.1.337 (Claude Code)\r\n").as_deref(), Some("2.1.337"));
        // Not installed here (preflight F17), so not real runs: the formats are copied from sources.
        // Codex: `codex-cli X.Y.Z` (clap's `--version`), https://www.simplified.guide/codex/version-check (example
        // `codex-cli 0.139.0`); 0.174.0 is the npm registry's latest @openai/codex on 2026-12-05.
        assert_eq!(parse_version(spec("codex"), "codex-cli 0.174.0\n").as_deref(), Some("0.174.0"));
        // Gemini CLI: yargs `.version(await getVersion())` (the package.json version, printed bare),
        // https://github.com/google-gemini/gemini-cli/blob/main/packages/cli/src/config/config.ts (~line 513, read
        // 2026-12-05); 0.72.0 is https://registry.npmjs.org/@google/gemini-cli/latest on 2026-12-05.
        assert_eq!(parse_version(spec("gemini"), "0.72.0\n").as_deref(), Some("0.72.0"));
        // OpenCode: no doc or source found showing the output (https://opencode.ai/docs/cli/ does not cover
        // `--version`; the CLI entry file was not readable on GitHub on 2026-12-05). 2.4.5 is
        // https://registry.npmjs.org/@opencode/cli/latest on 2026-12-05. Assumed bare; a prefixed form parses too.
        assert_eq!(parse_version(spec("opencode"), "2.4.5\n").as_deref(), Some("2.4.5"));
        assert_eq!(parse_version(spec("opencode"), "opencode 2.4.5\n").as_deref(), Some("2.4.5"));
        // Pre-releases keep their suffix; no version at all is `None`.
        assert_eq!(parse_version(spec("gemini"), "0.73.0-nightly.20261204\n").as_deref(), Some("0.73.0-nightly.20261204"));
        assert_eq!(parse_version(spec("gemini"), "command not found"), None);
        // A custom regex's first group wins.
        let mut custom = spec("gemini").clone();
        custom.version_regex = Some(r"v(\d+\.\d+)".into());
        assert_eq!(parse_version(&custom, "agent v3.1 build 7").as_deref(), Some("3.1"));
    }
}
