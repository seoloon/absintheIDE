//! Detection against fake agent programs (preflight F15: on Windows they are `.cmd` shims, like npm's).

use std::path::Path;

use absinthe_agents::detect::{detect, Detection};
use absinthe_agents::spec::{load_specs, AgentSpec};

/// A program `name` in `dir` that prints `version` for `--version` and exits with `auth_code` for `auth status`.
fn fake_program(dir: &Path, name: &str, version: &str, version_code: i32, auth_code: i32) {
    std::fs::create_dir_all(dir).unwrap();
    if cfg!(windows) {
        let script = format!(
            "@echo off\r\nif \"%~1\"==\"--version\" goto version\r\nif \"%~1\"==\"auth\" goto auth\r\nexit /b 2\r\n:version\r\necho {version}\r\nexit /b {version_code}\r\n:auth\r\necho {{\"loggedIn\": false}}\r\nexit /b {auth_code}\r\n"
        );
        std::fs::write(dir.join(format!("{name}.cmd")), script).unwrap();
    } else {
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  --version) echo '{version}'; exit {version_code};;\n  auth) echo '{{\"loggedIn\": false}}'; exit {auth_code};;\nesac\nexit 2\n"
        );
        let path = dir.join(name);
        std::fs::write(&path, script).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
    }
}

fn spec(id: &str) -> AgentSpec {
    let toml = format!(
        "[[agent]]\nid = \"{id}\"\nname = \"{id}\"\nlaunch = {{ type = \"native\", command = \"{id}\", args = [\"acp\"] }}\n\
         version_command = [\"{id}\", \"--version\"]\nauth = {{ command = [\"{id}\", \"auth\", \"status\"], logged_in = \"exit_zero\" }}\n\
         login_command = [\"{id}\", \"auth\", \"login\"]\n"
    );
    load_specs("", Some(&toml)).unwrap().remove(0)
}

#[tokio::test(flavor = "multi_thread")]
async fn reports_missing_installed_and_needs_auth() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    let ide_prefix = dir.path().join("agents-npm");
    fake_program(&bin, "agent-ok", "2.1.335 (Claude Code)", 0, 0);
    fake_program(&bin, "agent-out", "codex-cli 0.174.0", 0, 1);
    fake_program(&bin, "agent-broken", "boom", 3, 0);
    fake_program(&bin, "agent-noversion", "no version here", 0, 0);
    // Installed « pour AbsintheIDE »: found in the IDE's npm prefix, after the user's PATH.
    fake_program(&absinthe_agents::detect::ide_bin(&ide_prefix), "agent-ide", "1.2.3", 0, 0);
    let path = Some(bin.as_os_str());
    let ide = Some(ide_prefix.as_path());

    assert_eq!(detect(&spec("agent-absent"), path, ide).await, Detection::Missing);

    let Detection::Installed { version, path: found } = detect(&spec("agent-ok"), path, ide).await else { panic!() };
    assert_eq!(version.as_deref(), Some("2.1.335"));
    assert_eq!(found.parent(), Some(bin.as_path()));

    let login = ["agent-out", "auth", "login"].map(String::from).to_vec();
    match detect(&spec("agent-out"), path, ide).await {
        Detection::NeedsAuth { version, login: l, .. } => assert_eq!((version.as_deref(), l), (Some("0.174.0"), login)),
        other => panic!("{other:?}"),
    }

    let Detection::Broken { message } = detect(&spec("agent-broken"), path, ide).await else { panic!() };
    assert!(message.contains("agent-broken --version"), "{message}");
    let Detection::Broken { message } = detect(&spec("agent-noversion"), path, ide).await else { panic!() };
    assert!(message.contains("no version here"), "{message}");

    let Detection::Installed { version, path: found } = detect(&spec("agent-ide"), path, ide).await else { panic!() };
    assert_eq!((version.as_deref(), found.parent()), (Some("1.2.3"), Some(absinthe_agents::detect::ide_bin(&ide_prefix).as_path())));
    assert_eq!(detect(&spec("agent-ide"), path, None).await, Detection::Missing);

    // `{ json_field }`: exit code 0 is not enough, the field must say so (`claude auth status`).
    let mut json = spec("agent-ok");
    json.auth.as_mut().unwrap().logged_in = absinthe_agents::spec::AuthCheck::JsonField("loggedIn".into());
    assert!(matches!(detect(&json, path, ide).await, Detection::NeedsAuth { .. }));
}
