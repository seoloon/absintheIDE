//! « Sortie » (`OutputPanel.tsx`): a language server's log, chosen in the header, followed as it grows, and
//! « Redémarrer ». Git's, the agents' and the IDE's own outputs are listed too.
use absinthe_core::events::LspState;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::state_label;
use crate::shell::Project;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, Variant};

const GIT_OUTPUT: &str = "Git";
const AGENTS_OUTPUT: &str = "Agents";
const IDE_OUTPUT: &str = "Absinthe";

pub struct OutputPanel {
    project: Project,
    /// The entry chosen in the header (`selectOutput`); the first one when it is gone.
    chosen: Option<String>,
    /// The shown entry's text, and where it was read from.
    text: String,
    read: Option<String>,
    /// Lines cleared by « Effacer l'affichage »: the log's length then (the core keeps it whole).
    cleared: usize,
    scroll: ScrollHandle,
    /// Follows the end unless the user scrolled up.
    at_end: bool,
    focus: FocusHandle,
    _logs: Task<()>,
    _states: Task<()>,
    _polling: Task<()>,
}

impl EventEmitter<PanelEvent> for OutputPanel {}

impl OutputPanel {
    pub fn new(project: Project, cx: &mut Context<Self>) -> Self {
        let mut logs = project.logs_changed();
        let following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(key) = logs.next().await {
                let alive = this.update(cx, |this, cx| {
                    if this.read.as_deref() == Some(key.as_str()) {
                        this.reload(cx);
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        });
        // A server starting or stopping changes the list and the header's state.
        let mut changed = project.diagnostics_changed();
        let states = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while changed.next().await.is_some() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        // The IDE's log is a file, nothing announces its lines: read again each second while it is the one shown.
        let polling = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
            let alive = this.update(cx, |this, cx| {
                // « Agents » too: the agents' stderr grows without telling this panel.
                if matches!(this.read.as_deref(), Some(IDE_OUTPUT | AGENTS_OUTPUT)) {
                    this.reload(cx);
                }
            });
            if alive.is_err() {
                break;
            }
        });
        Self { project, chosen: None, text: String::new(), read: None, cleared: 0, scroll: ScrollHandle::new(), at_end: true, focus: cx.focus_handle(), _logs: following, _states: states, _polling: polling }
    }

    /// `selectOutput`: shows `entry` (« Afficher la sortie » of a server in the status bar).
    pub fn select(&mut self, entry: String, cx: &mut Context<Self>) {
        self.chosen = Some(entry);
        cx.notify();
    }

    /// The servers of the project, then Git's, the agents' and the IDE's outputs.
    fn entries(&self) -> Vec<(String, Option<LspState>)> {
        let mut out: Vec<(String, Option<LspState>)> = self.project.servers().into_iter().map(|(k, s)| (k, Some(s))).collect();
        out.extend([GIT_OUTPUT, AGENTS_OUTPUT, IDE_OUTPUT].map(|k| (k.to_string(), None)));
        out
    }

    /// A server's log, read again (only a server's: the other outputs are not kept by the GPUI app yet).
    fn reload(&mut self, cx: &mut Context<Self>) {
        let text = match self.read.as_deref() {
            Some(GIT_OUTPUT) => self.project.git_output(),
            Some(IDE_OUTPUT) => crate::logs::read(),
            Some(AGENTS_OUTPUT) => self.project.agents_log(),
            None => String::new(),
            Some(key) => self.project.server_log(key),
        };
        self.cleared = self.cleared.min(text.len());
        if text != self.text {
            self.text = text;
            if self.at_end {
                self.scroll.scroll_to_bottom();
            }
            cx.notify();
        }
    }

