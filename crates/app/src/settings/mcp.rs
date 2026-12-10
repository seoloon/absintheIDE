//! « MCP » (`McpSettings.tsx`): the servers every agent session gets, the user's and the project's.
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_agents::mcp::{McpServer, Transport, Value};
use absinthe_agents::repo_config::{self, ConfigTrust};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::agents::small;
use crate::shell::Shell;
use crate::style;
use crate::ui::dialog::{self, Answer, Confirm};
use gpui_kit::component::input::{InputEvent, InputState, Textarea, TextareaState};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, modal, segment, segmented, Variant};

pub struct Mcp {
    shell: Arc<Shell>,
    /// The project's folder: `None` on the home (the user's list only).
    root: Option<PathBuf>,
    project: bool,
    servers: Vec<McpServer>,
    /// The project's file exists and is not confirmed yet.
    unconfirmed: bool,
}

impl Mcp {
    pub fn new(shell: Arc<Shell>, root: Option<PathBuf>) -> Self {
        let mut this = Self { shell, root, project: false, servers: Vec::new(), unconfirmed: false };
        this.read();
        this
    }

    /// The list's file: the user's, or the project's (a repository file).
    fn path(&self) -> PathBuf {
        match (&self.root, self.project) {
            (Some(root), true) => root.join(".absinthe").join("mcp.toml"),
            // shortcut: the user's `mcp.toml` is read from the GPUI app's data folder (the Tauri app's `<config>`).
            _ => self.shell.store.data_dir().join("mcp.toml"),
        }
    }

    /// `mcp_list`: the file as saved (references, never values).
    fn read(&mut self) {
        let path = self.path();
        self.servers = std::fs::read_to_string(&path).ok().and_then(|t| absinthe_agents::mcp::parse(&t).ok()).unwrap_or_default();
        self.unconfirmed = match (&self.root, self.project) {
            (Some(root), true) if path.is_file() => !matches!(repo_config::check(&self.shell.store, root), ConfigTrust::Trusted),
            _ => false,
        };
    }
}

