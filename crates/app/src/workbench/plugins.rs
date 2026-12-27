//! The plugins in the window: their commands, panels and shortcuts, their entries at the
//! bottom of the menus, and what their code asks (notices, edits of open editors, choices, terminals).
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use absinthe_i18n::tr;
use absinthe_plugins::manifest::CommandDecl;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{register_panel, DockPlacement, PanelId, PanelInfo};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use super::{add, handle, Restoring, Workbench};
use crate::plugins::PluginPanel;
use crate::shell::plugins::Action;
use crate::ui::menu::Entry;
use crate::ui::{button, Tipped as _, Variant};

type Panels = Rc<RefCell<Vec<WeakEntity<PluginPanel>>>>;

/// Each window's link to the plugins and its open panels (restored ones included).
#[derive(Default)]
struct Windows(HashMap<AnyWindowHandle, (u64, Panels)>);

impl Global for Windows {}

/// What a notice offers to do; with one, it stays until answered.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Offer {
    /// The plugins' updates, in Settings.
    Updates,
    Restart,
}

/// A window's plugins: its id for their code, its panels, the notices shown.
pub(super) struct WindowPlugins {
    pub(super) id: u64,
    panels: Panels,
    notices: Vec<(u64, String, String, Option<Offer>)>,
    next: u64,
    /// The shortcuts as of a plugins generation and a `keybindings.json` time.
    bindings: Option<((u64, Option<std::time::SystemTime>), Rc<Vec<crate::plugins::Binding>>)>,
    /// What the plugins were last told: the open editors, the active one and its selection (`plugin_watch`).
    seen: Seen,
    _actions: Task<()>,
}

#[derive(Default, PartialEq)]
struct Seen {
    open: std::collections::BTreeSet<std::path::PathBuf>,
    active: Option<std::path::PathBuf>,
    /// The selection, in bytes (the cursor when empty).
    selection: Option<std::ops::Range<usize>>,
}

pub(super) fn register(cx: &mut App) {
    register_panel(cx, "plugin", |ctx, window, cx| {
        let project = cx.global::<Restoring>().project.clone();
        let (id, panels) = cx.global::<Windows>().0.get(&window.window_handle()).cloned().unwrap_or_default();
        let info = match ctx.info() {
            PanelInfo::Panel(v) => v.clone(),
            _ => serde_json::Value::Null,
        };
        let s = |k: &str| info[k].as_str().unwrap_or_default().to_string();
        let panel = cx.new(|cx| PluginPanel::new(project, id, s("plugin"), s("panel"), s("title"), window, cx));
        panels.borrow_mut().push(panel.downgrade());
        handle(panel)
    });
}

impl WindowPlugins {
    /// Made before the layout loads: its panels find the window's id.
    pub(super) fn new(project: &crate::shell::Project, window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let (id, mut actions) = project.plugin_window();
        let panels = Panels::default();
        cx.default_global::<Windows>().0.insert(window.window_handle(), (id, panels.clone()));
        let listening = cx.spawn_in(window, async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(action) = actions.next().await {
                if this.update_in(cx, |w, window, cx| w.on_plugin_action(action, window, cx)).is_err() {
                    break;
                }
            }
        });
        Self { id, panels, notices: Vec::new(), next: 0, bindings: None, seen: Seen::default(), _actions: listening }
    }
}

/// Tells the programs the active plugins `require` that are not found; looked for off the UI.
pub(super) fn check_requires(project: &crate::shell::Project, cx: &mut Context<Workbench>) {
    let merged = project.shell().plugins_merged(Some(&project.root));
    let wanted: Vec<(String, String)> = merged.requires.iter().map(|r| (r.plugin.clone(), r.item.clone())).collect();
    if wanted.is_empty() {
        return;
    }
    let missing = cx.background_spawn(async move { wanted.into_iter().filter(|(_, program)| absinthe_project::detect::which(program).is_none() && !(program == "java" && std::env::var_os("JAVA_HOME").is_some())).collect::<Vec<_>>() });
    cx.spawn(async move |this, cx| {
        let missing = missing.await;
        this.update(cx, |w, cx| missing.into_iter().for_each(|(plugin, name)| w.notice(plugin, tr!("rs.app.notice.program_missing", name = name.as_str()).to_string(), cx))).ok();
    })
    .detach();
}

