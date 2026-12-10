//! « Agents » (`ConversationPanel.tsx`, jet-01 Main, right column): the project's sessions as tabs (narrow) or the
//! session's header (wide), the conversation (`MessageList.tsx`, `ToolBlock.tsx`), the proposals card
//! (`ChangesCard.tsx`), the permission cards (`PermissionCard.tsx`), the plan column (`PlanColumn.tsx`, wide) and the
//! composer (`Composer.tsx`).
use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use absinthe_agents::proposals::{FileStatus, FileSummary};
use absinthe_agents::session::{PendingPermission, SessionInfo, SessionState};
use absinthe_agents::workspace::CopyKind;
use absinthe_i18n::{tr, trn};
use gpui_kit::assets::IconName;
use gpui_kit::base::text::TextView;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{InputEvent, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::conversation::{diff_lines, shown_command, Block, Conversation, Tool, Who};
use super::sessions::{agent_badge, caps};
use super::{age, base_name, kind_label, now_ms, permission_detail, permission_title, project_name, prompt_blocks, relative, state_label, AgentsView, Chip};
use crate::shell::{AgentsError, Answer};
use crate::style;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, icon_button, Side, Tipped as _, Variant};
use crate::workbench::diff_panel::DiffSide;

/// The panel's width from which it shows the header, and the plan column.
const WIDE: f32 = 560.;
const WITH_PLAN: f32 = 800.;
/// Lines of a tool's output shown before « Tout afficher ».
const CUT: usize = 20;

/// The modes the composer offers (`bypassPermissions` skips the IDE's rules: never offered).
pub(super) fn mode_label(id: &str, name: &str) -> String {
    match id {
        "default" => tr!("composer.ask_before_writing").into(),
        "acceptEdits" => tr!("composer.accept_edits").into(),
        "plan" => tr!("composer.plan_only").into(),
        _ => name.to_string(),
    }
}

/// A session's dot: waiting for the user, working, or stopped short.
fn dot_color(s: &SessionInfo, cx: &App) -> Hsla {
    let theme = cx.theme();
    match s.state {
        SessionState::Permission => style::tokens(cx).accent_2,
        SessionState::Starting | SessionState::Running { .. } => theme.primary,
        SessionState::Interrupted { .. } | SessionState::Error { .. } => theme.danger,
        _ => theme.muted_foreground,
    }
}

fn copy(text: String, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(text));
}

pub struct ConversationPanel {
    view: Entity<AgentsView>,
    composer: Entity<TextareaState>,
    /// Chips added (« Demander à l'agent », the problems); the active editor's file is added by itself unless removed.
    chips: Vec<Chip>,
    dismissed: Vec<PathBuf>,
    /// The session whose draft the composer holds.
    session: Option<String>,
    /// The last compose request taken.
    taken: u64,
    open_tools: HashSet<String>,
    open_thoughts: HashSet<u64>,
    full_output: HashSet<String>,
    /// The changes card's mini diff: for (session, files), the first block of the first text file.
    first: Option<(String, Vec<(bool, String)>)>,
    width: Rc<Cell<Pixels>>,
    scroll: ScrollHandle,
    sending: bool,
    focus: FocusHandle,
    pub shown: bool,
    _subs: Vec<Subscription>,
    _tick: Task<()>,
}

impl EventEmitter<PanelEvent> for ConversationPanel {}

impl Focusable for ConversationPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for ConversationPanel {
    fn panel_name(&self) -> &'static str {
        "agentConversation"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        cx.notify();
    }
}

