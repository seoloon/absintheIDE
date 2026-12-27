//! `absinthe-plugin.toml`.

use absinthe_i18n::tr;
use absinthe_project::detect::stack::is_program;
use std::collections::BTreeMap;
use std::path::{Component, Path};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};

pub const MANIFEST: &str = "absinthe-plugin.toml";
/// The version of the plugin API (`absinthe:plugin`), independent from the IDE's.
pub const API_VERSION: Version = Version::new(1, 10, 0);

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Version,
    pub publisher: String,
    #[serde(default)]
    pub description: String,
    /// A logo: `.svg` or `.png` in the plugin's folder (`media.rs`).
    pub icon: Option<String>,
    pub license: Option<String>,
    pub repository: Option<String>,
    pub api: VersionReq,
    /// `plugin.wasm`, for plugins with logic.
    pub wasm: Option<String>,
    /// Which files' events the code wants: `startup` (all), `language:<id>`, `file:*.<ext>`. Commands and panels
    /// always load it on demand.
    #[serde(default)]
    pub activation: Vec<String>,
    #[serde(default)]
    pub dependencies: BTreeMap<String, VersionReq>,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub contributes: Contributes,
    /// The plugin's own settings, shown on its page (`setting-get`).
    #[serde(default, rename = "setting")]
    pub settings: Vec<SettingDecl>,
    /// Language tools and companion programs (`tools.rs`).
    #[serde(default, rename = "tool")]
    pub tools: Vec<ToolDecl>,
    /// Programs the user installs themselves (`uv`), looked for when a project opens. Since 1.10.
    #[serde(default)]
    pub requires: Vec<String>,
}

/// `[[tool]]`: an id, a version, and one source per platform (the other keys).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct ToolDecl {
    pub id: String,
    pub version: String,
    #[serde(flatten)]
    pub platforms: BTreeMap<String, ToolSource>,
}

/// Downloaded (`url`, `sha256`, `size`, and `program` in the archive) or shipped in the package (`path`).
#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ToolSource {
    pub url: Option<String>,
    pub sha256: Option<String>,
    /// Bytes of the download: shown when asking, and the most that is read.
    pub size: Option<u64>,
    pub path: Option<String>,
    pub program: Option<String>,
}

pub const PLATFORMS: [&str; 5] = ["windows-x64", "macos-arm64", "macos-x64", "linux-x64", "linux-arm64"];

/// This machine's key in a `[[tool]]`.
pub fn platform() -> &'static str {
    let arm = cfg!(target_arch = "aarch64");
    if cfg!(windows) {
        "windows-x64"
    } else if cfg!(target_os = "macos") {
        if arm { "macos-arm64" } else { "macos-x64" }
    } else if arm {
        "linux-arm64"
    } else {
        "linux-x64"
    }
}

impl ToolDecl {
    fn valid(&self) -> bool {
        let version = !self.version.is_empty() && !self.version.contains("..") && self.version.bytes().all(|b| b.is_ascii_alphanumeric() || b".+-".contains(&b));
        is_name(&self.id) && version && !self.platforms.is_empty() && self.platforms.iter().all(|(p, s)| PLATFORMS.contains(&p.as_str()) && s.valid())
    }
}