    /// Several roots of one server: the root's folder tells them apart.
    fn name(key: &str, all: &[(String, Option<LspState>)]) -> String {
        let Some((id, root)) = key.split_once('@') else { return key.to_string() };
        if all.iter().filter(|(k, _)| k.split_once('@').is_some_and(|(i, _)| i == id)).count() > 1 {
            let folder = std::path::Path::new(root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            format!("{id} · {folder}")
        } else {
            id.to_string()
        }
    }
}

impl Focusable for OutputPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for OutputPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.entries();
        let entry = self.chosen.clone().filter(|c| entries.iter().any(|(k, _)| k == c)).or_else(|| entries.first().map(|(k, _)| k.clone()));
        if entry != self.read {
            self.read = entry.clone();
            self.cleared = 0;
            self.at_end = true;
            self.reload(cx);
        }
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let state = entries.iter().find(|(k, _)| Some(k) == entry.as_ref()).and_then(|(_, s)| s.clone());
        let shown = self.text.get(self.cleared..).unwrap_or_default().to_string();
        let trigger = entry.as_ref().map(|e| {
            let all = entries.clone();
            let view = cx.entity().downgrade();
            let current = e.clone();
            menu::dropdown(
                h_flex()
                    .id("output-choose")
                    .flex_shrink_0()
                    .h_7()
                    .items_center()
                    .gap(px(6.))
                    .whitespace_nowrap()
                    .rounded(px(8.))
                    .px_2()
                    .text_size(px(12.5))
                    .hover(|s| s.bg(theme.list_hover))
                    .child(Self::name(e, &entries))
                    .child(icon(IconName::ChevronDown, 14.).text_color(muted)),
                false,
                move |_, _| {
                    all.iter()
                        .map(|(k, _)| {
                            let (view, key) = (view.clone(), k.clone());
                            Entry::check(Self::name(k, &all), *k == current, move |_, cx| drop(view.update(cx, |p, cx| p.select(key.clone(), cx))))
                        })
                        .collect()
                },
            )
        });
        let failure = match &state {
            Some(LspState::Failed { message, .. }) => Some(message.clone()),
            _ => None,
        };
        let header = h_flex()
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl_2()
            .pr(px(10.))
            .children(trigger)
            .when_some(state.as_ref(), |s, st| {
                s.child(div().flex_shrink_0().text_size(px(11.5)).text_color(if matches!(st, LspState::Failed { .. }) { theme.danger } else { muted }).child(state_label(st)))
            })
            .when_some(failure, |s, f| s.child(div().min_w_0().truncate().text_size(px(11.5)).text_color(muted).child(f)))
            .child(div().flex_1())
            .when(state.is_some(), |s| {
                let (project, key) = (self.project.clone(), entry.clone().unwrap_or_default());
                s.child(button("output-restart", absinthe_i18n::tr!("outputPanel.restart"), Variant::Secondary, true, cx).on_click(move |_, _, _| project.restart_server(&key)))
            });
        let empty = if entry.is_some() { absinthe_i18n::tr!("outputPanel.no_output_yet") } else { absinthe_i18n::tr!("outputPanel.no_language_server_has_started") };
        let body = div()
            .id("output-log")
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|this, _, _, cx| {
                // Read after the wheel moved the view: at the end (4 px) it follows again.
                let (offset, max) = (this.scroll.offset().y, this.scroll.max_offset().y);
                this.at_end = max - (-offset) < px(4.);
                cx.notify();
            }))
            .px_4()
            .pb(px(10.))
            .font_family("JetBrains Mono")
            .text_size(px(12.))
            .line_height(px(19.))
            .map(|s| if shown.is_empty() { s.text_color(muted).child(empty) } else { s.text_color(theme.foreground).child(shown.clone()) });
        let (text, all_text, key) = (shown.clone(), shown, entry.clone());
        let view = cx.entity().downgrade();
        let server = state.is_some();
        let body = menu::context(body, move |_, _| {
            let mut items = vec![
                // shortcut: the log is plain text in the GPUI app (no selection yet): « Copier la sélection » stays disabled.
                Entry::item(absinthe_i18n::tr!("outputPanel.copy_selection"), |_, _| {}).icon(IconName::Copy).disabled(true),
                {
                    let t = all_text.clone();
                    Entry::item(absinthe_i18n::tr!("outputPanel.copy_the_whole_log"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))).icon(IconName::Copy).disabled(text.is_empty())
                },
            ];
            if server || matches!(key.as_deref(), Some(GIT_OUTPUT | AGENTS_OUTPUT)) {
                let view = view.clone();
                items.push(
                    Entry::item(absinthe_i18n::tr!("outputPanel.clear_view"), move |_, cx| {
                        drop(view.update(cx, |p, cx| {
                            p.cleared = p.text.len();
                            cx.notify();
                        }))
                    })
                    .icon(IconName::Eraser)
                    .disabled(text.is_empty()),
                );
            }
            if server {
                let key = key.clone().unwrap_or_default();
                let view = view.clone();
                items.push(Entry::Separator);
                items.push(Entry::item(absinthe_i18n::tr!("outputPanel.restart_server"), move |_, cx| drop(view.update(cx, |p, _| p.project.restart_server(&key)))).icon(IconName::RotateCw));
            }
            items
        });
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(header)
            .child(div().relative().flex_1().min_h_0().child(body.size_full()).child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll)))
    }
}

impl BasePanel for OutputPanel {
    fn panel_name(&self) -> &'static str {
        "output"
    }
}

impl Panel for OutputPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        absinthe_i18n::tr!("rs.panel.output")
    }
}