impl Panel for ConversationPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Sparkles, 14.).flex_shrink_0()).child("Agents")
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl ConversationPanel {
    pub fn new(view: Entity<AgentsView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 8).submit_on_enter(true));
        let subs = vec![
            cx.observe(&view, |_, _, cx| cx.notify()),
            cx.subscribe_in(&composer, window, |this, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => this.send(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        // « 12 min »: the age moves on.
        let tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(std::time::Duration::from_secs(30)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        Self { view, composer, chips: Vec::new(), dismissed: Vec::new(), session: None, taken: 0, open_tools: HashSet::new(), open_thoughts: HashSet::new(), full_output: HashSet::new(), first: None, width: Rc::default(), scroll: ScrollHandle::new(), sending: false, focus: cx.focus_handle(), shown: false, _subs: subs, _tick: tick }
    }

    /// The active editor's file (`editorContext`): sent with the message unless its chip was removed.
    fn auto_chip(&self, window: &Window, cx: &App) -> Option<Chip> {
        let last = cx.try_global::<crate::workbench::group::LastEditor>()?.0.get(&window.window_handle())?.clone();
        let editor = last.view().downcast::<crate::editor::EditorPanel>().ok()?;
        let path = editor.read(cx).path().to_path_buf();
        (!self.dismissed.contains(&path) && !self.chips.iter().any(|c| c.path() == path)).then_some(Chip::File(path))
    }

    /// Another session shown: the composer keeps each one's draft; a compose request fills it.
    fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.view.read(cx);
        let current = v.shown().map(|s| s.id.0.clone());
        let request = v.compose.clone().filter(|c| c.n > self.taken && current.is_some());
        let switched = current != self.session;
        if !switched && request.is_none() {
            return;
        }
        if let Some(id) = &current {
            self.view.update(cx, |v, cx| v.ensure_history(id, cx));
        }
        if switched {
            let text = self.composer.read(cx).value().to_string();
            let (old, chips) = (self.session.take(), std::mem::take(&mut self.chips));
            let draft = current.as_ref().and_then(|id| self.view.read(cx).drafts.get(id).cloned()).unwrap_or_default();
            self.view.update(cx, |v, _| {
                if let Some(old) = old {
                    v.drafts.insert(old, (text, chips));
                }
            });
            self.session = current.clone();
            self.chips = draft.1;
            self.dismissed.clear();
            self.first = None;
            let agent = self.view.read(cx).shown().map(|s| self.view.read(cx).agent_name(&s.agent)).unwrap_or_default();
            self.composer.update(cx, |s, cx| {
                s.set_value(draft.0, window, cx);
                s.set_placeholder(tr!("composer.ask", agent = agent), window, cx);
            });
            self.scroll.scroll_to_bottom();
        }
        if let Some(r) = request {
            self.taken = r.n;
            for c in r.chips {
                if !self.chips.contains(&c) {
                    self.chips.push(c);
                }
            }
            if !r.text.is_empty() {
                let now = self.composer.read(cx).value().to_string();
                let text = if now.trim().is_empty() { r.text } else { format!("{now}\n{}", r.text) };
                self.composer.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            self.composer.update(cx, |s, cx| s.focus(window, cx));
        }
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.view.read(cx);
        let Some(s) = v.shown().cloned() else { return };
        let text = self.composer.read(cx).value().to_string();
        if (text.trim().is_empty() && self.chips.is_empty()) || s.state.in_turn() || self.sending {
            return;
        }
        let chips: Vec<Chip> = self.chips.iter().cloned().chain(self.auto_chip(window, cx)).collect();
        let blocks = prompt_blocks(&text, &chips, &v.project.root);
        let (project, id) = (v.project.clone(), s.id.0.clone());
        self.sending = true;
        let me = cx.entity().downgrade();
        let failed = me.clone();
        super::attempt(
            &project,
            move |p| p.session_prompt(id.clone(), blocks.clone()),
            move |(), window, cx| {
                me.update(cx, |this, cx| {
                    this.sending = false;
                    this.chips.clear();
                    this.dismissed.clear();
                    this.composer.update(cx, |s, cx| s.set_value("", window, cx));
                    if let Some(id) = &this.session {
                        this.view.update(cx, |v, _| drop(v.drafts.remove(id)));
                    }
                    this.scroll.scroll_to_bottom();
                    cx.notify();
                })
                .ok();
            },
            window,
            cx,
        );
        // A refusal leaves the text: « Envoyer » again once fixed.
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
            failed.update(cx, |this, cx| {
                this.sending = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The mini diff of the changes card, read once per set of proposals.
    fn read_first(&mut self, s: &SessionInfo, files: &[FileSummary], cx: &mut Context<Self>) {
        let key = format!("{}:{}", s.id.0, serde_json::to_string(files).unwrap_or_default());
        if self.first.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        self.first = Some((key.clone(), Vec::new()));
        let Some(path) = files.iter().find(|f| f.status == FileStatus::Modified).map(|f| f.path.clone()) else { return };
        let reading = self.view.read(cx).project.proposal_file(s.id.0.clone(), path);
        cx.spawn(async move |this, cx| {
            let Ok(proposal) = reading.await else { return };
            let lines = match proposal {
                Some(absinthe_agents::proposals::FileProposal::Text { hunks, .. }) => hunks.first().map(|h| diff_lines(Some(&h.user_text), &h.agent_text).into_iter().take(6).collect()).unwrap_or_default(),
                _ => Vec::new(),
            };
            this.update(cx, |this, cx| {
                if this.first.as_ref().is_some_and(|(k, _)| *k == key) {
                    this.first = Some((key, lines));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
}

/// « Voir le diff »: the user's file (left) against the session's copy (right).
pub(super) fn show_diff(s: &SessionInfo, root: &Path, path: &str, window: &mut Window, cx: &mut App) {
    let (left, right) = (DiffSide::Worktree { path: root.join(path) }, DiffSide::File { path: s.copy.root.join(path) });
    let wb = crate::workbench::of_window(window, cx);
    wb.update(cx, |w, cx| w.open_diff(left, right, window, cx)).ok();
}

/// A path of a tool call (in the session copy, or relative to it): its proposal when it has one, else the project's file.
fn open_location(s: &SessionInfo, root: &Path, files: &[FileSummary], path: &str, line: Option<u32>, window: &mut Window, cx: &mut App) {
    let p = Path::new(path);
    let inside = match p.strip_prefix(&s.copy.root) {
        Ok(rel) => Some(rel.to_path_buf()),
        Err(_) if p.is_relative() => Some(p.to_path_buf()),
        Err(_) => None,
    };
    if let Some(rel) = &inside {
        let rel = rel.to_string_lossy().replace('\\', "/");
        if files.iter().any(|f| f.path == rel) {
            return show_diff(s, root, &rel, window, cx);
        }
    }
    let target = inside.map_or_else(|| p.to_path_buf(), |r| root.join(r));
    let wb = crate::workbench::of_window(window, cx);
    wb.update(cx, |w, cx| w.open(target, line.map(|l| (l.saturating_sub(1), 0)), window, cx)).ok();
}

/// « autorisé par la règle `cargo check` », « refusé », « autorisé une fois ».
fn decision_text(verdict: &str, rule: Option<&str>, by_user: bool) -> String {
    let allowed = verdict == "always";
    match (by_user, allowed, rule) {
        (true, true, Some(r)) => format!("{} {r})", tr!("messageList.allowed_for_this_project_rule")),
        (true, true, None) => tr!("messageList.allowed_once").into(),
        (true, false, _) => tr!("messageList.denied").into(),
        (false, true, r) => format!("{} {}", tr!("messageList.allowed_by_rule"), r.unwrap_or_default()),
        (false, false, Some(r)) => format!("{} {r}", tr!("messageList.denied_by_rule")),
        (false, false, None) => tr!("messageList.denied_outside_the_session_copy").into(),
    }
}

/// The small text buttons of the cards: 28 px high, 12 px medium.
fn small(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    h_flex().id(id).h_7().items_center().justify_center().gap(px(6.)).whitespace_nowrap().rounded(px(8.)).px(px(10.)).text_size(px(12.)).font_weight(FontWeight::MEDIUM).child(label.into())
}

/// `+a −r` in their colors.
fn counts(added: usize, removed: usize, size: f32, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .gap_1()
        .flex_shrink_0()
        .font_family("JetBrains Mono")
        .text_size(px(size))
        .when(added > 0, |s| s.child(div().text_color(theme.primary).child(format!("+{added}"))))
        .when(removed > 0, |s| s.child(div().text_color(theme.danger).child(format!("−{removed}"))))
}

/// The changed lines of a diff, `-` on red and `+` on green, 11 px mono.
fn diff_rows(lines: &[(bool, String)], cx: &App) -> Div {
    let theme = cx.theme();
    v_flex().font_family("JetBrains Mono").text_size(px(11.)).line_height(px(18.)).children(lines.iter().map(|(added, l)| {
        let c = if *added { theme.primary } else { theme.danger };
        div().px(px(10.)).truncate().whitespace_nowrap().bg(c.opacity(0.12)).text_color(c).child(l.clone())
    }))
}

impl ConversationPanel {
    fn tool_block(&self, s: &SessionInfo, root: &Path, files: &[FileSummary], tool: &Tool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let open = self.open_tools.contains(&tool.id);
        let (command, read) = if tool.kind == "execute" { shown_command(tool.raw_input.as_ref(), Some(&tool.title)) } else { (String::new(), true) };
        let diffs: Vec<(String, Vec<(bool, String)>)> = tool.content.iter().filter(|c| c["type"] == "diff").map(|c| (c["path"].as_str().unwrap_or_default().to_string(), diff_lines(c["oldText"].as_str(), c["newText"].as_str().unwrap_or_default()))).collect();
        let added = diffs.iter().map(|(_, l)| l.iter().filter(|x| x.0).count()).sum();
        let removed = diffs.iter().map(|(_, l)| l.iter().filter(|x| !x.0).count()).sum();
        let output: String = tool.content.iter().filter(|c| c["type"] == "content").filter_map(|c| c["content"]["text"].as_str()).collect::<Vec<_>>().join("\n");
        let (ico, color) = match tool.status.as_str() {
            "completed" => (IconName::Check, theme.primary),
            "failed" => (IconName::X, theme.danger),
            _ => (IconName::LoaderCircle, theme.muted_foreground),
        };
        let id = tool.id.clone();
        let title = if !tool.title.is_empty() { tool.title.clone() } else if !command.is_empty() { command.clone() } else { "—".into() };
        let (copy_cmd, copy_out) = (command.clone(), output.clone());
        let header = h_flex()
            .id(SharedString::from(format!("tool-{}", tool.id)))
            .h_8()
            .w_full()
            .items_center()
            .gap_2()
            .px(px(10.))
            .text_size(px(12.))
            .hover(|s| s.bg(theme.list_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.open_tools.remove(&id) {
                    this.open_tools.insert(id.clone());
                }
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                let (c, o) = (copy_cmd.clone(), copy_out.clone());
                let mut items = Vec::new();
                if !c.is_empty() {
                    items.push(Entry::item(tr!("toolBlock.copy_command"), move |_, cx| copy(c.clone(), cx)).icon(IconName::Copy));
                }
                if !o.is_empty() {
                    items.push(Entry::item(tr!("toolBlock.copy_output"), move |_, cx| copy(o.clone(), cx)).icon(IconName::Copy));
                }
                if !items.is_empty() {
                    menu::show(items, e.position, false, window, cx);
                }
            })
            .child(icon(ico, 14.).flex_shrink_0().text_color(color))
            .child(div().flex_shrink_0().text_color(theme.muted_foreground).child(kind_label(&tool.kind)))
            .child(div().flex_1().min_w_0().truncate().child(title))
            .child(counts(added, removed, 11., cx))
            .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 14.).flex_shrink_0().text_color(theme.muted_foreground));
        let body = open.then(|| {
            let full = self.full_output.contains(&tool.id);
            let lines: Vec<&str> = output.lines().collect();
            let shown: String = if full { output.clone() } else { lines.iter().take(CUT).copied().collect::<Vec<_>>().join("\n") };
            let more = (!full && lines.len() > CUT).then(|| {
                let id = tool.id.clone();
                div().id(SharedString::from(format!("tool-all-{}", tool.id))).px(px(10.)).py_1().text_size(px(11.)).text_color(theme.muted_foreground).hover(|s| s.text_color(theme.foreground)).child(format!("{}{} {}", tr!("toolBlock.show_all"), lines.len(), tr!("toolBlock.lines"))).on_click(cx.listener(move |this, _, _, cx| {
                    this.full_output.insert(id.clone());
                    cx.notify();
                }))
            });
            let locations = tool.locations.iter().enumerate().map(|(i, (p, line))| {
                let (s, root, files, p2, line) = (s.clone(), root.to_path_buf(), files.to_vec(), p.clone(), *line);
                div()
                    .id(SharedString::from(format!("tool-loc-{}-{i}", tool.id)))
                    .font_family("JetBrains Mono")
                    .text_size(px(11.))
                    .text_color(theme.muted_foreground)
                    .underline()
                    .hover(|s| s.text_color(theme.foreground))
                    .child(format!("{}{}", base_name(Path::new(p)), line.map(|l| format!(":{l}")).unwrap_or_default()))
                    .on_click(move |_, window, cx| open_location(&s, &root, &files, &p2, line, window, cx))
            });
            v_flex()
                .border_t_1()
                .border_color(theme.border)
                .bg(theme.background)
                .when(!tool.locations.is_empty(), |b| b.child(h_flex().flex_wrap().gap(px(6.)).px(px(10.)).py(px(6.)).children(locations)))
                .when(!command.is_empty(), |b| {
                    b.child(
                        v_flex()
                            .gap(px(2.))
                            .border_t_1()
                            .border_color(theme.border)
                            .px(px(10.))
                            .py(px(6.))
                            .child(div().font_family("JetBrains Mono").text_size(px(11.)).child(command.clone()))
                            .when(!read, |b| b.child(div().text_size(px(11.)).text_color(theme.muted_foreground).child(tr!("toolBlock.command_not_read_by_the")))),
                    )
                })
                .children(diffs.iter().map(|(_, lines)| div().border_t_1().border_color(theme.border).py_1().child(diff_rows(lines, cx))))
                .when(!output.is_empty(), |b| b.child(v_flex().border_t_1().border_color(theme.border).py_1().child(div().px(px(10.)).font_family("JetBrains Mono").text_size(px(11.)).line_height(px(18.)).child(shown)).children(more)))
                .when(tool.content.iter().any(|c| c["type"] == "terminal"), |b| b.child(div().border_t_1().border_color(theme.border).px(px(10.)).py(px(6.)).text_size(px(11.)).text_color(theme.muted_foreground).child(tr!("toolBlock.output_in_the_agent_s"))))
        });
        v_flex().overflow_hidden().rounded(px(10.)).border_1().border_color(theme.border).bg(t.surface_raised).child(header).children(body).into_any_element()
    }

    fn block(&self, s: &SessionInfo, root: &Path, files: &[FileSummary], b: &Block, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let muted = theme.muted_foreground;
        let message_menu = |text: String, view: Entity<AgentsView>| {
            move |e: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let (a, b, q, view) = (text.clone(), text.clone(), text.clone(), view.clone());
                let items = vec![
                    Entry::item(tr!("messageList.copy"), move |_, cx| copy(a.clone(), cx)).icon(IconName::Copy),
                    Entry::item(tr!("messageList.copy_as_markdown"), move |_, cx| copy(b.clone(), cx)).icon(IconName::Copy),
                    Entry::item(tr!("messageList.quote_in_reply"), move |_, cx| {
                        let quoted = format!("{}\n\n", q.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"));
                        view.update(cx, |v, cx| v.request_compose(Vec::new(), quoted, cx));
                    })
                    .icon(IconName::TextQuote),
                ];
                menu::show(items, e.position, false, window, cx);
            }
        };
        match b {
            Block::Message { who: Who::User, text, links, seq } => h_flex()
                .justify_end()
                .child(
                    v_flex()
                        .id(SharedString::from(format!("msg-{seq}")))
                        .max_w(gpui_kit::relative(0.88))
                        .rounded_tl(px(12.))
                        .rounded_tr(px(12.))
                        .rounded_bl(px(12.))
                        .rounded_br(px(4.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(t.surface_raised)
                        .px_3()
                        .py_2()
                        .on_mouse_down(MouseButton::Right, message_menu(text.clone(), self.view.clone()))
                        .child(text.clone())
                        .when(!links.is_empty(), |s| s.child(h_flex().mt_1().flex_wrap().gap_1().children(links.iter().map(|l| div().rounded(px(6.)).border_1().border_color(theme.border).px(px(6.)).text_size(px(11.)).text_color(muted).child(l.clone()))))),
                )
                .into_any_element(),
            Block::Message { who: Who::Agent, text, seq, .. } => div()
                .id(SharedString::from(format!("msg-{seq}")))
                .min_w_0()
                .on_mouse_down(MouseButton::Right, message_menu(text.clone(), self.view.clone()))
                .child(TextView::markdown(SharedString::from(format!("md-{}-{seq}", s.id.0)), text.clone()).text_size(px(12.5)))
                .into_any_element(),
            Block::Message { who: Who::Thought, text, seq, .. } => {
                let open = self.open_thoughts.contains(seq);
                let n = *seq;
                v_flex()
                    .text_color(muted)
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("thought-{seq}")))
                            .gap_1()
                            .items_center()
                            .text_size(px(11.5))
                            .hover(|s| s.text_color(theme.foreground))
                            .child(icon(if open { IconName::ChevronDown } else { IconName::ChevronRight }, 12.))
                            .child(tr!("messageList.thinking"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if !this.open_thoughts.remove(&n) {
                                    this.open_thoughts.insert(n);
                                }
                                cx.notify();
                            })),
                    )
                    .when(open, |v| v.child(div().mt_1().border_l_2().border_color(theme.border).pl_3().text_size(px(12.)).child(TextView::markdown(SharedString::from(format!("th-{}-{n}", s.id.0)), text.clone()).text_size(px(12.)))))
                    .into_any_element()
            }
            Block::Tool(tool) => self.tool_block(s, root, files, tool, cx),
            Block::Decision { title, verdict, rule, by_user, .. } => {
                let ico = if verdict == "always" { IconName::ShieldCheck } else { IconName::ShieldX };
                h_flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(11.5))
                    .text_color(muted)
                    .child(icon(ico, 13.).flex_shrink_0())
                    .child(div().min_w_0().truncate().child(decision_text(verdict, rule.as_deref(), *by_user)).when_some(title.clone(), |d, title| d.child(" · ").child(div().text_color(theme.foreground).child(title))))
                    .into_any_element()
            }
            Block::Note { text, .. } => h_flex().items_start().gap(px(6.)).text_size(px(11.5)).text_color(muted).child(icon(IconName::Info, 13.).mt(px(2.)).flex_shrink_0()).child(text.clone()).into_any_element(),
            Block::End { text, .. } => div().text_size(px(11.5)).text_color(muted).child(text.clone()).into_any_element(),
            Block::Older { count, .. } => div().text_center().text_size(px(11.)).text_color(muted).child(format!("{} {}", trn!("count.older_message_one", "count.older_message_other", *count as usize), tr!("messageList.log_trimmed"))).into_any_element(),
        }
    }

    fn permission_card(&self, s: &SessionInfo, p: &PendingPermission, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let v = self.view.read(cx);
        let (detail, read) = permission_detail(p);
        let branch = match &s.copy.kind {
            CopyKind::Worktree { branch, .. } => Some(branch.clone().unwrap_or_default()),
            _ => None,
        };
        let answer = |a: Answer| {
            let (project, id, request) = (v.project.clone(), s.id.0.clone(), p.request.clone());
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let answering = project.session_answer(id.clone(), request.clone(), a);
                window
                    .spawn(cx, async move |cx| {
                        // Answered from another window meanwhile: the card goes with the core's next state.
                        if let Err(AgentsError::Message(e)) = answering.await
                            && !e.contains(tr!("permissionCard.already_answered"))
                        {
                            cx.update(|window, cx| crate::ui::dialog::fail(e, window, cx)).ok();
                        }
                    })
                    .detach();
            }
        };
        let always = p.allow_once && p.can_always;
        let amber = t.accent_2;
        v_flex()
            .gap_2()
            .rounded(px(10.))
            .border_1()
            .border_color(amber.opacity(0.4))
            .bg(t.accent_2_muted)
            .px_3()
            .py(px(10.))
            .child(
                h_flex().items_start().gap_2().child(icon(IconName::Shield, 16.).mt(px(2.)).flex_shrink_0().text_color(amber)).child(
                    v_flex()
                        .min_w_0()
                        .gap_1()
                        .child(div().font_weight(FontWeight::MEDIUM).child(permission_title(&v.agent_name(&s.agent), p)))
                        .when(!detail.is_empty(), |d| d.child(div().font_family("JetBrains Mono").text_size(px(11.5)).child(detail.clone())))
                        .when(read == Some(false), |d| d.child(div().text_size(px(11.5)).text_color(theme.muted_foreground).child(tr!("permissionCard.command_not_read_by_the"))))
                        .child(div().text_size(px(11.5)).text_color(theme.muted_foreground).child(match &branch {
                            Some(b) => format!("{} {b}", tr!("permissionCard.in_the_worktree")),
                            None => tr!("permissionCard.in_the_session_copy").into(),
                        })),
                ),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .child(small(("perm-deny", i), tr!("permissionCard.deny")).text_color(theme.foreground).hover(|s| s.bg(theme.list_hover)).on_click(answer(Answer::Reject)))
                    .child(div().flex_1())
                    .child(
                        small(("perm-always", i), tr!("permissionCard.always_for_this_project"))
                            .border_1()
                            .border_color(theme.border)
                            .bg(t.surface_raised)
                            .when(!always, |b| b.opacity(0.5).tip(Side::Top, if p.allow_once { tr!("permissionCard.compound_command_or_several_paths") } else { tr!("permissionCard.the_agent_offers_no_one") }, None::<&str>))
                            .when(always, |b| b.hover(|s| s.bg(theme.list_hover)).on_click(answer(Answer::AlwaysForProject))),
                    )
                    .child(
                        small(("perm-once", i), tr!("permissionCard.allow_once"))
                            .bg(amber)
                            .text_color(theme.background)
                            .when(!p.allow_once, |b| b.opacity(0.5).tip(Side::Top, tr!("permissionCard.the_agent_offers_no_one"), None::<&str>))
                            .when(p.allow_once, |b| b.on_click(answer(Answer::AllowOnce))),
                    ),
            )
            .into_any_element()
    }

    fn changes_card(&self, s: &SessionInfo, root: &Path, files: &[FileSummary], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (added, removed) = (files.iter().map(|f| f.added).sum(), files.iter().map(|f| f.removed).sum());
        let first = self.first.as_ref().map(|(_, l)| l.clone()).unwrap_or_default();
        let rows = files.iter().map(|f| {
            let name = base_name(Path::new(&f.path));
            let kind = style::file_type(&name, &t, theme.muted_foreground, theme.primary);
            let (s2, root2, path) = (s.clone(), root.to_path_buf(), f.path.clone());
            h_flex()
                .id(SharedString::from(format!("change-{}", f.path)))
                .h(px(26.))
                .w_full()
                .items_center()
                .gap(px(6.))
                .px(px(10.))
                .text_size(px(12.5))
                .hover(|s| s.bg(theme.list_hover))
                .tip(Side::Top, f.path.clone(), None::<&str>)
                .on_click(move |_, window, cx| show_diff(&s2, &root2, &path, window, cx))
                .child(div().w(px(14.)).flex_shrink_0().font_family("JetBrains Mono").text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).when_some(kind, |d, (l, c)| d.text_color(c).child(l)))
                .child(div().min_w_0().truncate().child(name))
                .children(super::status_tag(f.status).map(|tag| div().flex_shrink_0().rounded_full().border_1().border_color(theme.primary.opacity(0.45)).bg(t.accent_muted).px(px(6.)).text_size(px(9.)).font_weight(FontWeight::SEMIBOLD).text_color(theme.primary).child(tag.to_uppercase())))
                .when(f.conflicts > 0, |r| r.child(div().text_size(px(11.)).text_color(t.accent_2).child(trn!("count.conflict_one", "count.conflict_other", f.conflicts))))
                .child(div().flex_1())
                .child(counts(f.added, f.removed, 11., cx))
        });
        let (v1, s1, f1) = (self.view.clone(), s.id.0.clone(), files.to_vec());
        let (v3, s3, f3) = (self.view.clone(), s.id.0.clone(), files.to_vec());
        let (s2, root2, path) = (s.clone(), root.to_path_buf(), files[0].path.clone());
        v_flex()
            .overflow_hidden()
            .rounded(px(10.))
            .border_1()
            .border_color(theme.border)
            .bg(t.surface_raised)
            .child(h_flex().items_center().gap_2().border_b_1().border_color(theme.border).px(px(10.)).py_2().child(icon(IconName::FilePlus, 14.).flex_shrink_0().text_color(theme.muted_foreground)).child(div().font_weight(FontWeight::MEDIUM).child(trn!("count.file_changed_one", "count.file_changed_other", files.len()))).child(div().flex_1()).child(counts(added, removed, 11.5, cx)))
            .child(v_flex().py_1().children(rows))
            .when(!first.is_empty(), |c| c.child(div().border_t_1().border_color(theme.border).bg(theme.background).py(px(6.)).child(diff_rows(&first, cx))))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .border_t_1()
                    .border_color(theme.border)
                    .px(px(10.))
                    .py_2()
                    .child(small("changes-reject", tr!("changesCard.reject")).text_color(theme.muted_foreground).hover(|s| s.bg(theme.list_hover)).tip(Side::Top, trn!("changesCard.reject_all_title_one", "changesCard.reject_all_title_other", files.len()), None::<&str>).on_click(move |_, window, cx| super::reject_files(&v1, s1.clone(), f1.clone(), window, cx)))
                    .child(div().flex_1())
                    .child(small("changes-diff", tr!("changesCard.view_diff")).border_1().border_color(theme.border).bg(t.surface_raised).hover(|s| s.bg(theme.list_hover)).on_click(move |_, window, cx| show_diff(&s2, &root2, &path, window, cx)))
                    .child(small("changes-accept", tr!("changesCard.accept")).bg(theme.primary).text_color(theme.background).child(icon(IconName::Check, 14.)).flex_row_reverse().on_click(move |_, window, cx| super::accept_files(&v3, s3.clone(), f3.clone(), window, cx))),
            )
            .into_any_element()
    }

    fn plan_column(&self, c: &Conversation, s: &SessionInfo, root: &Path, files: &[FileSummary], cx: &App) -> Div {
        let theme = cx.theme();
        let t = style::tokens(cx);
        let done = c.plan.iter().filter(|p| p.status == "completed").count();
        let first = files.first().map(|f| (s.clone(), root.to_path_buf(), f.path.clone()));
        v_flex()
            .w(px(260.))
            .flex_shrink_0()
            .gap_5()
            .border_l_1()
            .border_color(theme.border)
            .p_4()
            .when(!c.plan.is_empty(), |col| {
                col.child(v_flex().child(caps(format!("Plan · {done}/{}", c.plan.len()), cx).pb_2()).child(v_flex().gap_2().children(c.plan.iter().map(|p| {
                    let (ico, color) = match p.status.as_str() {
                        "completed" => (IconName::CircleCheck, theme.primary),
                        "in_progress" => (IconName::CircleDot, t.accent_2),
                        _ => (IconName::Circle, theme.muted_foreground),
                    };
                    h_flex().items_start().gap_2().text_size(px(13.)).when(p.status == "completed", |r| r.text_color(theme.muted_foreground).line_through()).child(icon(ico, 15.).mt(px(2.)).flex_shrink_0().text_color(color)).child(div().min_w_0().child(p.content.clone()))
                }))))
            })
            .when(!files.is_empty(), |col| {
                col.child(
                    v_flex()
                        .border_t_1()
                        .border_color(theme.border)
                        .pt_4()
                        .child(caps(tr!("planColumn.changes"), cx).pb_2())
                        .child(v_flex().gap(px(6.)).children(files.iter().map(|f| h_flex().items_center().gap_2().font_family("JetBrains Mono").text_size(px(12.)).child(div().flex_1().min_w_0().truncate().child(base_name(Path::new(&f.path)))).child(counts(f.added, f.removed, 12., cx)))))
                        .child(button("plan-review", tr!("planColumn.review_diff"), Variant::Secondary, true, cx).mt_3().w_full().when_some(first, |b, (s, root, path)| b.on_click(move |_, window, cx| show_diff(&s, &root, &path, window, cx)))),
                )
            })
    }

    fn composer(&self, s: &SessionInfo, c: Option<&Conversation>, window: &Window, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let focused = self.composer.read(cx).focus_handle(cx).contains_focused(window, cx);
        let root = self.view.read(cx).project.root.clone();
        let auto = self.auto_chip(window, cx);
        let chips: Vec<(Chip, bool)> = self.chips.iter().cloned().map(|c| (c, false)).chain(auto.map(|c| (c, true))).collect();
        let chip_row = (!chips.is_empty()).then(|| {
            h_flex().flex_wrap().gap(px(6.)).children(chips.into_iter().enumerate().map(|(i, (chip, auto))| {
                let name = base_name(chip.path());
                let kind = style::file_type(&name, &t, theme.muted_foreground, theme.primary);
                let label = chip.label();
                let remove = chip.clone();
                h_flex()
                    .id(("chip", i))
                    .h(px(22.))
                    .items_center()
                    .gap(px(5.))
                    .whitespace_nowrap()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.background)
                    .px(px(6.))
                    .text_size(px(11.5))
                    .tip(Side::Top, relative(chip.path(), &root), None::<&str>)
                    .when_some(kind, |d, (l, c)| d.child(div().font_family("JetBrains Mono").text_size(px(9.)).text_color(c).child(l)))
                    .child(label.clone())
                    .child(
                        div()
                            .id(("chip-x", i))
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.text_color(theme.foreground))
                            .child(icon(IconName::X, 12.))
                            .tip(Side::Top, tr!("composer.remove", value = label), None::<&str>)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if auto {
                                    this.dismissed.push(remove.path().to_path_buf());
                                } else {
                                    this.chips.retain(|c| *c != remove);
                                }
                                cx.notify();
                            })),
                    )
            }))
        });
        let modes: Vec<(String, String)> = s.modes.as_ref().map(|m| m.available_modes.iter().filter(|m| m.id != "bypassPermissions").map(|m| (m.id.clone(), m.name.clone())).collect()).unwrap_or_default();
        let current = c.and_then(|c| c.mode.clone()).or_else(|| s.modes.as_ref().map(|m| m.current_mode_id.clone()));
        let mode_name = current.as_ref().and_then(|id| modes.iter().find(|(m, _)| m == id)).map(|(id, n)| mode_label(id, n)).unwrap_or_else(|| "Mode".into());
        let in_turn = s.state.in_turn();
        let empty = self.composer.read(cx).value().trim().is_empty() && self.chips.is_empty();
        let mode_menu = (!modes.is_empty()).then(|| {
            let (view, id, modes, current) = (self.view.clone(), s.id.0.clone(), modes.clone(), current.clone());
            let trigger = h_flex().id("composer-mode").h_6().items_center().gap(px(6.)).rounded(px(8.)).px(px(6.)).font_weight(FontWeight::MEDIUM).hover(|s| s.bg(theme.list_hover).text_color(theme.foreground)).child(icon(IconName::Shield, 14.)).child(mode_name).tip(Side::Top, tr!("composer.permission_mode"), None::<&str>);
            menu::dropdown(trigger, false, move |_, _| {
                modes
                    .iter()
                    .map(|(m, n)| {
                        let (view, id, m2) = (view.clone(), id.clone(), m.clone());
                        Entry::check(mode_label(m, n), current.as_deref() == Some(m.as_str()), move |window, cx| super::set_mode(&view, &id, m2.clone(), window, cx))
                    })
                    .collect()
            })
        });
        let action = if in_turn {
            let (view, id) = (self.view.clone(), s.id.0.clone());
            div().id("composer-stop").flex().size_7().flex_shrink_0().items_center().justify_center().rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).text_color(theme.foreground).hover(|s| s.bg(theme.list_hover)).child(icon(IconName::Square, 12.)).tip(Side::Top, tr!("composer.stop_the_turn"), None::<&str>).on_click(move |_, window, cx| super::cancel_turn(&view, &id, window, cx))
        } else {
            div()
                .id("composer-send")
                .flex()
                .size_7()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(theme.primary)
                .text_color(theme.background)
                .child(icon(IconName::ArrowUp, 16.))
                .tip(Side::Top, tr!("composer.send"), Some(tr!("keys.enter")))
                .when(empty || self.sending, |b| b.opacity(0.5))
                .on_click(cx.listener(|this, _, window, cx| this.send(window, cx)))
        };
        div().flex_shrink_0().border_t_1().border_color(theme.border).p(px(10.)).child(
            v_flex()
                .gap_2()
                .rounded(px(12.))
                .border_1()
                .border_color(if focused { theme.primary.opacity(0.5) } else { theme.border })
                .bg(t.surface_raised)
                .py_2()
                .pl_3()
                .pr_2()
                .children(chip_row)
                .child(Textarea::new(&self.composer).appearance(false).small().text_size(px(13.)).line_height(px(22.)))
                .child(h_flex().items_center().gap(px(6.)).text_size(px(11.5)).text_color(theme.muted_foreground).children(mode_menu).child(div().flex_1()).child(action)),
        )
    }
}