impl ToolSource {
    fn valid(&self) -> bool {
        let inside = |p: &Option<String>| p.as_deref().is_some_and(is_inside);
        match (&self.url, &self.path) {
            (None, Some(_)) => inside(&self.path) && self.sha256.is_none() && self.size.is_none() && self.program.is_none(),
            (Some(url), None) => {
                url.starts_with("https://")
                    && self.sha256.as_deref().is_some_and(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                    && self.size.is_some_and(|n| n > 0 && n <= crate::store::LIMITS.bytes)
                    && inside(&self.program)
            }
            _ => false,
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SettingDecl {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    pub default: toml::Value,
    pub title: String,
    pub title_fr: Option<String>,
    pub description: Option<String>,
    pub description_fr: Option<String>,
    /// The values of a `choice`.
    #[serde(default)]
    pub choices: Vec<String>,
}

#[derive(Deserialize, Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SettingKind {
    Bool,
    String,
    Number,
    Choice,
}

impl SettingDecl {
    /// `value` as `setting-get` gives it reads as this setting's type.
    pub fn accepts(&self, value: &str) -> bool {
        match self.kind {
            SettingKind::Bool => matches!(value, "true" | "false"),
            SettingKind::String => true,
            SettingKind::Number => value.parse::<f64>().is_ok_and(f64::is_finite),
            SettingKind::Choice => self.choices.iter().any(|c| c == value),
        }
    }

    /// The default as text.
    fn initial(&self) -> String {
        self.default.as_str().map_or_else(|| self.default.to_string(), String::from)
    }

    fn valid(&self) -> bool {
        let typed = match self.kind {
            SettingKind::Bool => self.default.is_bool(),
            SettingKind::Number => self.default.is_integer() || self.default.is_float(),
            SettingKind::String | SettingKind::Choice => self.default.is_str(),
        };
        is_name(&self.id) && typed && self.accepts(&self.initial())
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Permissions {
    /// Program names (looked up on the `PATH`, never paths).
    pub process: Vec<String>,
    /// Exact HTTPS host names.
    pub network: Vec<String>,
    /// `project:read|write`; `home:read|write` (the personal folder), `any:read|write` (every disk): through WASI.
    pub fs: Vec<String>,
    /// `read`: the text of open documents; `write`: changing them in the editor.
    pub documents: Vec<String>,
    /// Writing the clipboard.
    pub clipboard: bool,
    pub secrets: bool,
    /// Opening files, reading the active one and the selection.
    pub editor: bool,
    /// Problems shown in the project's files.
    pub diagnostics: bool,
    #[serde(rename = "status-bar")]
    pub status_bar: bool,
    /// Absinthe's git with any arguments: as much as running a program.
    pub git: bool,
    /// Typing in the terminals it opened.
    pub terminal: bool,
    /// Installing and running the tools it declares: native code, not isolated.
    pub tools: bool,
    /// Everything, like an installed program: any program, host, file of the project; still not in restricted mode.
    pub full: bool,
}

impl Permissions {
    /// Each permission on its own, as shown to the user and compared across versions.
    pub fn list(&self) -> Vec<String> {
        let named = [("process", &self.process), ("network", &self.network), ("fs", &self.fs), ("documents", &self.documents)];
        let mut all: Vec<String> = named.iter().flat_map(|(kind, v)| v.iter().map(move |x| format!("{kind}:{x}"))).collect();
        let flags = [("secrets", self.secrets), ("editor", self.editor), ("diagnostics", self.diagnostics), ("status-bar", self.status_bar), ("git", self.git), ("terminal", self.terminal), ("tools", self.tools), ("clipboard", self.clipboard)];
        all.extend(flags.iter().filter(|(_, on)| *on).map(|(name, _)| name.to_string()));
        if self.full {
            all.insert(0, "full".into());
        }
        all
    }

    pub fn allows_process(&self, program: &str) -> bool {
        self.full || self.process.iter().any(|p| p == program)
    }

    pub fn allows_host(&self, host: &str) -> bool {
        self.full || self.network.iter().any(|n| n.eq_ignore_ascii_case(host))
    }

    /// `network:localhost`: HTTP and connections to this computer.
    pub fn allows_local(&self) -> bool {
        self.full || self.network.iter().any(|n| n.eq_ignore_ascii_case("localhost"))
    }

    /// `project:read|write`, `home:read|write`, `any:read|write`.
    pub fn allows_fs(&self, access: &str) -> bool {
        self.full || self.fs.iter().any(|a| a == access)
    }

    pub fn allows_documents(&self, access: &str) -> bool {
        self.full || self.documents.iter().any(|a| a == access)
    }

    pub fn allows_secrets(&self) -> bool {
        self.full || self.secrets
    }

    pub fn allows_editor(&self) -> bool {
        self.full || self.editor
    }

    pub fn allows_diagnostics(&self) -> bool {
        self.full || self.diagnostics
    }

    pub fn allows_status_bar(&self) -> bool {
        self.full || self.status_bar
    }

    pub fn allows_git(&self) -> bool {
        self.full || self.git
    }

    pub fn allows_terminal(&self) -> bool {
        self.full || self.terminal
    }

    pub fn allows_clipboard(&self) -> bool {
        self.full || self.clipboard
    }

    pub fn allows_tools(&self) -> bool {
        self.full || self.tools
    }

    /// Only what is also in `granted` (as `list` writes it).
    pub fn only(&self, granted: &std::collections::BTreeSet<String>) -> Permissions {
        let keep = |kind: &str, v: &[String]| v.iter().filter(|x| granted.contains(&format!("{kind}:{x}"))).cloned().collect();
        Permissions {
            process: keep("process", &self.process),
            network: keep("network", &self.network),
            fs: keep("fs", &self.fs),
            documents: keep("documents", &self.documents),
            secrets: self.secrets && granted.contains("secrets"),
            editor: self.editor && granted.contains("editor"),
            diagnostics: self.diagnostics && granted.contains("diagnostics"),
            status_bar: self.status_bar && granted.contains("status-bar"),
            git: self.git && granted.contains("git"),
            terminal: self.terminal && granted.contains("terminal"),
            tools: self.tools && granted.contains("tools"),
            clipboard: self.clipboard && granted.contains("clipboard"),
            full: self.full && granted.contains("full"),
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Contributes {
    /// A file in the `languages.toml` format.
    pub languages: Option<String>,
    pub themes: Vec<ThemeDecl>,
    pub commands: Vec<CommandDecl>,
    pub keybindings: Vec<Keybinding>,
    pub menus: Vec<Menu>,
    pub snippets: Vec<SnippetDecl>,
    pub panels: Vec<PanelDecl>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Keybinding {
    pub command: String,
    pub key: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Menu {
    /// `editor`, `editor-tab`, `explorer` or `problems`.
    #[serde(rename = "where")]
    pub place: String,
    pub command: String,
    /// `language:<id>`.
    pub when: Option<String>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SnippetDecl {
    pub language: String,
    /// A file in VS Code's snippet format.
    pub path: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct PanelDecl {
    pub id: String,
    pub title: String,
    /// Not read any more: panels are declarative views (`view.rs`), an old plugin's HTML page is never shown.
    #[serde(default)]
    pub entry: Option<String>,
    pub title_fr: Option<String>,
    /// On the tool bar: a Tabler icon's name, or an `.svg` of the plugin drawn in one color.
    pub icon: Option<String>,
    /// A button of its own on the tool bar.
    #[serde(default)]
    pub toolbar: bool,
    /// `left` (beside the explorer) or `center` (a tab among the editors); `left` for a tool bar panel.
    pub location: Option<String>,
}

impl PanelDecl {
    pub fn label(&self, french: bool) -> &str {
        self.title_fr.as_deref().filter(|_| french).unwrap_or(&self.title)
    }

    pub fn left(&self) -> bool {
        self.location.as_deref().map_or(self.toolbar, |l| l == "left")
    }
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ThemeDecl {
    pub id: String,
    pub label: String,
    /// `dark` or `light`.
    pub kind: String,
    pub tokens: String,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CommandDecl {
    pub id: String,
    pub title: String,
    /// Run in a visible terminal: the program, then its arguments.
    pub terminal: Option<Vec<String>>,
    /// Handled by the plugin's WebAssembly.
    #[serde(default)]
    pub wasm: bool,
    /// Opens or closes this panel of the plugin.
    pub panel: Option<String>,
}

impl Manifest {
    /// What `setting-get(id)` answers: the kept value if it still reads as the declared type, else the default.
    pub fn setting_value(&self, stored: &BTreeMap<String, String>, id: &str) -> Option<String> {
        let s = self.settings.iter().find(|s| s.id == id)?;
        Some(stored.get(id).filter(|v| s.accepts(v)).cloned().unwrap_or_else(|| s.initial()))
    }

    /// Only brings colors: listed apart from the plugins.
    pub fn is_theme(&self) -> bool {
        let c = &self.contributes;
        self.wasm.is_none() && !c.themes.is_empty() && c.languages.is_none() && c.commands.is_empty() && c.keybindings.is_empty() && c.menus.is_empty() && c.snippets.is_empty() && c.panels.is_empty()
    }

    /// Whether an event about `file` (of `language`) is for this plugin's code.
    pub fn wants_event(&self, language: Option<&str>, file: &str) -> bool {
        self.wasm.is_some() && wanted(&self.activation, &self.api, "document-opened", language, file)
    }
}

/// Whether `event` (about `file`, of `language`) is for a plugin whose `activation` is this. `project-opened` and
/// `project-closed` go to `project-opened` and `*`; the others to `*`, `startup` and the entries naming the file. A plugin
/// built for 1.0 or 1.1 (`api` allows 1.1) gets `document-opened` and `document-saved` only, as it was promised.
pub fn wanted(activation: &[String], api: &VersionReq, event: &str, language: Option<&str>, file: &str) -> bool {
    if !matches!(event, "document-opened" | "document-saved") && api.matches(&Version::new(1, 1, 0)) {
        return false;
    }
    // Asked for by name only: it says nothing to a plugin written without it.
    if event == "files-changed" {
        return activation.iter().any(|a| a == "files-changed");
    }
    let project = matches!(event, "project-opened" | "project-closed");
    activation.iter().any(|a| match a.split_once(':') {
        _ if a == "*" => true,
        _ if project => a == "project-opened",
        Some(("language", id)) => language == Some(id),
        Some(("file", pattern)) => pattern.strip_prefix('*').map_or(file == pattern, |end| file.ends_with(end)),
        _ => a == "startup",
    })
}

/// `[a-z0-9-]`, not empty: safe as a folder name, a URL host label and a keychain service part.
pub fn is_name(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// `publisher.name`.
pub fn is_id(s: &str) -> bool {
    s.split_once('.').is_some_and(|(a, b)| is_name(a) && is_name(b))
}

/// A path that stays inside the plugin's folder, on every system (`\`, drive letters and NTFS streams refused).
pub fn is_inside(path: &str) -> bool {
    !path.is_empty() && !path.contains(['\\', ':', '\0']) && Path::new(path).components().all(|c| matches!(c, Component::Normal(_)))
}

pub fn parse(text: &str) -> Result<Manifest, String> {
    let m: Manifest = toml::from_str(text).map_err(|e| format!("{MANIFEST} : {e}"))?;
    validate(&m).map_err(|e| format!("{MANIFEST} : {e}"))?;
    Ok(m)
}

fn validate(m: &Manifest) -> Result<(), String> {
    let c = &m.contributes;
    if !is_id(&m.id) {
        return Err(tr!("rs.plugins.manifest.invalid_identifier_publisher_name_in", a0 = m.id));
    }
    let files = m.wasm.iter().chain(m.icon.iter()).chain(c.languages.iter()).chain(c.themes.iter().map(|t| &t.tokens)).chain(c.snippets.iter().map(|s| &s.path)).chain(c.panels.iter().filter_map(|p| p.entry.as_ref())).chain(c.panels.iter().filter_map(|p| p.icon.as_ref().filter(|i| i.ends_with(".svg"))));
    if let Some(bad) = files.into_iter().find(|f| !is_inside(f)) {
        return Err(tr!("rs.plugins.manifest.path_outside_the_plugin", bad = bad));
    }
    if let Some(bad) = m.permissions.process.iter().find(|p| !is_program(p)) {
        return Err(tr!("rs.plugins.manifest.program_to_name_without_a", bad = bad));
    }
    if let Some(bad) = m.permissions.network.iter().find(|h| h.is_empty() || !h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')) {
        return Err(tr!("rs.plugins.manifest.invalid_host", bad = bad));
    }
    if let Some(bad) = m.permissions.fs.iter().find(|a| !["project:read", "project:write", "home:read", "home:write", "any:read", "any:write"].contains(&a.as_str())) {
        return Err(tr!("rs.plugins.manifest.unknown_file_permission", bad = bad));
    }
    if let Some(bad) = m.permissions.documents.iter().find(|a| !["read", "write"].contains(&a.as_str())) {
        return Err(tr!("rs.plugins.manifest.unknown_document_permission", bad = bad));
    }
    if let Some(bad) = m.requires.iter().find(|p| !is_program(p)) {
        return Err(tr!("rs.plugins.manifest.program_to_name_without_a", bad = bad));
    }
    // An IDE before 1.10 refuses the unknown key: the range must not offer it the plugin.
    if !m.requires.is_empty() && m.api.matches(&Version::new(1, 9, 0)) {
        return Err(tr!("rs.plugins.manifest.requires_needs_api").to_string());
    }
    let own = format!("{}.", m.id);
    for cmd in &c.commands {
        if !cmd.id.strip_prefix(&own).is_some_and(is_name) {
            return Err(tr!("rs.plugins.manifest.the_command_must_be_named", a0 = cmd.id, own = own));
        }
        if let Some(panel) = &cmd.panel {
            if cmd.terminal.is_some() || cmd.wasm || !c.panels.iter().any(|p| p.id == *panel) {
                return Err(tr!("rs.plugins.manifest.the_command_does_nothing_terminal", a0 = cmd.id));
            }
            continue;
        }
        match &cmd.terminal {
            Some(argv) => {
                if argv.first().is_none_or(|p| !m.permissions.allows_process(p)) {
                    return Err(tr!("rs.plugins.manifest.the_command_runs_a_program", a0 = cmd.id));
                }
            }
            None if !cmd.wasm => return Err(tr!("rs.plugins.manifest.the_command_does_nothing_terminal", a0 = cmd.id)),
            None if m.wasm.is_none() => return Err(tr!("rs.plugins.manifest.the_command_needs_wasm_which", a0 = cmd.id)),
            None => {}
        }
    }
    let own = |id: &str| c.commands.iter().any(|x| x.id == id);
    if let Some(bad) = c.keybindings.iter().map(|k| &k.command).chain(c.menus.iter().map(|x| &x.command)).find(|id| !own(id)) {
        return Err(tr!("rs.plugins.manifest.command_unknown_to_this_plugin", bad = bad));
    }
    if let Some(bad) = c.menus.iter().find(|x| !["editor", "editor-tab", "explorer", "problems"].contains(&x.place.as_str())) {
        return Err(tr!("rs.plugins.manifest.unknown_menu", a0 = bad.place));
    }
    if let Some(bad) = c.panels.iter().find(|p| !is_name(&p.id)) {
        return Err(tr!("rs.plugins.manifest.invalid_panel_identifier", a0 = bad.id));
    }
    if let Some(t) = c.themes.iter().find(|t| !is_name(&t.id) || !["dark", "light"].contains(&t.kind.as_str())) {
        return Err(tr!("rs.plugins.manifest.invalid_theme", a0 = t.id));
    }
    if let Some((_, bad)) = m.settings.iter().enumerate().find(|(i, s)| !s.valid() || m.settings[..*i].iter().any(|o| o.id == s.id)) {
        return Err(tr!("rs.plugins.manifest.invalid_setting", id = bad.id));
    }
    if let Some((_, bad)) = m.tools.iter().enumerate().find(|(i, t)| !t.valid() || m.tools[..*i].iter().any(|o| o.id == t.id)) {
        return Err(tr!("rs.plugins.manifest.invalid_tool", id = bad.id));
    }
    if !m.tools.is_empty() && !m.permissions.allows_tools() {
        return Err(tr!("rs.plugins.manifest.tools_need_the_permission").into());
    }
    Ok(())
}
