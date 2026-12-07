//! How an agent is detected and launched (conception §2.4). One generic implementation, `AcpAdapter`, reads its
//! table entry: a native adapter (an agent's own protocol) would sit behind the same trait, none is written.

use absinthe_i18n::tr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::acp::LaunchSpec;
use crate::detect::{self, Detection, find_program};
use crate::spec::{AgentSpec, Launch};
use crate::{AgentError, BoxFuture};

/// Variables given to the agent's process only (API keys, conception §8).
pub type Env = Vec<(String, String)>;

pub trait AgentAdapter: Send + Sync {
    fn spec(&self) -> &AgentSpec;
    fn detect(&self) -> BoxFuture<'_, Detection>;
    fn launch(&self, cwd: &Path, env: &Env) -> Result<LaunchSpec, AgentError>;
}

pub struct AcpAdapter {
    pub spec: AgentSpec,
    /// The `PATH` where agents are looked for and that they see; `None`: the IDE's.
    pub path_env: Option<OsString>,
    /// `<data>/agents/npm`: agents installed « pour AbsintheIDE ».
    pub ide_prefix: Option<PathBuf>,
    /// `<data>/servers`: the adapter modules, one folder each.
    pub modules_dir: Option<PathBuf>,
    /// The shipped Node, which runs the adapter modules.
    pub node: Option<PathBuf>,
}

/// The script npm package `package` declares in `bin`, installed in the prefix `dir`.
fn npm_entry(dir: &Path, package: &str) -> Option<PathBuf> {
    let pkg = dir.join("node_modules").join(package);
    let json: serde_json::Value = serde_json::from_slice(&std::fs::read(pkg.join("package.json")).ok()?).ok()?;
    let bin = json.get("bin")?;
    let file = pkg.join(bin.as_str().or_else(|| bin.as_object()?.values().next()?.as_str())?);
    file.is_file().then_some(file)
}

impl AcpAdapter {
    fn find(&self, name: &str) -> Result<PathBuf, AgentError> {
        find_program(name, self.path_env.as_deref(), self.ide_prefix.as_deref()).ok_or_else(|| AgentError::Missing(tr!("rs.agents.adapter.was_not_found", name = name)))
    }
}

impl AgentAdapter for AcpAdapter {
    fn spec(&self) -> &AgentSpec {
        &self.spec
    }

    fn detect(&self) -> BoxFuture<'_, Detection> {
        Box::pin(detect::detect(&self.spec, self.path_env.as_deref(), self.ide_prefix.as_deref()))
    }

    fn launch(&self, cwd: &Path, env: &Env) -> Result<LaunchSpec, AgentError> {
        let mut vars = env.clone();
        if let Some(path) = &self.path_env {
            vars.push(("PATH".into(), path.to_string_lossy().into_owned()));
        }
        let (program, args) = match &self.spec.launch {
            Launch::Native { command, args } => (self.find(command)?, args.clone()),
            Launch::Adapter { module, package, args, agent_env } => {
                let missing = || AgentError::Missing(tr!("rs.agents.adapter.the_module_is_not_installed", module = module));
                let entry = self.modules_dir.as_ref().and_then(|d| npm_entry(&d.join(module), package)).ok_or_else(missing)?;
                let node = self.node.clone().filter(|n| n.is_file()).ok_or_else(|| AgentError::Missing(tr!("rs.agents.adapter.the_node_shipped_with_the").into()))?;
                if let Some(var) = agent_env {
                    let program = self.spec.program().ok_or_else(|| AgentError::Missing(tr!("rs.agents.adapter.unknown_program_of", a0 = self.spec.name)))?;
                    vars.push((var.clone(), self.find(program)?.to_string_lossy().into_owned()));
                }
                (node, std::iter::once(entry.to_string_lossy().into_owned()).chain(args.iter().cloned()).collect())
            }
        };
        let secrets = env.iter().filter(|(k, _)| self.spec.api_key_env.contains(k)).map(|(_, v)| v.clone()).collect();
        Ok(LaunchSpec { program, args, cwd: cwd.to_path_buf(), env: vars, secrets })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spec::{BUILTIN, load_specs};

    #[test]
    fn adapter_launch_uses_the_module_node_and_the_users_agent() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        let program = bin.join(if cfg!(windows) { "claude.cmd" } else { "claude" });
        let pkg = dir.path().join("servers/claude-agent-acp/node_modules/@agentclientprotocol/claude-agent-acp");
        let node = dir.path().join("node.exe");
        for (file, text) in [(&program, ""), (&pkg.join("package.json"), r#"{"bin": {"claude-agent-acp": "dist/index.js"}}"#), (&pkg.join("dist/index.js"), ""), (&node, "")] {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let specs = load_specs(BUILTIN, None).unwrap();
        let adapter = |id: &str, modules: bool| AcpAdapter {
            spec: specs.iter().find(|s| s.id == id).unwrap().clone(),
            path_env: Some(bin.clone().into_os_string()),
            ide_prefix: None,
            modules_dir: modules.then(|| dir.path().join("servers")),
            node: Some(node.clone()),
        };
        let env = vec![("ANTHROPIC_API_KEY".to_string(), "sk-ant-x".to_string()), ("LANG".to_string(), "fr".to_string())];
        let l = adapter("claude-code", true).launch(Path::new("/copie"), &env).unwrap();
        assert_eq!(l.program, node);
        assert_eq!(l.args.len(), 1);
        assert_eq!(Path::new(&l.args[0]), pkg.join("dist/index.js"));
        assert!(l.env.contains(&("CLAUDE_CODE_EXECUTABLE".into(), program.to_string_lossy().into_owned())), "{:?}", l.env);
        assert!(l.env.contains(&("PATH".into(), bin.to_string_lossy().into_owned())));
        assert_eq!(l.secrets, ["sk-ant-x"]);
        assert_eq!(l.cwd, Path::new("/copie"));

        assert!(matches!(adapter("claude-code", false).launch(Path::new("/copie"), &env), Err(AgentError::Missing(m)) if m.contains("claude-agent-acp")));
        assert!(matches!(adapter("opencode", true).launch(Path::new("/copie"), &env), Err(AgentError::Missing(m)) if m.contains("opencode")));
    }
}
