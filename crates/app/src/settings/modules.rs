//! « Modules »: the language and debug servers shipped with the IDE, their version, where they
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
use crate::shell::plugins::tool_ref_of_module;
use crate::ui::menu::{self, Entry};
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::{button, Variant};

/// What a module change does: its label while it runs, the title of its failure.
#[derive(Clone, Copy)]
enum Change {
    Update,
    Install,
    Reset,
    Uninstall,
}

/// A server's state, in words.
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

pub(crate) fn megabytes(bytes: u64) -> String {
    let v = ((bytes as f64 / 1e6) * 10.).round() / 10.;
    let s = v.to_string();
    absinthe_i18n::tr!("modulesPanel.mb", value = if absinthe_i18n::language() == "fr" { s.replace('.', ",") } else { s })
}

pub struct Modules {
    shell: Arc<Shell>,
    modules: Option<Vec<Module>>,
    /// The module being changed, and what « … en cours » says.
    busy: Option<(String, &'static str)>,
}

impl Modules {
    pub fn new(shell: Arc<Shell>, cx: &mut Context<Self>) -> Self {
        let mut this = Self { shell, modules: None, busy: None };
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

    /// Runs a change of module `id` off the UI thread; a failure is shown with the script's last lines.
    fn change(&mut self, id: String, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if matches!(change, Change::Update | Change::Install) && tool_ref_of_module(&id).is_some() {
            return self.offer(id, change, window, cx);
        }
        let (label, failure) = match change {
            Change::Update => (absinthe_i18n::tr!("modulesPanel.updating"), absinthe_i18n::tr!("modulesPanel.cannot_update", id = id.as_str()).to_string()),
            Change::Install => (absinthe_i18n::tr!("modulesPanel.installing"), absinthe_i18n::tr!("modulesPanel.cannot_install", id = id.as_str()).to_string()),
            Change::Reset => (absinthe_i18n::tr!("modulesPanel.reverting_to_the_shipped_version"), absinthe_i18n::tr!("modulesPanel.cannot_revert_to_the_shipped").to_string()),
            Change::Uninstall => (absinthe_i18n::tr!("modulesPanel.uninstalling"), absinthe_i18n::tr!("modulesPanel.cannot_uninstall", id = id.as_str()).to_string()),
        };
        self.busy = Some((id.clone(), label));
        cx.notify();
        let shell = self.shell.clone();
        cx.spawn_in(window, async move |this, cx| {
            let done = cx.background_executor().spawn(async move { if matches!(change, Change::Update | Change::Install) { shell.change_module(&id) } else { shell.reset_module(&id) } }).await;
            this.update_in(cx, |this, window, cx| this.changed(done, failure, window, cx)).ok();
        })
        .detach();
    }

    /// A plugin's tool is downloaded only once its card (what, how big, from where) is accepted, here.
    fn offer(&mut self, id: String, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        let (label, failure) = match change {
            Change::Install => (absinthe_i18n::tr!("modulesPanel.installing"), absinthe_i18n::tr!("modulesPanel.cannot_install", id = id.as_str()).to_string()),
            _ => (absinthe_i18n::tr!("modulesPanel.updating"), absinthe_i18n::tr!("modulesPanel.cannot_update", id = id.as_str()).to_string()),
        };
        self.busy = Some((id.clone(), label));
        cx.notify();
        let shell = self.shell.clone();
        cx.spawn_in(window, async move |this, cx| {
            let offered = cx
                .background_executor()
                .spawn({
                    let (shell, id) = (shell.clone(), id.clone());
                    async move {
                        let (plugin, tool) = tool_ref_of_module(&id).unwrap_or_default();
                        shell.tool_offer(plugin, tool)
                    }
                })
                .await;
            let done = match offered {
                Ok(offer) => {
                    let asked = this.update_in(cx, |_, window, cx| {
                        let card = Confirm { title: offer.plugin.clone(), body: Some(offer.message.clone()), confirm_label: absinthe_i18n::tr!("modulesPanel.install").into(), primary: true, deliberate: true, ..Default::default() };
                        dialog::confirm(card, window, cx)
                    });
                    let yes = match asked {
                        Ok(asked) => asked.await == Ok(Answer::Yes),
                        Err(_) => false,
                    };
                    match yes {
                        true => cx.background_executor().spawn(async move { shell.install_offered(offer) }).await,
                        false => Ok(()),
                    }
                }
                Err(e) => Err(e),
            };
            this.update_in(cx, |this, window, cx| this.changed(done, failure, window, cx)).ok();
        })
        .detach();
    }

    fn changed(&mut self, done: Result<(), String>, failure: String, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = None;
        if let Err(e) = done {
            let shown = dialog::confirm(Confirm { title: failure, code: Some(e), confirm_label: absinthe_i18n::tr!("modulesPanel.close").into(), primary: true, ..Default::default() }, window, cx);
            drop(shown);
        }
        self.refresh(cx);
    }

    /// « Désinstaller » a module the installer does not ship, after a confirmation: nothing is left of it.
    fn uninstall(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let body = if id == "git" {
            absinthe_i18n::tr!("modulesPanel.the_system_git_is_still")
        } else if id.starts_with("plugins/") {
            absinthe_i18n::tr!("modulesPanel.the_plugin_will_ask_again")
        } else {
            absinthe_i18n::tr!("modulesPanel.you_will_have_to_reinstall")
        };
        let answer = dialog::confirm(Confirm { title: absinthe_i18n::tr!("modulesPanel.uninstall", id = id.as_str()), body: Some(body.into()), confirm_label: absinthe_i18n::tr!("modulesPanel.uninstall_2").into(), ..Default::default() }, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await == Ok(Answer::Yes) {
                this.update_in(cx, |this, window, cx| this.change(id, Change::Uninstall, window, cx)).ok();
            }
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
            // A plugin's tool has no « IDE's version ».
            let update_label = match m.shipped {
                true => absinthe_i18n::tr!("modulesPanel.update"),
                false if m.id.starts_with("plugins/") => absinthe_i18n::tr!("modulesPanel.reinstall"),
                false => absinthe_i18n::tr!("modulesPanel.reinstall_the_ide_s_version"),
            };
            let source = if m.shipped || m.source != Source::Updated { source_label(m.source) } else { absinthe_i18n::tr!("modulesPanel.installed") };
            let size = if m.size > 0 { format!(" · {}", megabytes(m.size)) } else { String::new() };
            let id = m.id.clone();
            let busy = self.busy.is_some();
            let (reset, run) = (if m.shipped { Change::Reset } else { Change::Uninstall }, if missing { Change::Install } else { Change::Update });
            let act = move |b: Stateful<Div>, id: String, c: Change, cx: &mut Context<Self>| {
                b.when(busy, |b| b.opacity(0.5)).when(!busy, |b| {
                    b.on_click(cx.listener(move |this, _, window, cx| match c {
                        Change::Uninstall => this.uninstall(id.clone(), window, cx),
                        c => this.change(id.clone(), c, window, cx),
                    }))
                })
            };
            let buttons = match &self.busy {
                Some((b, label)) if *b == id => h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(crate::db::spinner("mod-spin"))
                    .child(match self.shell.downloads().into_iter().find(|(p, t, ..)| id == format!("plugins/{p}/{t}")) {
                        Some((.., done, total)) if done < total => format!("{label} {} %", done * 100 / total),
                        _ => label.to_string(),
                    }),
                _ => h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .when(m.source == Source::Updated, |s| {
                        let b = button(SharedString::from(format!("mod-reset-{id}")), if m.shipped { absinthe_i18n::tr!("modulesPanel.revert_to_the_shipped_version") } else { absinthe_i18n::tr!("modulesPanel.uninstall_2") }, Variant::Secondary, true, cx);
                        s.child(act(b, id.clone(), reset, cx))
                    })
                    .child(act(button(SharedString::from(format!("mod-update-{id}")), if missing { absinthe_i18n::tr!("modulesPanel.install") } else { update_label }, Variant::Secondary, true, cx), id.clone(), run, cx)),
            };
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
            let this = cx.weak_entity();
            menu::context(row, move |_, _| {
                let on = |c: Change| {
                    let (this, id) = (this.clone(), id.clone());
                    move |window: &mut Window, cx: &mut App| {
                        this.update(cx, |this, cx| match c {
                            Change::Uninstall => this.uninstall(id.clone(), window, cx),
                            c => this.change(id.clone(), c, window, cx),
                        })
                        .ok();
                    }
                };
                let mut items = vec![if missing {
                    Entry::item(absinthe_i18n::tr!("modulesPanel.install"), on(Change::Install)).icon(IconName::PackagePlus).disabled(busy)
                } else {
                    Entry::item(update_label, on(Change::Update)).icon(IconName::CircleArrowUp).disabled(busy)
                }];
                if updated {
                    items.push(if shipped {
                        Entry::item(absinthe_i18n::tr!("modulesPanel.revert_to_the_shipped_version"), on(Change::Reset)).icon(IconName::RotateCcw).disabled(busy)
                    } else {
                        Entry::item(absinthe_i18n::tr!("modulesPanel.uninstall_2"), on(Change::Uninstall)).icon(IconName::PackageMinus).disabled(busy)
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
