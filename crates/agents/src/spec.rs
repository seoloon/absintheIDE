//! The agents table (conception §2.3): how to launch each agent in ACP, detect it, sign in, install and update it.
//! Data, not code: shipped in `agents.toml`, overridden by the user's `<config>/agents.toml`.

use absinthe_i18n::tr;
use std::ops::Range;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The table shipped with the IDE.
pub const BUILTIN: &str = include_str!("../agents.toml");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AgentSpec {
    pub id: String,
    pub name: String,
    /// Two letters shown on the sessions (`CC`, `CX`…). Default: the first two of `name`.
    #[serde(default)]
    pub badge: String,
    pub launch: Launch,
    /// Prints the version; its first word is the agent's program.
    pub version_command: Option<Vec<String>>,
    /// Where the version is in that output (first group if any). Default: the first `x.y.z`.
    pub version_regex: Option<String>,
    pub auth: Option<AuthSpec>,
    pub login_command: Option<Vec<String>>,
    #[serde(default)]
    pub install: Vec<InstallMethod>,
    /// Empty: the install methods also update.
    #[serde(default)]
    pub update: Vec<InstallMethod>,
    /// Package whose latest version the registry gives (« À jour »).
    pub npm_package: Option<String>,
    /// API key variables the agent accepts (given to its process only, conception §8).
    #[serde(default)]
    pub api_key_env: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Launch {
    /// The agent speaks ACP itself (`opencode acp`).
    Native {
        command: String,
        #[serde(default)]
        args: Vec<String>,
    },
    /// An IDE module (`<data>/servers/<module>`, npm `package` run by the shipped Node) that drives the user's agent,
    /// whose program `agent_env` names.
    Adapter {
        module: String,
        package: String,
        #[serde(default)]
        args: Vec<String>,
        agent_env: Option<String>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct AuthSpec {
    pub command: Vec<String>,
    pub logged_in: AuthCheck,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum AuthCheck {
    /// Exit code 0 means signed in.
    ExitZero,
    /// Exit code 0 and this field `true` in the JSON printed.
    JsonField(String),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct InstallMethod {
    pub os: Os,
    /// The visible terminal's shell: these lines are written for it (`irm … | iex` is PowerShell only).
    pub shell: InstallShell,
    pub scope: Scope,
    pub label: String,
    pub command: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Windows,
    Macos,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InstallShell {
    Powershell,
    Bash,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// The user's system (their npm, their installer).
    System,
    /// The IDE's npm prefix `<data>/agents/npm`, with the shipped Node.
    Ide,
}

impl AgentSpec {
    /// The agent's own program: what is looked for to detect it, and what an adapter is told to drive.
    pub fn program(&self) -> Option<&str> {
        match &self.launch {
            Launch::Native { command, .. } => Some(command),
            Launch::Adapter { .. } => self.version_command.as_ref()?.first().map(String::as_str),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpecError {
    /// « livrée » or « utilisateur ».
    pub table: &'static str,
    pub line: Option<usize>,
    pub message: String,
}

impl std::fmt::Display for SpecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(line) => write!(f, "{}", tr!("rs.agents.spec_line", table = self.table, line = line, message = self.message)),
            None => write!(f, "agents.toml ({}) : {}", self.table, self.message),
        }
    }
}

impl std::error::Error for SpecError {}

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    agent: Vec<toml::Spanned<toml::Table>>,
}

/// An entry as merged so far, with where its last part was written (for the errors).
struct Entry {
    table: toml::Table,
    from: &'static str,
    line: usize,
}

fn line_of(text: &str, span: Option<Range<usize>>) -> Option<usize> {
    span.map(|s| text[..s.start.min(text.len())].matches('\n').count() + 1)
}

/// The shipped table, then the user's: an entry with a known `id` replaces the keys it gives, another adds an agent.
pub fn load_specs(builtin: &str, user: Option<&str>) -> Result<Vec<AgentSpec>, SpecError> {
    let mut entries: Vec<Entry> = Vec::new();
    for (text, from) in [(Some(builtin), tr!("rs.agents.spec.shipped")), (user, tr!("rs.agents.user_table"))] {
        let Some(text) = text else { continue };
        let file: File = toml::from_str(text).map_err(|e| SpecError { table: from, line: line_of(text, e.span()), message: e.message().to_string() })?;
        for spanned in file.agent {
            let line = line_of(text, Some(spanned.span())).unwrap_or(1);
            let table = spanned.into_inner();
            let Some(id) = table.get("id").and_then(toml::Value::as_str).map(str::to_string) else {
                return Err(SpecError { table: from, line: Some(line), message: tr!("rs.agents.spec.agent_without_id").into() });
            };
            match entries.iter_mut().find(|e| e.table.get("id").and_then(toml::Value::as_str) == Some(&id)) {
                Some(e) => {
                    e.table.extend(table);
                    (e.from, e.line) = (from, line);
                }
                None => entries.push(Entry { table, from, line }),
            }
        }
    }
    entries
        .into_iter()
        .map(|e| {
            let err = |message: String| SpecError { table: e.from, line: Some(e.line), message };
            let mut spec: AgentSpec = toml::Value::Table(e.table).try_into().map_err(|x: toml::de::Error| err(x.message().to_string()))?;
            if let Some(re) = &spec.version_regex {
                regex::Regex::new(re).map_err(|x| err(tr!("rs.agents.spec.invalid_version_regex", x = x)))?;
            }
            if spec.badge.is_empty() {
                spec.badge = spec.name.chars().filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase();
            }
            Ok(spec)
        })
        .collect()
}

impl InstallMethod {
    /// The line typed in the visible terminal: an `ide` method installs into the IDE's npm prefix (quoted for its shell).
    pub fn typed(&self, ide_prefix: &Path) -> String {
        match self.scope {
            Scope::System => self.command.clone(),
            Scope::Ide => {
                let prefix = ide_prefix.display().to_string();
                let quoted = match self.shell {
                    InstallShell::Powershell => format!("'{}'", prefix.replace('\'', "''")),
                    InstallShell::Bash => format!("'{}'", prefix.replace('\'', "'\\''")),
                };
                let line = self.command.replacen("npm install -g", &format!("npm install -g --prefix {quoted}"), 1);
                // Another spelling (`npm i -g`, `--global`): npm takes the prefix anywhere, so it is added at the end.
                if line == self.command { format!("{line} --prefix {quoted}") } else { line }
            }
        }
    }
}

/// A command given as words, as one line for a shell: words with a space or a quote are quoted.
// shortcut: PowerShell syntax assumed on Windows (cmd.exe would not read `&` that way); pass the terminal's shell when it is known.
pub fn shell_line(words: &[String]) -> String {
    let quote = |w: &String| w.is_empty() || w.contains([' ', '\t', '"', '\'', '$', '`', '%', '&', ';', '(', ')']);
    let line = words.iter().map(|w| if quote(w) { format!("'{}'", w.replace('\'', "''")) } else { w.clone() }).collect::<Vec<_>>().join(" ");
    // Single quotes expand nothing; a quoted program needs PowerShell's `&`.
    if cfg!(windows) && words.first().is_some_and(quote) { format!("& {line}") } else { line }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ide_install_goes_to_the_ide_prefix_and_system_install_is_untouched() {
        let method = |scope, shell| InstallMethod { os: Os::Windows, shell, scope, label: "x".into(), command: "npm install -g @openai/codex".into() };
        let prefix = Path::new("C:/Users/O'Neil/agents/npm");
        assert_eq!(method(Scope::System, InstallShell::Powershell).typed(prefix), "npm install -g @openai/codex");
        assert_eq!(method(Scope::Ide, InstallShell::Powershell).typed(prefix), "npm install -g --prefix 'C:/Users/O''Neil/agents/npm' @openai/codex");
        assert_eq!(method(Scope::Ide, InstallShell::Bash).typed(prefix), r"npm install -g --prefix 'C:/Users/O'\''Neil/agents/npm' @openai/codex");
    }

    #[test]
    fn shell_line_quotes_words_with_spaces() {
        let w = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(shell_line(&w(&["claude", "auth", "login"])), "claude auth login");
        let want = if cfg!(windows) { "& 'C:/Program Files/x.exe' login" } else { "'C:/Program Files/x.exe' login" };
        assert_eq!(shell_line(&w(&["C:/Program Files/x.exe", "login"])), want);
    }

    #[test]
    fn builtin_table_parses() {
        let specs = load_specs(BUILTIN, None).unwrap();
        let ids: Vec<&str> = specs.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["claude-code", "codex", "opencode", "gemini"]);
        let badges: Vec<&str> = specs.iter().map(|s| s.badge.as_str()).collect();
        assert_eq!(badges, ["CC", "CX", "OC", "GE"]);
        let claude = &specs[0];
        assert_eq!(
            claude.launch,
            Launch::Adapter {
                module: "claude-agent-acp".into(),
                package: "@agentclientprotocol/claude-agent-acp".into(),
                args: vec![],
                agent_env: Some("CLAUDE_CODE_EXECUTABLE".into()),
            }
        );
        assert_eq!(claude.program(), Some("claude"));
        assert_eq!(claude.auth.as_ref().unwrap().logged_in, AuthCheck::JsonField("loggedIn".into()));
        assert_eq!(specs[1].auth.as_ref().unwrap().logged_in, AuthCheck::ExitZero);
        assert_eq!(specs[2].launch, Launch::Native { command: "opencode".into(), args: vec!["acp".into()] });
        assert_eq!(specs[3].launch, Launch::Native { command: "gemini".into(), args: vec!["--acp".into()] });
        for s in &specs {
            assert!(s.program().is_some(), "{}", s.id);
            assert!(s.npm_package.is_some(), "{}", s.id);
            for os in [Os::Windows, Os::Macos] {
                assert!(s.install.iter().any(|m| m.os == os && m.scope == Scope::System), "{} {os:?}", s.id);
            }
            // A PowerShell line never goes to bash and the other way round (preflight F32).
            for m in s.install.iter().chain(&s.update) {
                let ps = m.command.contains("irm ") || m.command.contains("| iex");
                assert!(!ps || m.shell == InstallShell::Powershell, "{}: {}", s.id, m.command);
                assert!(m.os != Os::Windows || m.shell == InstallShell::Powershell, "{}: {}", s.id, m.command);
                assert!(m.os != Os::Macos || m.shell == InstallShell::Bash, "{}: {}", s.id, m.command);
            }
        }
    }

    #[test]
    fn user_table_overrides_and_adds() {
        let user = r#"
[[agent]]
id = "codex"
launch = { type = "native", command = "C:/outils/codex-acp.exe" }

[[agent]]
id = "mon-agent"
name = "Mon agent"
launch = { type = "native", command = "mon-agent", args = ["--acp"] }
"#;
        let specs = load_specs(BUILTIN, Some(user)).unwrap();
        assert_eq!(specs.len(), 5);
        let codex = specs.iter().find(|s| s.id == "codex").unwrap();
        assert_eq!(codex.launch, Launch::Native { command: "C:/outils/codex-acp.exe".into(), args: vec![] });
        // Keys the user did not give stay the shipped ones.
        assert_eq!(codex.name, "Codex");
        assert_eq!(codex.login_command.as_deref(), Some(&["codex".to_string(), "login".to_string()][..]));
        let mine = specs.last().unwrap();
        assert_eq!((mine.id.as_str(), mine.badge.as_str(), mine.program()), ("mon-agent", "MO", Some("mon-agent")));
        assert!(mine.install.is_empty() && mine.auth.is_none());

        // Errors say which table and which line.
        let missing_command = "\n\n[[agent]]\nid = \"x\"\nname = \"X\"\nlaunch = { type = \"native\" }\n";
        let e = load_specs(BUILTIN, Some(missing_command)).unwrap_err();
        assert_eq!((e.table, e.line), ("utilisateur", Some(3)));
        assert!(e.message.contains("command"), "{e}");
        let typo = "[[agent]]\nid = \"codex\"\nlogin_comand = [\"codex\"]\n";
        let e = load_specs(BUILTIN, Some(typo)).unwrap_err();
        assert!(e.message.contains("login_comand"), "{e}");
        let syntax = "[[agent]]\nid = \"x\"\nname = \n";
        assert_eq!(load_specs(BUILTIN, Some(syntax)).unwrap_err().line, Some(3));
        let regex = "[[agent]]\nid = \"x\"\nname = \"X\"\nlaunch = { type = \"native\", command = \"x\" }\nversion_regex = \"(\"\n";
        assert!(load_specs(BUILTIN, Some(regex)).unwrap_err().message.contains("version_regex"));
    }
}
