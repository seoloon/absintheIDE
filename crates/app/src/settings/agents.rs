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
}

impl Agents {
    pub fn new(shell: Arc<Shell>, cx: &mut Context<Self>) -> Self {
        // shortcut: the user's `agents.toml` is read from the GPUI app's data folder (the Tauri app's `<config>`).
        let user = std::fs::read_to_string(shell.store.data_dir().join("agents.toml")).ok();
        let specs = load_specs(BUILTIN, user.as_deref()).unwrap_or_default();
        let mut this = Self { shell, specs, found: None };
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
        // shortcut: « Vérifier les mises à jour » asks the npm registry (`agent_latest`); inert until an HTTP client is in the app.
        out = out.child(h_flex().child(small("agents-check", Some(icon(IconName::RefreshCw, 14.)), absinthe_i18n::tr!("agentsSettings.check_for_updates"), cx)));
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
            // shortcut: « Installer », « Mettre à jour » and « Se connecter » type their line in a visible terminal after a
            // confirmation (`agent_terminal`); shown, inert, until the agents are ported (step 3).
            let actions = h_flex()
                .gap_2()
                .when(missing && install > 0, |s| {
                    s.child(small(SharedString::from(format!("ag-install-{id}")), Some(icon(IconName::Download, 14.)), if install == 1 { absinthe_i18n::tr!("agentsSettings.install_2") } else { absinthe_i18n::tr!("agentsSettings.install_3") }, cx))
                })
                .when(!missing && updates > 0, |s| {
                    s.child(small(SharedString::from(format!("ag-update-{id}")), Some(icon(IconName::RefreshCw, 14.)), if updates == 1 { absinthe_i18n::tr!("agentsSettings.update_2") } else { absinthe_i18n::tr!("agentsSettings.update_3") }, cx))
                })
                .when(matches!(d, Detection::NeedsAuth { .. }) && spec.login_command.is_some(), |s| {
                    s.child(small(SharedString::from(format!("ag-login-{id}")), Some(icon(IconName::LogIn, 14.)), absinthe_i18n::tr!("agentsSettings.sign_in"), cx))
                })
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
                        .child(div().flex_1())
                        .child(actions),
                )
                .when_some(if let Detection::Broken { message } = d { Some(message.clone()) } else { None }, |s, m| s.child(div().text_size(px(12.)).text_color(theme.danger).child(m)))
        });
        out.children(cards)
    }
}