impl Mcp {
    /// `mcp_set`: the list saved, `secrets` (credential name → value) put in the credential store, the file keeping the
    /// references only; the secrets of the servers removed or renamed deleted with them. Writing the project's file is
    /// the user's own edit: it is confirmed with the project's other agent files at the next launch.
    fn write(&mut self, servers: Vec<McpServer>, secrets: HashMap<String, String>, window: &mut Window, cx: &mut Context<Self>) {
        let (path, store) = (self.path(), self.shell.secrets.clone());
        let saving = cx.background_executor().spawn(async move { save(&path, &servers, &secrets, &store) });
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(e) = saved {
                    dialog::fail(e, window, cx);
                }
                this.read();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// « Ajouter » (`server` `None`) or edit a server, in its form.
    fn edit(&mut self, server: Option<McpServer>, window: &mut Window, cx: &mut Context<Self>) {
        let scope = match (&self.root, self.project) {
            (Some(root), true) => crate::shell::mcp_project_scope(root),
            _ => "user".into(),
        };
        let list = cx.weak_entity();
        let form = cx.new(|cx| McpForm::new(list, server, scope, window, cx));
        modal::open(form.clone().into(), 480., 24., window, cx);
        // After the modal, which takes the focus for itself.
        let name = form.read(cx).name.clone();
        name.update(cx, |n, cx| n.focus(window, cx));
    }

    /// « Retirer », after a confirmation.
    fn remove(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let answer = dialog::confirm(
            Confirm {
                title: absinthe_i18n::tr!("mcpSettings.remove_server", name = name.as_str()).into(),
                body: Some(absinthe_i18n::tr!("mcpSettings.sessions_started_afterwards_will_no").into()),
                confirm_label: absinthe_i18n::tr!("mcpSettings.remove").into(),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(Answer::Yes) {
                this.update_in(cx, |this, window, cx| {
                    let kept = this.servers.iter().filter(|s| s.name != name).cloned().collect();
                    this.write(kept, HashMap::new(), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// « Importer depuis… » (`mcp_import`): the servers another agent's configuration describes, new names only, their
    /// exact commands read before they are added (the agents will start them).
    fn import(&mut self, from: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let found = match from {
            "claude" => self.root.clone().ok_or(absinthe_i18n::tr!("rs.app.agents.project_closed_2").to_string()).and_then(|root| {
                // A repository file starts programs: its servers are only read once the project's agent files are confirmed.
                if !matches!(repo_config::check(&self.shell.store, &root), ConfigTrust::Trusted) {
                    return Err(absinthe_i18n::tr!("rs.app.agents.this_projects_agent_configuration_files").into());
                }
                match std::fs::read_to_string(root.join(".mcp.json")) {
                    Ok(text) => absinthe_agents::mcp::import_claude(&text),
                    Err(_) => Err(absinthe_i18n::tr!("rs.app.agents.no_mcp_json_in_this").into()),
                }
            }),
            _ => std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).ok_or(absinthe_i18n::tr!("rs.app.agents.home_folder_not_found").to_string()).and_then(|home| {
                match std::fs::read_to_string(home.join(".codex").join("config.toml")) {
                    Ok(text) => absinthe_agents::mcp::import_codex(&text),
                    Err(_) => Err(absinthe_i18n::tr!("rs.app.agents.no_codex_config_toml").into()),
                }
            }),
        };
        let found = match found {
            Ok(f) => f,
            Err(e) => return dialog::fail(e, window, cx),
        };
        let fresh: Vec<McpServer> = found.iter().filter(|s| !self.servers.iter().any(|x| x.name == s.name)).cloned().collect();
        if fresh.is_empty() {
            if !found.is_empty() {
                let shown = dialog::confirm(
                    Confirm {
                        title: absinthe_i18n::tr!("mcpSettings.nothing_to_import").into(),
                        body: Some(absinthe_i18n::tr!("mcpSettings.these_servers_are_already_in").into()),
                        confirm_label: absinthe_i18n::tr!("mcpSettings.close").into(),
                        primary: true,
                        ..Default::default()
                    },
                    window,
                    cx,
                );
                drop(shown);
            }
            return;
        }
        let code = fresh
            .iter()
            .map(|s| {
                let (line, values) = describe(s);
                let names: Vec<&String> = values.keys().collect();
                let vars = if names.is_empty() { String::new() } else { absinthe_i18n::tr!("mcpSettings.variables", names = names.iter().map(|n| n.as_str()).collect::<Vec<_>>().join(", ")).to_string() };
                format!("{} : {line}{vars}", s.name)
            })
            .collect::<Vec<_>>()
            .join("\n\n");
        let answer = dialog::confirm(
            Confirm {
                title: absinthe_i18n::trn!("mcpSettings.import_servers_one", "mcpSettings.import_servers_other", fresh.len()),
                body: Some(absinthe_i18n::tr!("mcpSettings.agents_will_run_these_commands").into()),
                code: Some(code),
                confirm_label: absinthe_i18n::tr!("mcpSettings.import").into(),
                primary: true,
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(Answer::Yes) {
                this.update_in(cx, |this, window, cx| {
                    let all = this.servers.iter().cloned().chain(fresh).collect();
                    this.write(all, HashMap::new(), window, cx);
                })
                .ok();
            }
        })
        .detach();
    }
}

/// A server's line (its address, or its command and arguments) and its values (headers, or environment).
fn describe(s: &McpServer) -> (String, &BTreeMap<String, Value>) {
    match &s.transport {
        Transport::Http { url, headers } => (url.clone(), headers),
        Transport::Stdio { command, args, env } => (format!("{command} {}", args.join(" ")), env),
    }
}

/// `mcp_set` off the UI thread (the credential store blocks).
fn save(path: &std::path::Path, servers: &[McpServer], secrets: &HashMap<String, String>, store: &crate::secrets::Secrets) -> Result<(), String> {
    use absinthe_agents::mcp;
    // The saved file must read back: duplicate or blank names are refused now, not at the next session start.
    let text = mcp::render(servers);
    mcp::parse(&text)?;
    if let Some(name) = secrets.keys().find(|n| !n.starts_with("mcp:")) {
        return Err(absinthe_i18n::tr!("rs.app.agents.secret_name_refused", name = name.as_str()).into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let before = std::fs::read_to_string(path).ok().and_then(|t| mcp::parse(&t).ok()).unwrap_or_default();
    // The file first: a failed write leaves no secret stored without a reference.
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    for (name, value) in secrets {
        store.set(name, value)?;
    }
    let kept = mcp::secret_keys(servers);
    for key in mcp::secret_keys(&before) {
        if key.starts_with("mcp:") && !kept.contains(&key) {
            let _ = store.delete(&key);
        }
    }
    Ok(())
}

/// Stands for an existing reference to the credential store in a form's lines (`KEPT`).
const KEPT: &str = "(trousseau)";
const SECRET: &str = "secret:";

/// The lines of a form field (`toLines`): `NOM=valeur`; an existing reference reads `NOM=(trousseau)`.
fn to_lines(m: Option<&BTreeMap<String, Value>>) -> String {
    m.into_iter().flatten().map(|(k, v)| format!("{k}={}", match v { Value::Plain(p) => p.as_str(), Value::Secret { .. } => KEPT })).collect::<Vec<_>>().join("\n")
}

/// The map the lines give, and the secrets to store (`fromLines`): `NOM=secret:valeur` stores the value in the credential
/// store; `NOM=(trousseau)` keeps the existing reference.
fn from_lines(text: &str, scope: &str, server: &str, old: Option<&BTreeMap<String, Value>>) -> (BTreeMap<String, Value>, HashMap<String, String>) {
    let (mut map, mut secrets) = (BTreeMap::new(), HashMap::new());
    for raw in text.lines() {
        let Some(at) = raw.find('=').filter(|&a| a > 0) else { continue };
        let (key, value) = (raw[..at].trim().to_string(), raw[at + 1..].trim());
        if key.is_empty() {
            continue;
        }
        if value == KEPT {
            // The placeholder stands for an existing reference; without one the line means nothing.
            if let Some(kept @ Value::Secret { .. }) = old.and_then(|o| o.get(&key)) {
                map.insert(key, kept.clone());
            }
        } else if let Some(secret) = value.strip_prefix(SECRET) {
            // An empty secret would overwrite the real one: the line is ignored.
            if secret.is_empty() {
                continue;
            }
            let name = format!("mcp:{scope}:{server}:{key}");
            secrets.insert(name.clone(), secret.to_string());
            map.insert(key, Value::Secret { secret: name });
        } else {
            map.insert(key, Value::Plain(value.to_string()));
        }
    }
    (map, secrets)
}

/// `ServerForm`: a new server, or one to edit (its name then fixed).
pub struct McpForm {
    list: WeakEntity<Mcp>,
    initial: Option<McpServer>,
    /// `user`, or the project's (`mcp_project_scope`): the secrets' names start with it.
    scope: String,
    http: bool,
    name: Entity<InputState>,
    command: Entity<InputState>,
    args: Entity<InputState>,
    url: Entity<InputState>,
    vars: Entity<TextareaState>,
    _subs: Vec<Subscription>,
}

impl McpForm {
    fn new(list: WeakEntity<Mcp>, initial: Option<McpServer>, scope: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let http = matches!(initial.as_ref().map(|s| &s.transport), Some(Transport::Http { .. }));
        let (command, args, url) = match initial.as_ref().map(|s| &s.transport) {
            Some(Transport::Stdio { command, args, .. }) => (command.clone(), args.join(" "), String::new()),
            Some(Transport::Http { url, .. }) => (String::new(), String::new(), url.clone()),
            None => Default::default(),
        };
        let input = |placeholder: String, value: String, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value));
        let name = input(absinthe_i18n::tr!("mcpSettings.name").into(), initial.as_ref().map(|s| s.name.clone()).unwrap_or_default(), window, cx);
        let command = input(absinthe_i18n::tr!("mcpSettings.command_npx_uvx").into(), command, window, cx);
        let args = input(absinthe_i18n::tr!("mcpSettings.arguments_separated_by_spaces").into(), args, window, cx);
        let url = input("https://…".into(), url, window, cx);
        let lines = to_lines(initial.as_ref().map(|s| describe(s).1));
        let vars = cx.new(|cx| TextareaState::new(window, cx).auto_grow(4, 4));
        vars.update(cx, |v, cx| v.set_value(lines, window, cx));
        let subs = [&name, &command, &args, &url].into_iter().map(|i| cx.subscribe(i, |_, _, _: &InputEvent, cx| cx.notify())).collect();
        Self { list, initial, scope, http, name, command, args, url, vars, _subs: subs }
    }

    fn value(input: &Entity<InputState>, cx: &App) -> String {
        input.read(cx).value().trim().to_string()
    }

    fn valid(&self, cx: &App) -> bool {
        !Self::value(&self.name, cx).is_empty() && !Self::value(if self.http { &self.url } else { &self.command }, cx).is_empty()
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.valid(cx) {
            return;
        }
        let name = Self::value(&self.name, cx);
        let old = self.initial.as_ref().map(|s| describe(s).1);
        let (map, secrets) = from_lines(&self.vars.read(cx).value(), &self.scope, &name, old.filter(|_| self.http == matches!(self.initial.as_ref().map(|s| &s.transport), Some(Transport::Http { .. }))));
        // shortcut: arguments split on spaces (no quoting), enough for `npx -y package`; a path with a space goes in `command`.
        let transport = if self.http {
            Transport::Http { url: Self::value(&self.url, cx), headers: map }
        } else {
            Transport::Stdio { command: Self::value(&self.command, cx), args: Self::value(&self.args, cx).split(' ').filter(|a| !a.is_empty()).map(String::from).collect(), env: map }
        };
        let server = McpServer { name, transport };
        modal::close(window, cx);
        self.list
            .update(cx, |list, cx| {
                let mut all: Vec<McpServer> = list.servers.iter().filter(|s| s.name != server.name).cloned().collect();
                all.push(server);
                list.write(all, secrets, window, cx);
            })
            .ok();
    }
}

impl Render for McpForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let http = self.http;
        let kind = segmented(cx).children([(false, absinthe_i18n::tr!("mcpSettings.command")), (true, "HTTP")].map(|(h, label)| {
            segment(SharedString::from(format!("mcp-kind-{h}")), label, h == http, cx).on_click(cx.listener(move |this, _, _, cx| {
                this.http = h;
                cx.notify();
            }))
        }));
        let editing = self.initial.is_some();
        let label = if http { absinthe_i18n::tr!("mcpSettings.headers") } else { absinthe_i18n::tr!("mcpSettings.environment_variables") };
        let valid = self.valid(cx);
        v_flex()
            .gap_3()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(if editing { absinthe_i18n::tr!("mcpSettings.edit_server") } else { absinthe_i18n::tr!("mcpSettings.new_mcp_server") }))
            .child(h_flex().child(kind))
            .child(dialog::field(&self.name, window, cx).when(editing, |f| f.opacity(0.5)))
            .when(http, |s| s.child(dialog::field(&self.url, window, cx)))
            .when(!http, |s| s.child(dialog::field(&self.command, window, cx)).child(dialog::field(&self.args, window, cx)))
            .child(
                v_flex()
                    .gap_1()
                    .text_size(px(12.))
                    .text_color(theme.muted_foreground)
                    .child(format!("{label}{}", absinthe_i18n::tr!("mcpSettings.one_per_line_name_value")))
                    .child(
                        div()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background)
                            .px_2()
                            .py(px(6.))
                            .font_family("JetBrains Mono")
                            .text_size(px(12.))
                            .text_color(theme.foreground)
                            .child(Textarea::new(&self.vars).appearance(false)),
                    ),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(button("mcp-form-cancel", absinthe_i18n::tr!("mcpSettings.cancel"), Variant::Secondary, false, cx).on_click(|_, window, cx| modal::close(window, cx)))
                    .child(button("mcp-form-save", absinthe_i18n::tr!("mcpSettings.save"), Variant::Primary, false, cx).when(!valid, |b| b.opacity(0.5)).when(valid, |b| b.on_click(cx.listener(|this, _, window, cx| this.save(window, cx))))),
            )
    }
}

impl Render for Mcp {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let text = |s: &'static str| div().text_size(px(12.5)).line_height(px(18.75)).text_color(muted).child(s);
        let bar = h_flex()
            .items_center()
            .gap_2()
            .when(self.root.is_some(), |s| {
                let project = self.project;
                s.child(segmented(cx).children([(false, absinthe_i18n::tr!("mcpSettings.mine")), (true, absinthe_i18n::tr!("mcpSettings.this_project"))].map(|(p, label)| {
                    segment(SharedString::from(format!("mcp-scope-{p}")), label, p == project, cx).on_click(cx.listener(move |this, _, _, cx| {
                        this.project = p;
                        this.read();
                        cx.notify();
                    }))
                })))
            })
            .child(div().flex_1())
            .child({
                let (list, project) = (cx.weak_entity(), self.root.is_some());
                menu::dropdown(small("mcp-import", Some(icon(IconName::Download, 14.)), absinthe_i18n::tr!("mcpSettings.import_from"), cx), true, move |_, _| {
                    let from = |f: &'static str| {
                        let list = list.clone();
                        move |window: &mut Window, cx: &mut App| {
                            list.update(cx, |l, cx| l.import(f, window, cx)).ok();
                        }
                    };
                    let mut items = Vec::new();
                    if project {
                        items.push(Entry::item(absinthe_i18n::tr!("mcpSettings.claude_code_project_mcp_json"), from("claude")));
                    }
                    items.push(Entry::item("Codex (~/.codex/config.toml)", from("codex")));
                    items
                })
            })
            .child(small("mcp-add", Some(icon(IconName::Plus, 14.)), absinthe_i18n::tr!("mcpSettings.add"), cx).on_click(cx.listener(|this, _, window, cx| this.edit(None, window, cx))));
        let rows = self.servers.iter().map(|s| {
            let (line, values) = match &s.transport {
                Transport::Http { url, headers } => (url.clone(), headers),
                Transport::Stdio { command, args, env } => (format!("{command} {}", args.join(" ")), env),
            };
            let secrets = values.values().filter(|v| matches!(v, Value::Secret { .. })).count();
            h_flex()
                .items_center()
                .gap_2()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .px_3()
                .py_2()
                .child(
                    v_flex()
                        .min_w_0()
                        .flex_1()
                        .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::MEDIUM).child(s.name.clone()))
                        .child(div().truncate().font_family("JetBrains Mono").text_size(px(11.5)).line_height(px(17.25)).text_color(muted).child(line)),
                )
                .when(secrets > 0, |r| r.child(h_flex().items_center().gap_1().text_size(px(11.5)).text_color(muted).child(icon(IconName::KeyRound, 13.)).child(secrets.to_string())))
                .child(small(SharedString::from(format!("mcp-edit-{}", s.name)), Some(icon(IconName::Pencil, 14.)), "", cx).on_click(cx.listener({
                    let s = s.clone();
                    move |this, _, window, cx| this.edit(Some(s.clone()), window, cx)
                })))
                .child(small(SharedString::from(format!("mcp-remove-{}", s.name)), Some(Icon::empty().path("brand/trash-2.svg").size(px(14.))), "", cx).on_click(cx.listener({
                    let name = s.name.clone();
                    move |this, _, window, cx| this.remove(name.clone(), window, cx)
                })))
        });
        v_flex()
            .gap_3()
            .child(text(absinthe_i18n::tr!("mcpSettings.the_mcp_servers_given_to")))
            .child(bar)
            .when(self.project && self.unconfirmed, |s| s.child(crate::ui::banner(absinthe_i18n::tr!("mcpSettings.this_repository_file_is_not"), cx)))
            .when(self.servers.is_empty(), |s| s.child(text(absinthe_i18n::tr!("mcpSettings.no_server"))))
            .children(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::{from_lines, to_lines, Value};
    use std::collections::BTreeMap;

    #[test]
    fn lines_keep_references_and_store_new_secrets() {
        let old: BTreeMap<String, Value> = [("TOKEN".to_string(), Value::Secret { secret: "mcp:user:gh:TOKEN".into() }), ("A".to_string(), Value::Plain("1".into()))].into();
        let text = to_lines(Some(&old));
        assert_eq!(text, "A=1\nTOKEN=(trousseau)");
        let (map, secrets) = from_lines(&format!("{text}\nKEY=secret:sk-1\nEMPTY=secret:\nX=(trousseau)\n=nothing"), "user", "gh", Some(&old));
        assert_eq!(map.get("TOKEN"), old.get("TOKEN"));
        assert_eq!(map.get("KEY"), Some(&Value::Secret { secret: "mcp:user:gh:KEY".into() }));
        assert_eq!(secrets.get("mcp:user:gh:KEY").map(String::as_str), Some("sk-1"));
        assert!(!map.contains_key("EMPTY") && !map.contains_key("X") && map.len() == 3);
    }
}
