//! « Modules » (`ModulesPanel.tsx`): the language and debug servers shipped with the IDE, their version, where they
//! come from, their size and their running servers.
use std::sync::Arc;

use absinthe_core::events::LspState;
use absinthe_lsp::resolve::{Module, Source};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::section;
use crate::shell::Shell;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, Variant};

/// `stateLabel` of `ServerStatus.tsx`.
pub fn state_label(s: &LspState) -> String {
    match s {
        LspState::Starting => absinthe_i18n::tr!("serverStatus.starting").into(),
        LspState::Running { busy: true } => absinthe_i18n::tr!("serverStatus.analyzing").into(),
        LspState::Running { busy: false } => absinthe_i18n::tr!("serverStatus.ready").into(),
        LspState::Restarting { attempt } => absinthe_i18n::tr!("serverStatus.restarted_3", attempt = attempt),
        LspState::Failed { .. } => absinthe_i18n::tr!("serverStatus.failed").into(),
        LspState::Stopped => absinthe_i18n::tr!("serverStatus.stopped").into(),
        LspState::Restricted => absinthe_i18n::tr!("serverStatus.restricted_mode_not_started").into(),
    }
}

fn source_label(s: Source) -> &'static str {
    match s {
        Source::Bundled => absinthe_i18n::tr!("modulesPanel.shipped_version"),
        Source::Updated => absinthe_i18n::tr!("modulesPanel.updated"),
        Source::System => absinthe_i18n::tr!("modulesPanel.system_path"),
        Source::User => absinthe_i18n::tr!("modulesPanel.custom_languages_toml"),
        Source::Missing => absinthe_i18n::tr!("modulesPanel.not_installed"),
    }
}

fn megabytes(bytes: u64) -> String {
    let v = ((bytes as f64 / 1e6) * 10.).round() / 10.;
    let s = v.to_string();
    absinthe_i18n::tr!("modulesPanel.mb", value = if absinthe_i18n::language() == "fr" { s.replace('.', ",") } else { s })
}

pub struct Modules {
    shell: Arc<Shell>,
    modules: Option<Vec<Module>>,
}

impl Modules {
    pub fn new(shell: Arc<Shell>, cx: &mut Context<Self>) -> Self {
        let mut this = Self { shell, modules: None };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        cx.spawn(async move |this, cx| {
            let modules = cx.background_executor().spawn(async move { shell.modules() }).await;
            this.update(cx, |this, cx| {
                this.modules = Some(modules);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The running servers of a module, with their state: « rust-analyzer (Prêt) · taplo ».
    fn running(&self, m: &Module) -> String {
        let states = self.shell.server_states();
        m.servers
            .iter()
            .map(|s| {
                let of: Vec<String> = states.iter().filter(|(k, _)| k.split('@').next() == Some(s.as_str())).map(|(_, st)| state_label(st)).collect();
                if of.is_empty() { s.clone() } else { format!("{s} ({})", of.join(", ")) }
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// The module's folder (shipped or updated), in the system's file manager.
    fn module_dir(&self, m: &Module) -> Option<std::path::PathBuf> {
        let updated = self.shell.dirs.updated.as_ref().map(|d| d.join(&m.id)).filter(|d| d.is_dir());
        updated.or_else(|| self.shell.dirs.bundled.as_ref().map(|d| d.join(&m.id)).filter(|d| d.is_dir()))
    }
}

impl Render for Modules {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let head = v_flex()
            .child(section(absinthe_i18n::tr!("modulesPanel.language_and_debug_servers"), true, cx))
            .child(div().pb_2().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(absinthe_i18n::tr!("modulesPanel.shipped_with_the_ide_update")));
        let Some(modules) = &self.modules else {
            return head.child(div().py_3().text_size(px(12.)).text_color(muted).child(absinthe_i18n::tr!("modulesPanel.loading")));
        };
        let rows = modules.iter().enumerate().map(|(n, m)| {
            let missing = m.source == Source::Missing;
            let update_label = if m.shipped { absinthe_i18n::tr!("modulesPanel.update") } else { absinthe_i18n::tr!("modulesPanel.reinstall_the_ide_s_version") };
            let source = if m.shipped || m.source != Source::Updated { source_label(m.source) } else { absinthe_i18n::tr!("modulesPanel.installed") };
            let size = if m.size > 0 { format!(" · {}", megabytes(m.size)) } else { String::new() };
            let id = m.id.clone();
            // shortcut: « Mettre à jour », « Installer », « Revenir à la version livrée » and « Désinstaller » run the shipped
            // `fetch-servers.mjs` (`change_module` of the Tauri app); shown, inert, until it is ported to the shell.
            let buttons = h_flex()
                .flex_shrink_0()
                .gap_2()
                .when(m.source == Source::Updated, |s| {
                    s.child(button(SharedString::from(format!("mod-reset-{id}")), if m.shipped { absinthe_i18n::tr!("modulesPanel.revert_to_the_shipped_version") } else { absinthe_i18n::tr!("modulesPanel.uninstall_2") }, Variant::Secondary, true, cx))
                })
                .child(button(SharedString::from(format!("mod-update-{id}")), if missing { absinthe_i18n::tr!("modulesPanel.install") } else { update_label }, Variant::Secondary, true, cx));
            let row = h_flex()
                .id(SharedString::from(format!("mod-{id}")))
                .flex_wrap()
                .items_center()
                .gap_x_6()
                .gap_y_2()
                .py_3()
                .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                .child(
                    v_flex()
                        .min_w(px(220.))
                        .flex_1()
                        .gap(px(2.))
                        .child(
                            h_flex()
                                .gap(px(4.))
                                .items_baseline()
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .child(m.id.clone())
                                .child(div().font_family("JetBrains Mono").text_size(px(12.)).text_color(muted).child(m.version.clone().unwrap_or_else(|| absinthe_i18n::tr!("modulesPanel.not_found").into()))),
                        )
                        .child(div().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(format!("{source}{size}")))
                        .child(div().truncate().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(format!("{} {}", absinthe_i18n::tr!("modulesPanel.servers"), self.running(m)))),
                )
                .child(buttons);
            let dir = (m.size > 0).then(|| self.module_dir(m)).flatten();
            let (missing, updated, shipped) = (missing, m.source == Source::Updated, m.shipped);
            menu::context(row, move |_, _| {
                let mut items = vec![if missing {
                    Entry::item(absinthe_i18n::tr!("modulesPanel.install"), |_, _| {}).icon(IconName::PackagePlus).disabled(true)
                } else {
                    Entry::item(if shipped { absinthe_i18n::tr!("modulesPanel.update") } else { absinthe_i18n::tr!("modulesPanel.reinstall_the_ide_s_version") }, |_, _| {}).icon(IconName::CircleArrowUp).disabled(true)
                }];
                if updated {
                    items.push(if shipped {
                        Entry::item(absinthe_i18n::tr!("modulesPanel.revert_to_the_shipped_version"), |_, _| {}).icon(IconName::RotateCcw).disabled(true)
                    } else {
                        Entry::item(absinthe_i18n::tr!("modulesPanel.uninstall_2"), |_, _| {}).icon(IconName::PackageMinus).disabled(true)
                    });
                }
                if let Some(dir) = dir.clone() {
                    items.push(Entry::item(absinthe_i18n::tr!("modulesPanel.open_module_folder"), move |_, cx| cx.open_with_system(&dir)).icon(IconName::FolderOpen));
                }
                items
            })
        });
        head.children(rows)
    }
}
