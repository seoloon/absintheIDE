//! « Agents » (`AgentsSettings.tsx`): what each agent of the table has on this machine, the default agent, and the
//! lines that install, update or sign in.
use std::sync::Arc;

use absinthe_agents::detect::Detection;
use absinthe_agents::spec::{load_specs, AgentSpec, Os, BUILTIN};
use absinthe_agents::{AcpAdapter, AgentAdapter as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{current, update};
use crate::shell::Shell;
use crate::style;
use crate::ui::{icon, segment, segmented};

pub struct Agents {
    shell: Arc<Shell>,
    specs: Vec<AgentSpec>,
    /// Each agent's detection, once read.
    found: Option<Vec<Detection>>,
    /// « Vérifier les mises à jour »: each agent's latest version (`None`: the check failed), while `checking`.
    latest: std::collections::HashMap<String, Option<String>>,
    checking: bool,
}

impl Agents {
    pub fn new(shell: Arc<Shell>, cx: &mut Context<Self>) -> Self {
        // shortcut: the user's `agents.toml` is read from the GPUI app's data folder (the Tauri app's `<config>`).
        let user = std::fs::read_to_string(shell.store.data_dir().join("agents.toml")).ok();
        let specs = load_specs(BUILTIN, user.as_deref()).unwrap_or_default();
        let mut this = Self { shell, specs, found: None, latest: Default::default(), checking: false };
        this.read(cx);
        this
    }

    /// `agents_detect`: every agent at once, in the table's order.
    fn read(&mut self, cx: &mut Context<Self>) {
        let data = self.shell.store.data_dir().to_path_buf();
        let adapters: Vec<AcpAdapter> = self
            .specs
            .iter()
            .map(|spec| AcpAdapter { spec: spec.clone(), path_env: None, ide_prefix: Some(data.join("agents").join("npm")), modules_dir: self.shell.dirs.updated.clone(), node: self.shell.dirs.node() })
            .collect();
        let detecting = self.shell.spawn(async move { futures::future::join_all(adapters.iter().map(|a| a.detect())).await });
        cx.spawn(async move |this, cx| {
            let found = detecting.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.found = Some(found);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The latest version of each npm package asked today: the registry is asked once a day at most.
static LATEST: std::sync::Mutex<Vec<(String, std::time::Instant, String)>> = std::sync::Mutex::new(Vec::new());

/// `agent_latest`: the npm registry's latest version of `package`.
async fn latest(package: String) -> Result<String, String> {
    let day = std::time::Duration::from_secs(24 * 3600);
    if let Some((_, _, v)) = LATEST.lock().unwrap().iter().find(|(p, at, _)| *p == package && at.elapsed() < day) {
        return Ok(v.clone());
    }
    let client = reqwest::Client::builder().user_agent("AbsintheIDE (agent version check)").timeout(std::time::Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let resp = client.get(format!("https://registry.npmjs.org/{package}/latest")).send().await.map_err(|e| absinthe_i18n::tr!("rs.app.agents.the_npm_registry_is_unreachable", e = e).to_string())?;
    if !resp.status().is_success() {
        return Err(absinthe_i18n::tr!("rs.app.agents.the_npm_registry_answered_for", a0 = resp.status().as_u16(), package = package.as_str()).into());
    }
    let body: serde_json::Value = serde_json::from_slice(&resp.bytes().await.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let version = body.get("version").and_then(serde_json::Value::as_str).ok_or(absinthe_i18n::tr!("rs.app.agents.unreadable_answer_from_the_npm"))?.to_string();
    let mut cache = LATEST.lock().unwrap();
    cache.retain(|(p, ..)| *p != package);
    cache.push((package, std::time::Instant::now(), version.clone()));
    Ok(version)
}

/// Whether `latest` is a newer version than `installed` (`isNewer`: numeric parts; a prerelease suffix is ignored).
fn is_newer(latest: &str, installed: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.trim_start_matches('v').split(['-', '+']).next().unwrap_or("").split('.').map(|n| n.parse().unwrap_or(0)).collect() };
    let (a, b) = (parts(latest), parts(installed));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

impl Agents {
    /// « Vérifier les mises à jour »: the npm registry, on this click only (nothing is asked in the background).
    fn check(&mut self, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.notify();
        let packages: Vec<(String, String)> = self.specs.iter().filter_map(|s| Some((s.id.clone(), s.npm_package.clone()?))).collect();
        let asking = self.shell.spawn(async move { futures::future::join_all(packages.into_iter().map(|(id, p)| async move { (id, latest(p).await.ok()) })).await });
        cx.spawn(async move |this, cx| {
            let found = asking.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.latest = found.into_iter().collect();
                this.checking = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The cards' buttons (`button` of the TSX): 28 px, 10 px inside, 12 px medium, an icon 6 px before.
pub(super) fn small(id: impl Into<ElementId>, glyph: Option<Icon>, label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover = theme.list_hover;
    h_flex()
        .id(id)
        .flex_shrink_0()
        .h_7()
        .items_center()
        .gap(px(6.))
        .whitespace_nowrap()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .px(px(10.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.foreground)
        .hover(move |s| s.bg(hover))
        .children(glyph)
        .map(|s| {
            let label = label.into();
            if label.is_empty() { s } else { s.child(label) }
        })
}

impl Render for Agents {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let text = |s: &'static str| div().text_size(px(12.5)).line_height(px(18.75)).text_color(muted).child(s);
        let mut out = v_flex().gap_3().child(text(absinthe_i18n::tr!("agentsSettings.the_agents_the_ide_can")));
        let Some(found) = &self.found else {
            return out.child(text(absinthe_i18n::tr!("agentsSettings.looking_for_agents")));
        };
        if self.specs.is_empty() {
            return out;
        }
        let default = current(&self.shell, cx).default_agent.unwrap_or_default();
        let checking = self.checking;
        out = out.child(h_flex().child(
            small("agents-check", Some(icon(IconName::RefreshCw, 14.)), if checking { absinthe_i18n::tr!("agentsSettings.checking") } else { absinthe_i18n::tr!("agentsSettings.check_for_updates") }, cx)
                .when(checking, |b| b.opacity(0.5))
                .when(!checking, |b| b.on_click(cx.listener(|this, _, _, cx| this.check(cx)))),
        ));
        let choices = std::iter::once((String::new(), absinthe_i18n::tr!("agentsSettings.the_first_installed").to_string())).chain(self.specs.iter().map(|s| (s.id.clone(), s.name.clone())));
        out = out.child(
            h_flex()
                .flex_wrap()
                .items_center()
                .gap_x_4()
                .gap_y(px(6.))
                .child(div().text_size(px(12.5)).child(absinthe_i18n::tr!("agentsSettings.default_agent")))
                .child(segmented(cx).children(choices.enumerate().map(|(n, (id, label))| {
                    let on = id == default;
                    segment(SharedString::from(format!("default-agent-{n}")), label, on, cx).on_click(cx.listener(move |this, _, _, cx| {
                        let chosen = (!id.is_empty()).then(|| id.clone());
                        update(&this.shell, |s| s.default_agent = chosen, cx)
                    }))
                }))),
        );
        let os = if cfg!(windows) { Os::Windows } else { Os::Macos };
        let cards = self.specs.iter().zip(found).map(|(spec, d)| {
            let (label, glyph, tone) = match d {
                Detection::Installed { .. } => (absinthe_i18n::tr!("agentsSettings.installed"), IconName::Check, theme.primary),
                Detection::NeedsAuth { .. } => (absinthe_i18n::tr!("agentsSettings.installed_not_signed_in"), IconName::CircleQuestionMark, t.accent_2),
                Detection::Broken { .. } => (absinthe_i18n::tr!("agentsSettings.broken"), IconName::CircleAlert, theme.danger),
                Detection::Missing => (absinthe_i18n::tr!("agentsSettings.not_installed"), IconName::X, muted),
            };
            let version = match d {
                Detection::Installed { version, .. } | Detection::NeedsAuth { version, .. } => version.clone(),
                _ => None,
            };
            let missing = matches!(d, Detection::Missing | Detection::Broken { .. });
            let install = spec.install.iter().filter(|m| m.os == os).count();
            let updates = if spec.update.is_empty() { &spec.install } else { &spec.update }.iter().filter(|m| m.os == os).count();
            let id = spec.id.clone();
            // « Installer », « Mettre à jour », « Se connecter »: the exact line, confirmed, then typed in a visible terminal.
            let prefix = self.shell.store.data_dir().join("agents").join("npm");
            let lines = |methods: &[absinthe_agents::spec::InstallMethod]| -> Vec<(String, bool, String)> { methods.iter().filter(|m| m.os == os).map(|m| (method_label(&m.label), m.scope == absinthe_agents::spec::Scope::Ide, m.typed(&prefix))).collect() };
            let (installs, updates_lines) = (lines(&spec.install), lines(if spec.update.is_empty() { &spec.install } else { &spec.update }));
            let login = spec.login_command.as_deref().map(absinthe_agents::spec::shell_line);
            let action = |key: &str, glyph: IconName, label: &'static str, title: String, choices: Vec<(String, bool, String)>, cx: &App| -> AnyElement {
                let trigger = small(SharedString::from(format!("ag-{key}-{id}")), Some(icon(glyph, 14.)), label, cx);
                if choices.len() == 1 {
                    let (_, ide, line) = choices[0].clone();
                    return trigger.on_click(move |_, window, cx| run_line(title.clone(), ide, line.clone(), window, cx)).into_any_element();
                }
                crate::ui::menu::dropdown(trigger, false, move |_, _| {
                    choices.iter().map(|(l, ide, line)| {
                        let (title, ide, line) = (title.clone(), *ide, line.clone());
                        crate::ui::menu::Entry::item(l.clone(), move |window, cx| run_line(title.clone(), ide, line.clone(), window, cx))
                    }).collect()
                }).into_any_element()
            };
            let name = spec.name.clone();
            let mut acts: Vec<AnyElement> = Vec::new();
            if missing && install > 0 {
                acts.push(action("install", IconName::Download, if install == 1 { absinthe_i18n::tr!("agentsSettings.install_2") } else { absinthe_i18n::tr!("agentsSettings.install_3") }, absinthe_i18n::tr!("agentsSettings.install", value = name.as_str()), installs, cx));
            }
            if !missing && updates > 0 {
                acts.push(action("update", IconName::RefreshCw, if updates == 1 { absinthe_i18n::tr!("agentsSettings.update_2") } else { absinthe_i18n::tr!("agentsSettings.update_3") }, absinthe_i18n::tr!("agentsSettings.update", value = name.as_str()), updates_lines, cx));
            }
            if let (true, Some(line)) = (matches!(d, Detection::NeedsAuth { .. }), login) {
                acts.push(action("login", IconName::LogIn, absinthe_i18n::tr!("agentsSettings.sign_in"), absinthe_i18n::tr!("agentsSettings.sign_in_to", value = name.as_str()), vec![(String::new(), false, line)], cx));
            }
            let actions = h_flex()
                .gap_2()
                .children(acts)
                .child(small(SharedString::from(format!("ag-read-{id}")), None, absinthe_i18n::tr!("agentsSettings.reload"), cx).on_click(cx.listener(|this, _, _, cx| this.read(cx))));
            v_flex()
                .gap_2()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .px_3()
                .py(px(10.))
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap_2()
                        .child(icon(glyph, 15.).flex_shrink_0().text_color(tone))
                        .child(div().font_weight(FontWeight::MEDIUM).text_size(px(16.)).child(spec.name.clone()))
                        .child(div().text_size(px(12.)).text_color(muted).child(match &version {
                            Some(v) => format!("{label} · {v}"),
                            None => label.to_string(),
                        }))
                        .when(matches!(self.latest.get(&spec.id), Some(None)), |s| s.child(div().text_size(px(11.)).text_color(theme.danger).child(absinthe_i18n::tr!("agentsSettings.check_failed"))))
                        .when_some(version.clone().zip(self.latest.get(&spec.id).cloned().flatten()), |s, (installed, latest)| {
                            if is_newer(&latest, &installed) {
                                s.child(
                                    div()
                                        .rounded_full()
                                        .border_1()
                                        .border_color(theme.border)
                                        .px_2()
                                        .text_size(px(11.))
                                        .text_color(theme.primary)
                                        .child(format!("{} {latest} {}", absinthe_i18n::tr!("agentsSettings.version"), absinthe_i18n::tr!("agentsSettings.available"))),
                                )
                            } else {
                                s.child(div().text_size(px(11.)).text_color(muted).child(absinthe_i18n::tr!("agentsSettings.up_to_date")))
                            }
                        })
                        .child(div().flex_1())
                        .child(actions),
                )
                .when_some(if let Detection::Broken { message } = d { Some(message.clone()) } else { None }, |s, m| s.child(div().text_size(px(12.)).text_color(theme.danger).child(m)))
        });
        out.children(cards)
    }
}

/// The shipped table's labels are French; the user's own are shown as written.
fn method_label(label: &str) -> String {
    match label {
        "Mettre à jour" => absinthe_i18n::tr!("rs.agents.update_label").into(),
        "Installeur officiel" => absinthe_i18n::tr!("rs.agents.official_installer").into(),
        "Pour AbsintheIDE" => absinthe_i18n::tr!("rs.agents.for_absinthe").into(),
        other => other.to_string(),
    }
}

/// `line`, shown and confirmed, typed in a new terminal of the window's project (`agent_terminal`).
fn run_line(title: String, ide: bool, line: String, window: &mut Window, cx: &mut App) {
    use crate::ui::dialog::{self, Answer, Confirm};
    let body = if ide { absinthe_i18n::tr!("agentsSettings.this_line_will_be_typed") } else { absinthe_i18n::tr!("agentsSettings.this_line_will_be_typed_2") };
    let c = Confirm { title, body: Some(body.into()), code: Some(line.clone()), confirm_label: absinthe_i18n::tr!("agentsSettings.type_in_a_terminal").into(), primary: true, ..Default::default() };
    let asked = dialog::confirm(c, window, cx);
    let wb = crate::workbench::of_window(window, cx);
    window
        .spawn(cx, async move |cx| {
            if asked.await == Ok(Answer::Yes) {
                wb.update_in(cx, |w, window, cx| {
                    let root = w.project.root.clone();
                    w.typed_terminal(&root, line, window, cx)
                })
                .ok();
            }
        })
        .detach();
}

#[cfg(test)]
mod tests {
    #[test]
    fn newer_compares_numbers_not_text() {
        assert!(super::is_newer("1.10.0", "1.9.3"));
        assert!(super::is_newer("v2.0", "1.99.99"));
        assert!(!super::is_newer("1.2.0-beta", "1.2.0"));
        assert!(!super::is_newer("1.2", "1.2.0"));
    }
}