impl Render for ConversationPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.follow(window, cx);
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let width = self.width.get();
        let (wide, with_plan) = (width >= px(WIDE), width >= px(WITH_PLAN));
        let shown = self.view.read(cx).shown().cloned();
        let changed = shown.as_ref().and_then(|s| self.view.read(cx).changes.get(&s.id.0).cloned()).unwrap_or_default();
        if let Some(s) = &shown
            && !changed.is_empty()
        {
            self.read_first(s, &changed, cx);
        }
        let v = self.view.read(cx);
        let sessions: Vec<SessionInfo> = v.open_sessions().into_iter().cloned().collect();
        let current = v.shown().cloned();
        let root = v.project.root.clone();
        let files = current.as_ref().and_then(|s| v.changes.get(&s.id.0).cloned()).unwrap_or_default();
        let conversation = current.as_ref().and_then(|s| v.conversations.get(&s.id.0).cloned());
        let specs: Vec<(String, String, String)> = v.specs.iter().map(|s| (s.id.clone(), s.name.clone(), v.agent_badge(&s.id))).collect();
        let now = now_ms();
        // Width crosses a threshold: drawn again with the other layout.
        let (cell, me) = (self.width.clone(), cx.entity().downgrade());
        let measure = canvas(
            move |b, _, cx| {
                let old = cell.replace(b.size.width);
                let crossed = |w: Pixels| (w >= px(WIDE), w >= px(WITH_PLAN));
                if crossed(old) != crossed(b.size.width) {
                    me.update(cx, |_, cx| cx.notify()).ok();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let new_items = {
            let view = self.view.clone();
            let specs = specs.clone();
            move |_: &mut Window, _: &mut App| -> Vec<Entry> {
                if specs.is_empty() {
                    return vec![Entry::label(tr!("conversationPanel.no_agent_in_the_table"))];
                }
                specs
                    .iter()
                    .map(|(id, name, _)| {
                        let (view, id) = (view.clone(), id.clone());
                        Entry::item(name.clone(), move |window, cx| super::start_session(&view, id.clone(), None, |_, _, _| {}, window, cx)).icon(IconName::Sparkles)
                    })
                    .collect()
            }
        };
        // shortcut: « Détacher » (the conversation in a window of its own) needs the dock's detach, not ported: inert.
        let detach_tip = tr!("conversationPanel.detach_to_a_new_window");
        let heading = match (&current, wide) {
            (Some(s), true) => {
                let where_ = match &s.copy.kind {
                    CopyKind::Worktree { branch, .. } => format!("worktree {}", branch.clone().unwrap_or_default()).trim().to_string(),
                    _ => tr!("sessionHeader.session_copy").into(),
                };
                let (v1, s1) = (self.view.clone(), s.clone());
                let more = {
                    let (view, s) = (self.view.clone(), s.clone());
                    move |_: &mut Window, _: &mut App| {
                        let (v1, s1, v2, s2, v3, s3) = (view.clone(), s.clone(), view.clone(), s.clone(), view.clone(), s.clone());
                        vec![
                            Entry::item(tr!("sessionHeader.rename"), move |window, cx| super::rename_session(&v1, &s1, window, cx)).icon(IconName::Pencil),
                            Entry::item(tr!("sessionHeader.new_session_with_this_context"), move |window, cx| super::continue_in_new(&v2, &s2, |_, _| {}, window, cx)).icon(IconName::GitFork),
                            if super::is_open(&s3) { Entry::item(tr!("sessionHeader.close_session"), move |window, cx| super::close_session(&v3, &s3, window, cx)).icon(IconName::X).danger() } else { Entry::item(tr!("sessionHeader.delete_history"), move |window, cx| super::forget_session(&v3, &s3, window, cx)).icon(IconName::Eraser).danger() },
                        ]
                    }
                };
                h_flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .px_4()
                    .py(px(10.))
                    .child(v_flex().flex_1().min_w_0().child(div().truncate().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).child(v.title(s))).child(div().truncate().text_size(px(12.5)).text_color(theme.muted_foreground).child(format!("{} · {} · {where_}", v.agent_name(&s.agent), project_name(&s.project)))))
                    .child(button("session-detach", tr!("sessionHeader.detach"), Variant::Secondary, true, cx).child(icon(IconName::SquareArrowOutUpRight, 14.)).flex_row_reverse().opacity(0.5).tip(Side::Bottom, detach_tip, None::<&str>))
                    .child(if super::can_resume(s) {
                        button("session-resume", tr!("sessionHeader.resume"), Variant::Secondary, true, cx).child(icon(IconName::Play, 14.)).flex_row_reverse().on_click(move |_, window, cx| super::resume_session(&v1, &s1, window, cx))
                    } else {
                        let stop = super::can_stop(s);
                        button("session-stop", tr!("sessionHeader.stop"), Variant::Secondary, true, cx).child(icon(IconName::Square, 14.).text_color(theme.danger)).flex_row_reverse().when(!stop, |b| b.opacity(0.5)).when(stop, |b| b.on_click(move |_, window, cx| super::stop_session(&v1, &s1, window, cx)))
                    })
                    .child(menu::dropdown(icon_button("session-more", IconName::Ellipsis, 32., 16., cx).tip(Side::Bottom, tr!("sessionHeader.more_actions"), None::<&str>), true, more))
            }
            _ => {
                let tabs = sessions.iter().map(|s| {
                    let on = current.as_ref().is_some_and(|c| c.id == s.id);
                    let (view, id) = (self.view.clone(), s.id.0.clone());
                    let (mv, ms) = (self.view.clone(), s.clone());
                    h_flex()
                        .id(SharedString::from(format!("agent-tab-{}", s.id.0)))
                        .h_9()
                        .flex_shrink_0()
                        .items_center()
                        .gap_2()
                        .whitespace_nowrap()
                        .border_b_2()
                        .px_3()
                        .text_size(px(12.5))
                        .map(|t| if on { t.border_color(theme.primary).text_color(theme.foreground) } else { t.border_color(transparent_black()).text_color(theme.muted_foreground).hover(|t| t.text_color(theme.foreground)) })
                        .tip(Side::Bottom, format!("{} · {} · {}", s.title, v.agent_name(&s.agent), state_label(s)), None::<&str>)
                        .on_click(move |_, _, cx| view.update(cx, |v, cx| v.select(Some(id.clone()), cx)))
                        .on_mouse_down(MouseButton::Right, move |e, window, cx| {
                            let (v1, s1, v2, s2, v3, s3, v4, s4) = (mv.clone(), ms.clone(), mv.clone(), ms.clone(), mv.clone(), ms.clone(), mv.clone(), ms.clone());
                            let items = vec![
                                Entry::item(tr!("conversationPanel.rename"), move |window, cx| super::rename_session(&v1, &s1, window, cx)).icon(IconName::Pencil),
                                Entry::item(tr!("conversationPanel.detach_to_a_new_window"), |_, _| {}).icon(IconName::SquareArrowOutUpRight).disabled(true),
                                Entry::item(tr!("conversationPanel.stop"), move |window, cx| super::stop_session(&v2, &s2, window, cx)).icon(IconName::Square).disabled(ms.pid.is_none()),
                                Entry::Separator,
                                Entry::item(tr!("conversationPanel.new_session_with_this_context"), move |window, cx| super::continue_in_new(&v3, &s3, |_, _| {}, window, cx)).icon(IconName::GitFork),
                                Entry::item(tr!("conversationPanel.close_session"), move |window, cx| super::close_session(&v4, &s4, window, cx)).icon(IconName::X).danger(),
                            ];
                            menu::show(items, e.position, false, window, cx);
                        })
                        .child(div().size(px(7.)).flex_shrink_0().rounded_full().bg(dot_color(s, cx)))
                        .child(div().max_w(px(140.)).truncate().child(v.title(s)))
                });
                h_flex()
                    .h_9()
                    .flex_shrink_0()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.border)
                    .pl_1()
                    .pr(px(6.))
                    .child(h_flex().id("agent-tabs").flex_1().min_w_0().overflow_x_scroll().children(tabs))
                    .child(menu::dropdown(icon_button("agents-plus", IconName::Plus, 28., 16., cx).tip(Side::Bottom, tr!("conversationPanel.new_session"), None::<&str>), true, new_items))
                    .child(icon_button("agents-detach", IconName::SquareArrowOutUpRight, 28., 16., cx).opacity(0.5).tip(Side::Bottom, detach_tip, None::<&str>))
            }
        };
        let body = match (&current, &conversation) {
            (Some(s), Some(c)) => {
                let branch = match &s.copy.kind {
                    CopyKind::Worktree { branch, .. } => branch.clone(),
                    _ => None,
                };
                // At the end (or nothing to scroll): new content is followed; near the top, the older page is read.
                let (offset, max) = (-self.scroll.offset().y, self.scroll.max_offset().y);
                if max - offset < px(40.) {
                    self.scroll.scroll_to_bottom();
                }
                if c.older && max > px(0.) && offset < px(80.) {
                    let id = s.id.0.clone();
                    self.view.update(cx, |v, cx| v.load_older(&id, cx));
                }
                let blocks: Vec<AnyElement> = c.blocks.iter().map(|b| self.block(s, &root, &files, b, cx)).collect();
                let asked = self.view.read(cx).commit_asked.get(&s.id.0).copied();
                let last_agent = c.blocks.iter().rev().find_map(|b| match b {
                    Block::Message { who: Who::Agent, text, seq, .. } => Some((*seq, text.clone())),
                    _ => None,
                });
                let commit = asked.zip(last_agent).filter(|(at, (seq, _))| *seq as i64 > *at && s.state == SessionState::Ready).map(|(_, (_, text))| {
                    let (view, id) = (self.view.clone(), s.id.0.clone());
                    button("use-commit", tr!("messageList.use_as_commit_message"), Variant::Secondary, true, cx).h_7().on_click(move |_, _, cx| {
                        view.update(cx, |v, cx| {
                            v.commit_asked.remove(&id);
                            cx.emit(super::AgentsViewEvent::CommitMessage(super::clean_message(&text)));
                            cx.notify();
                        });
                    })
                });
                let changes = (!files.is_empty()).then(|| self.changes_card(s, &root, &files, cx));
                let cards: Vec<AnyElement> = s.pending_permissions.iter().enumerate().map(|(i, p)| self.permission_card(s, p, i, cx)).collect();
                let failure = match &s.state {
                    SessionState::Interrupted { reason } => Some(tr!("conversationPanel.session_interrupted", reason = reason.as_str())),
                    SessionState::Error { message } => Some(message.clone()),
                    _ => None,
                };
                let plan = with_plan.then(|| self.plan_column(c, s, &root, &files, cx));
                let composer = self.composer(s, Some(c), window, cx);
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .when(!wide, |col| {
                                col.child(
                                    h_flex()
                                        .flex_shrink_0()
                                        .items_center()
                                        .gap(px(6.))
                                        .border_b_1()
                                        .border_color(theme.border)
                                        .px_3()
                                        .py_2()
                                        .text_size(px(11.5))
                                        .text_color(theme.muted_foreground)
                                        .child(icon(IconName::GitBranch, 14.).flex_shrink_0())
                                        .child(div().min_w_0().truncate().font_family("JetBrains Mono").child(branch.map_or_else(|| tr!("conversationPanel.session_copy").to_string(), |b| format!("worktree · {b}"))))
                                        .child(div().flex_1())
                                        .child(div().flex_shrink_0().child(age(s.created, now))),
                                )
                            })
                            .child(
                                v_flex()
                                    .id("agent-messages")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .child(v_flex().gap_3().p_3().text_size(px(12.5)).line_height(px(19.4)).children(blocks).children(commit).children(changes).children(cards).children(failure.map(|f| div().text_size(px(11.5)).text_color(theme.danger).child(f)))),
                            )
                            .child(composer),
                    )
                    .children(plan)
                    .into_any_element()
            }
            (Some(_), None) => div().flex_1().into_any_element(),
            (None, _) => {
                let buttons = specs.iter().map(|(id, name, badge)| {
                    let (view, id) = (self.view.clone(), id.clone());
                    h_flex()
                        .id(SharedString::from(format!("start-{id}")))
                        .h_8()
                        .items_center()
                        .gap_2()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(theme.border)
                        .bg(t.surface_raised)
                        .px_3()
                        .text_size(px(12.))
                        .hover(|s| s.bg(theme.list_hover))
                        .child(agent_badge(badge.clone(), false, cx))
                        .child(format!("{} {name}", tr!("conversationPanel.new_session")))
                        .on_click(move |_, window, cx| super::start_session(&view, id.clone(), None, |_, _, _| {}, window, cx))
                });
                v_flex().flex_1().items_center().justify_center().gap_3().p_6().child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(tr!("conversationPanel.no_agent_session_in_this"))).child(v_flex().gap(px(6.)).children(buttons)).into_any_element()
            }
        };
        v_flex().size_full().relative().bg(theme.background).track_focus(&self.focus).child(measure).child(heading).child(body)
    }
}