/// The command `id` (`<plugin>.<name>`) and its plugin, among the active ones.
fn find(merged: &absinthe_plugins::contributions::Merged, id: &str) -> Option<(String, CommandDecl)> {
    merged.commands.iter().find(|c| c.item.id == id).map(|c| (c.plugin.clone(), c.item.clone()))
}

impl Workbench {
    fn on_plugin_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Notice { plugin, message } => self.notice(plugin, message, cx),
            Action::Panel { plugin, panel, message } => {
                let open: Vec<Entity<PluginPanel>> = self.plugins.panels.borrow().iter().filter_map(|p| p.upgrade()).filter(|p| p.read(cx).plugin == plugin && p.read(cx).panel == panel).collect();
                for p in open {
                    p.update(cx, |p, cx| p.show(&message, false, false, window, cx));
                }
            }
            Action::Terminal { line, opened } => {
                let root = self.project.root.clone();
                self.typed_terminal_told(&root, line, opened, window, cx);
            }
            Action::Pick { plugin, title, items, answer } => {
                let items = items.into_iter().enumerate().map(|(i, label)| crate::ui::picker::PickItem::new(i.to_string(), label, None)).collect();
                let asked = crate::ui::picker::pick(format!("{title} · {plugin}"), String::new(), items, None, window, cx);
                cx.spawn(async move |_, _| {
                    let chosen = asked.await.ok().flatten().and_then(|k| k.parse().ok());
                    let _ = answer.send(chosen);
                })
                .detach();
            }
            Action::Status => cx.notify(),
            Action::Clipboard(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Action::Reveal { path, system: true } => cx.reveal_path(&path),
            Action::Reveal { path, system: false } => self.reveal_file(path, window, cx),
            Action::Stale => crate::ui::dialog::prune(window, cx),
            Action::Open { path, line, character } => self.open(path, Some((line, character)), window, cx),
            Action::Ask { plugin, message, buttons, answer, waiting } => {
                use crate::ui::dialog::{Answer, Confirm, confirm};
                let mut buttons = buttons.into_iter();
                let confirm_label = buttons.next().unwrap_or_else(|| tr!("rs.app.plugins.ok").into());
                let asked = confirm(Confirm { title: plugin, body: Some(message), confirm_label, alt_label: buttons.next(), primary: true, waiting: Some(waiting), ..Default::default() }, window, cx);
                cx.spawn(async move |_, _| {
                    let _ = answer.send(match asked.await {
                        Ok(Answer::Yes) => Some(0),
                        Ok(Answer::Alt) => Some(1),
                        _ => None,
                    });
                })
                .detach();
            }
            Action::Prompt { plugin, title, placeholder, value, answer, waiting } => {
                use crate::ui::dialog::{Prompt, prompt};
                // The extension first, in Absinthe's words: what it asks cannot pass for Absinthe's.
                let asked = prompt(Prompt { title: plugin, body: Some(title), placeholder: Some(placeholder), initial: value, confirm_label: tr!("rs.app.plugins.ok").into(), waiting: Some(waiting), ..Default::default() }, window, cx);
                cx.spawn(async move |_, _| {
                    let _ = answer.send(asked.await.ok().flatten());
                })
                .detach();
            }
            Action::InstallTool { plugin, message, answer, waiting } => {
                use crate::ui::dialog::{Answer, Confirm, confirm};
                let asked = confirm(Confirm { title: plugin, body: Some(message), confirm_label: tr!("rs.app.plugins.install").into(), cancel_label: Some(tr!("rs.app.plugins.refuse").into()), primary: true, waiting: Some(waiting), deliberate: true, ..Default::default() }, window, cx);
                cx.spawn(async move |_, _| {
                    if let Ok(chosen) = asked.await {
                        let _ = answer.send(chosen == Answer::Yes);
                    }
                })
                .detach();
            }
            Action::PickProgram { plugin, title, answer } => {
                let prompt = tr!("rs.app.plugins.pick_program_title", plugin = plugin.as_str(), title = title.as_str());
                let asked = cx.prompt_for_paths(gpui_kit::PathPromptOptions { files: true, directories: false, multiple: false, prompt: Some(prompt.into()) });
                cx.spawn(async move |_, _| {
                    let chosen = asked.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next());
                    let _ = answer.send(chosen);
                })
                .detach();
            }
            Action::Insert { text } => match self.last_editor(window, cx) {
                Some(editor) => editor.update(cx, |e, cx| e.insert_text(&text, window, cx)),
                None => self.notice("Plugin".into(), tr!("pluginHost.open_to_insert").to_string(), cx),
            },
            Action::Edit { path, edits } => {
                // Only an open editor: the change is a local one, undone by Ctrl+Z, saved by the user.
                let file = self.project.root.join(&path);
                let shown = self.editors.borrow().get(&file).filter(|(id, _)| self.area.read(cx).panel(*id).is_some()).and_then(|(_, e)| e.upgrade());
                match shown {
                    Some(editor) => {
                        let pos = |line, character| lsp_types::Position { line, character };
                        let edits: Vec<lsp_types::TextEdit> = edits.into_iter().map(|e| lsp_types::TextEdit { range: lsp_types::Range { start: pos(e.start_line, e.start_character), end: pos(e.end_line, e.end_character) }, new_text: e.text }).collect();
                        editor.update(cx, |e, cx| e.apply_lsp_edits(&edits, window, cx));
                    }
                    None => self.notice("Plugin".into(), tr!("pluginHost.open_to_edit_it", path = path), cx),
                }
            }
        }
    }

    /// A notice at the bottom right for 8 s; the last four are shown.
    pub(crate) fn notice(&mut self, plugin: String, message: String, cx: &mut Context<Self>) {
        self.push_notice(plugin, message, None, cx);
    }

    /// A notice with a button, kept until it is used or closed; the same offer is not stacked twice.
    pub(crate) fn ask_notice(&mut self, plugin: String, message: String, offer: Offer, cx: &mut Context<Self>) {
        self.plugins.notices.retain(|n| n.3 != Some(offer));
        self.push_notice(plugin, message, Some(offer), cx);
    }

    fn push_notice(&mut self, plugin: String, message: String, offer: Option<Offer>, cx: &mut Context<Self>) {
        self.plugins.next += 1;
        let id = self.plugins.next;
        let notices = &mut self.plugins.notices;
        if notices.len() > 3 {
            // An offer is not pushed out by passing messages.
            let oldest = notices.iter().position(|n| n.3.is_none()).unwrap_or(0);
            notices.remove(oldest);
        }
        notices.push((id, plugin, message, offer));
        cx.notify();
        if offer.is_some() {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(8)).await;
            this.update(cx, |w, cx| {
                w.plugins.notices.retain(|n| n.0 != id);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The notices (`fixed bottom-10 right-3 w-72`): « plugin · message ».
    pub(super) fn plugin_notices(&self, cx: &mut Context<Self>) -> Option<Div> {
        let downloads = self.project.shell().downloads();
        if self.plugins.notices.is_empty() && downloads.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        let raised = crate::style::tokens(cx).surface_raised;
        let shadow = crate::style::tokens(cx).shadow_float();
        let card = || div().rounded(px(8.)).border_1().border_color(theme.border).bg(raised).shadow(shadow.clone()).px_3().py_2().text_size(px(12.)).line_height(px(16.));
        let line = |head: String, message: String| {
            let head = format!("{head} · ");
            let muted = HighlightStyle { color: Some(theme.muted_foreground), ..Default::default() };
            StyledText::new(format!("{head}{message}")).with_highlights([(0..head.len(), muted)])
        };
        let downloading = downloads.into_iter().map(|(plugin, tool, done, total)| {
            let ratio = (done as f32 / total.max(1) as f32).min(1.);
            let message = if done >= total && total > 0 {
                tr!("rs.app.notice.installing", name = tool.as_str())
            } else {
                tr!("rs.app.notice.downloading", name = tool.as_str(), percent = (ratio * 100.) as u64, size = crate::settings::modules::megabytes(total))
            };
            card().child(line(plugin, message)).child(div().mt_2().h(px(4.)).rounded_full().bg(theme.border).child(div().h_full().rounded_full().bg(theme.primary).w(relative(ratio))))
        });
        let notices = self.plugins.notices.iter().map(|(id, plugin, message, offer)| {
            let (id, offer) = (*id, *offer);
            let notice = card().child(line(plugin.clone(), message.clone())).children(offer.map(|offer| {
                let label = match offer {
                    Offer::Updates => tr!("rs.app.notice.show_updates"),
                    Offer::Restart => tr!("rs.app.notice.restart"),
                };
                let later = button(("notice-later", id), tr!("rs.app.notice.later"), Variant::Ghost, true, cx);
                let act = button(("notice-act", id), label, Variant::Primary, true, cx);
                h_flex()
                    .mt_2()
                    .gap_2()
                    .justify_end()
                    .child(later.on_click(cx.listener(move |w, _, _, cx| w.drop_notice(id, cx))))
                    .child(act.on_click(cx.listener(move |w, _, window, cx| {
                        w.drop_notice(id, cx);
                        match offer {
                            Offer::Updates => {
                                w.show_settings(crate::settings::Tab::Plugins, window, cx).update(cx, |t, cx| t.show_updates(cx));
                            }
                            Offer::Restart => crate::updates::restart(w.project.shell().clone(), window, cx),
                        }
                    })))
            }));
            crate::ui::entrance(notice, ElementId::NamedInteger("notice-in".into(), id), 200, 6.)
        });
        let notices: Vec<_> = notices.collect();
        Some(v_flex().absolute().bottom(px(40.)).right(px(12.)).w(px(288.)).gap_2().children(downloading).children(notices))
    }

    fn drop_notice(&mut self, id: u64, cx: &mut Context<Self>) {
        self.plugins.notices.retain(|n| n.0 != id);
        cx.notify();
    }

    /// `runPluginCommand`: in a terminal, or by the plugin's code; its answer (or its failure) in a dialog.
    pub(crate) fn run_plugin_command(&mut self, plugin: String, command: CommandDecl, file: Option<PathBuf>, selection: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &command.panel {
            return self.toggle_plugin_panel(&plugin, panel, window, cx);
        }
        let title = command.title.clone();
        let show = |title: String, text: String, window: &mut Window, cx: &mut App| {
            use crate::ui::dialog::{confirm, Confirm};
            drop(confirm(Confirm { title, code: Some(text), confirm_label: tr!("pluginHost.close").into(), primary: true, ..Default::default() }, window, cx));
        };
        if command.terminal.is_some() {
            match self.project.plugin_terminal_line(&plugin, &command, file.as_deref(), selection.as_deref()) {
                Ok(line) => {
                    let root = self.project.root.clone();
                    self.typed_terminal(&root, line, window, cx);
                }
                Err(e) => show(title, e, window, cx),
            }
            return;
        }
        let name = command.id.strip_prefix(&format!("{plugin}.")).unwrap_or(&command.id).to_string();
        let running = self.project.plugin_run_command(self.plugins.id, plugin, name, file, selection);
        cx.spawn_in(window, async move |_, cx| {
            let text = match running.await {
                Some(Ok(output)) => output,
                Some(Err(e)) => e,
                None => return,
            };
            if !text.is_empty() {
                cx.update(|window, cx| show(title, text, window, cx)).ok();
            }
        })
        .detach();
    }

    /// What Discord shows of this window: the project, and the language of its last editor.
    pub(crate) fn presence(&self, window: AnyWindowHandle, cx: &App) -> (String, Option<String>) {
        let last = cx.try_global::<super::group::LastEditor>().and_then(|l| l.0.get(&window).cloned());
        let editor = last.filter(|p| self.area.read(cx).panel(p.panel_id(cx)).is_some()).and_then(|p| p.view().downcast::<crate::editor::EditorPanel>().ok());
        (self.project.name.to_string(), editor.map(|e| crate::editor::language_name(e.read(cx).path())))
    }

    /// The active editor's file and selected text, as a command gets them.
    fn plugin_context(&self, window: &Window, cx: &App) -> (Option<PathBuf>, Option<String>) {
        let editor = self.last_editor(window, cx);
        editor.map(|e| (Some(e.read(cx).path().to_path_buf()), e.read(cx).selection(cx))).unwrap_or_default()
    }

    /// The last editor focused: a panel, the palette or a menu may have the focus now.
    fn last_editor(&self, window: &Window, cx: &App) -> Option<Entity<crate::editor::EditorPanel>> {
        let last = cx.try_global::<super::group::LastEditor>().and_then(|l| l.0.get(&window.window_handle()).cloned());
        last.filter(|p| self.area.read(cx).panel(p.panel_id(cx)).is_some()).and_then(|p| p.view().downcast::<crate::editor::EditorPanel>().ok())
    }

    /// The palette's or a shortcut's command `id`.
    pub(super) fn run_plugin(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((plugin, command)) = find(&self.project.shell().plugins_merged(Some(&self.project.root)), id) else { return };
        let (file, selection) = self.plugin_context(window, cx);
        self.run_plugin_command(plugin, command, file, selection, window, cx);
    }

    /// The extensions' texts in the status bar. They shrink first: Absinthe's own items never leave the bar for them.
    pub(super) fn plugin_status(&self, cx: &mut Context<Self>) -> Option<Div> {
        let items = self.project.shell().plugin_status(&self.project.root);
        if items.is_empty() {
            return None;
        }
        let theme = cx.theme().clone();
        Some(h_flex().min_w_0().flex_shrink_1().gap_1().overflow_hidden().children(items.into_iter().map(|(plugin, item)| {
            let tip = match &item.tooltip {
                Some(t) => format!("{t} · {plugin}"),
                None => plugin.clone(),
            };
            let base = h_flex()
                .id(SharedString::from(format!("status-plugin-{plugin}-{}", item.id)))
                .h_6()
                .px_2()
                .min_w_0()
                .items_center()
                .rounded(px(6.))
                .text_size(px(11.5))
                .text_color(theme.muted_foreground)
                .tip(crate::ui::Side::Top, tip, None::<&str>)
                .child(div().truncate().child(item.text));
            match item.command {
                Some(id) => base.hover(|s| s.bg(theme.list_hover).text_color(theme.foreground)).on_click(cx.listener(move |w, _, window, cx| w.run_plugin(&id, window, cx))),
                None => base,
            }
        })))
    }

    /// The window's panel `panel` of `plugin`, if open.
    fn plugin_panel(&self, plugin: &str, panel: &str, cx: &App) -> Option<Entity<PluginPanel>> {
        self.plugins.panels.borrow().iter().filter_map(|p| p.upgrade()).find(|p| p.read(cx).plugin == plugin && p.read(cx).panel == panel && self.area.read(cx).panel(PanelId::from(p.entity_id())).is_some())
    }

    pub(super) fn plugin_panel_shown(&self, plugin: &str, panel: &str, cx: &App) -> bool {
        self.plugin_panel(plugin, panel, cx).is_some_and(|p| p.read(cx).active)
    }

    /// The tool bar's button and a command's `panel`: shown or closed.
    pub(super) fn toggle_plugin_panel(&mut self, plugin: &str, panel: &str, window: &mut Window, cx: &mut Context<Self>) {
        match self.plugin_panel(plugin, panel, cx) {
            Some(p) if p.read(cx).active => self.close_panel(p.downgrade(), window, cx),
            _ => self.show_plugin_panel(plugin, panel, window, cx),
        }
    }

    /// « Ouvrir le panneau … »: the one already open, or a new one where the plugin puts it.
    pub(super) fn show_plugin_panel(&mut self, plugin: &str, panel: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.plugin_panel(plugin, panel, cx) {
            return self.area.update(cx, |a, cx| a.select_panel(PanelId::from(p.entity_id()), window, cx));
        }
        let merged = self.project.shell().plugins_merged(Some(&self.project.root));
        let Some(decl) = merged.panels.iter().find(|p| p.plugin == plugin && p.item.id == panel).map(|p| p.item.clone()) else { return };
        let title = decl.label(absinthe_i18n::language() == "fr").to_string();
        let (project, id) = (self.project.clone(), self.plugins.id);
        let view = cx.new(|cx| PluginPanel::new(project, id, plugin.into(), panel.into(), title, window, cx));
        self.plugins.panels.borrow_mut().push(view.downgrade());
        match decl.left() {
            true => add(&self.area, view, DockPlacement::Left, Some(px(256.)), window, cx),
            false => add(&self.area, view, DockPlacement::Center, None, window, cx),
        }
    }

    /// A plugin's shortcut (`keysMatch` on `keydown`): the built-in ones were matched before, as actions.
    pub(super) fn plugin_key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if e.is_held {
            return false;
        }
        let shell = self.project.shell().clone();
        let file = shell.store.data_dir().join(absinthe_core::settings::KEYBINDINGS);
        let key = (shell.plugins_generation(), std::fs::metadata(&file).and_then(|m| m.modified()).ok());
        let bindings = match &self.plugins.bindings {
            Some((k, b)) if *k == key => b.clone(),
            _ => {
                let merged = shell.plugins_merged(Some(&self.project.root));
                let b = Rc::new(crate::plugins::bindings(&merged, &crate::plugins::user_keybindings(shell.store.data_dir())).0);
                self.plugins.bindings = Some((key, b.clone()));
                b
            }
        };
        let Some(command) = bindings.iter().find(|b| b.combo.matches(&e.keystroke)).map(|b| b.command.clone()) else { return false };
        self.run_plugin(&command, window, cx);
        true
    }

    /// `document-opened` / `document-saved` / `document-changed` for the plugins that asked.
    pub(crate) fn plugin_event(&self, event: &'static str, path: &Path) {
        self.project.plugin_event(self.plugins.id, event, path, crate::plugins::language_id(path), None);
    }

    /// At each render: tells the plugins an editor closed, the active editor changed, or its selection moved.
    pub(super) fn plugin_watch(&mut self, window: &Window, cx: &App) {
        let area = self.area.read(cx);
        let open = self.editors.borrow().iter().filter(|(_, (id, _))| area.panel(*id).is_some()).map(|(p, _)| p.clone()).collect();
        let last = cx.try_global::<super::group::LastEditor>().and_then(|l| l.0.get(&window.window_handle()).cloned());
        let editor = last.filter(|p| area.panel(p.panel_id(cx)).is_some()).and_then(|p| p.view().downcast::<crate::editor::EditorPanel>().ok());
        let (active, selection) = match &editor {
            Some(e) => (Some(e.read(cx).path().to_path_buf()), Some(e.read(cx).selection_mark(cx))),
            None => (None, None),
        };
        let now = Seen { open, active, selection };
        if now == self.plugins.seen {
            return;
        }
        let before = std::mem::replace(&mut self.plugins.seen, now);
        let now = &self.plugins.seen;
        for gone in before.open.difference(&now.open) {
            self.plugin_event("document-closed", gone);
        }
        if let Some(path) = &now.active {
            if before.active != now.active {
                self.plugin_event("active-editor-changed", path);
            } else if before.selection != now.selection {
                let text = editor.as_ref().and_then(|e| e.read(cx).selection(cx));
                self.project.plugin_event(self.plugins.id, "selection-changed", path, crate::plugins::language_id(path), text);
            }
        }
    }
}

/// The plugins' group at the bottom of a context menu (`pluginMenu`): empty when none. `place` is `editor`,
/// `editor-tab`, `explorer` or `problems`; `file` the file the menu is about (a folder has no language).
pub(crate) fn menu(place: &str, file: &Path, folder: bool, selection: Option<String>, window: &Window, cx: &App) -> Vec<Entry> {
    let wb = super::of_window(window, cx);
    let Some(w) = wb.upgrade() else { return Vec::new() };
    let project = &w.read(cx).project;
    let merged = project.shell().plugins_merged(Some(&project.root));
    let language = (!folder).then(|| crate::plugins::language_id(file));
    let found: Vec<(String, CommandDecl)> = merged
        .menus
        .iter()
        .filter(|m| m.item.place == place && m.item.when.as_ref().is_none_or(|when| Some(when.as_str()) == language.as_ref().map(|l| format!("language:{l}")).as_deref()))
        .flat_map(|m| merged.commands.iter().filter(|c| c.item.id == m.item.command).map(|c| (c.plugin.clone(), c.item.clone())))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let mut items = vec![Entry::Separator];
    for (plugin, command) in found {
        let (wb, file, selection) = (wb.clone(), file.to_path_buf(), selection.clone());
        let title = command.title.clone();
        items.push(Entry::item(title, move |window, cx| drop(wb.update(cx, |w, cx| w.run_plugin_command(plugin.clone(), command.clone(), Some(file.clone()), selection.clone(), window, cx)))).icon(IconName::Package));
    }
    items
}

/// `document-opened` / `document-saved` from a panel of `window`.
pub(crate) fn document_event(event: &'static str, path: &Path, window: &Window, cx: &App) {
    if let Some(w) = super::of_window(window, cx).upgrade() {
        w.read(cx).plugin_event(event, path);
    }
}
