//! The agents in the window: their three panels (`agentSessions`, `agentConversation`, `agentSettings`), the
//! « Agents » / « Code » layouts (`layoutPreset.ts`), the activity bar's badge and the status bar's item
//! (`AgentsStatus.tsx`).
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use absinthe_i18n::{tr, trn};
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{register_panel, DockPlacement, PanelId};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::h_flex;
use gpui_kit::*;

use super::{add, handle, Restoring, Workbench};
use crate::agents::{is_active, AgentsView, ConversationPanel, Pane, SessionsPanel, SettingsPanel};
use crate::ui::{icon, Side, Tipped as _};

type Slot<P> = Rc<RefCell<Option<(PanelId, WeakEntity<P>)>>>;

/// A window's agents panels, once there are (restored ones included).
#[derive(Default, Clone)]
pub(super) struct AgentSlots {
    sessions: Slot<SessionsPanel>,
    conversation: Slot<ConversationPanel>,
    settings: Slot<SettingsPanel>,
}

#[derive(Default)]
struct Slots(HashMap<AnyWindowHandle, AgentSlots>);

impl Global for Slots {}

pub(super) fn slots_of(window: &Window, cx: &mut App) -> AgentSlots {
    cx.default_global::<Slots>().0.entry(window.window_handle()).or_default().clone()
}

/// The three panels, for a layout restored.
pub(super) fn register(cx: &mut App) {
    register_panel(cx, "agentSessions", |_, window, cx| {
        let project = cx.global::<Restoring>().project.clone();
        let view = AgentsView::of(&project, cx);
        let panel = cx.new(|cx| SessionsPanel::new(view, cx));
        *slots_of(window, cx).sessions.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "agentConversation", |_, window, cx| {
        let project = cx.global::<Restoring>().project.clone();
        let view = AgentsView::of(&project, cx);
        let panel = cx.new(|cx| ConversationPanel::new(view, window, cx));
        *slots_of(window, cx).conversation.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "agentSettings", |_, window, cx| {
        let project = cx.global::<Restoring>().project.clone();
        let view = AgentsView::of(&project, cx);
        let panel = cx.new(|cx| SettingsPanel::new(view, window, cx));
        *slots_of(window, cx).settings.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
}

fn alive<P: 'static>(slot: &Slot<P>, w: &Workbench, cx: &App) -> Option<(PanelId, WeakEntity<P>)> {
    slot.borrow().clone().filter(|(id, _)| w.area.read(cx).panel(*id).is_some())
}

impl Workbench {
    /// Shows one of the agents' panels (the one already open, or a new one: sessions on the left, the others on the
    /// right).
    /// « Détacher » of the conversation: the panel (and its session) in a window of its own.
    pub(crate) fn detach_conversation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = alive(&self.agent_slots.conversation, self, cx).and_then(|(_, p)| p.upgrade()) {
            self.detach_view(panel, window, cx);
        }
    }

    pub(crate) fn show_agents(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.agent_slots.clone();
        let shown = match pane {
            Pane::Sessions => alive(&s.sessions, self, cx).map(|(id, _)| id),
            Pane::Conversation => alive(&s.conversation, self, cx).map(|(id, _)| id),
            Pane::Settings => alive(&s.settings, self, cx).map(|(id, _)| id),
        };
        if let Some(id) = shown {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let view = self.agents.clone();
        match pane {
            Pane::Sessions => {
                let panel = cx.new(|cx| SessionsPanel::new(view, cx));
                *s.sessions.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel, DockPlacement::Left, Some(px(300.)), window, cx);
            }
            Pane::Conversation => {
                let panel = cx.new(|cx| ConversationPanel::new(view, window, cx));
                *s.conversation.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel, DockPlacement::Right, Some(px(420.)), window, cx);
            }
            Pane::Settings => {
                let panel = cx.new(|cx| SettingsPanel::new(view, window, cx));
                *s.settings.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
                add(&self.area, panel, DockPlacement::Right, Some(px(280.)), window, cx);
            }
        }
    }

    /// The activity bar's « Agents »: the conversation, shown or closed.
    pub(super) fn toggle_agents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match alive(&self.agent_slots.conversation, self, cx) {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_agents(Pane::Conversation, window, cx),
        }
    }

    pub(super) fn agents_shown(&self, cx: &App) -> bool {
        alive(&self.agent_slots.conversation, self, cx).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    /// The layout the window is in: « Agents » while the sessions column is open.
    pub(super) fn agents_layout_on(&self, cx: &App) -> bool {
        alive(&self.agent_slots.sessions, self, cx).is_some()
    }

    /// « Disposition › Agents » (jet-01 Agents): the side panels make room (the activity bar brings them back), then
    /// sessions (300) | conversation | session settings (280).
    pub(crate) fn agents_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.explorer.borrow().clone();
        if let Some((_, e)) = shown {
            self.close_panel(e, window, cx);
        }
        let shown = self.search.borrow().clone();
        if let Some((_, e)) = shown {
            self.close_panel(e, window, cx);
        }
        let shown = self.git_panel.borrow().clone();
        if let Some((_, e)) = shown {
            self.close_panel(e, window, cx);
        }
        let shown = self.deps_panel.borrow().clone();
        if let Some((_, e)) = shown {
            self.close_panel(e, window, cx);
        }
        let shown = self.debug_panel.borrow().clone();
        if let Some((_, e)) = shown {
            self.close_panel(e, window, cx);
        }
        self.show_agents(Pane::Sessions, window, cx);
        self.show_agents(Pane::Conversation, window, cx);
        let conversation = alive(&self.agent_slots.conversation, self, cx).map(|(id, _)| id);
        if alive(&self.agent_slots.settings, self, cx).is_none() {
            self.show_agents(Pane::Settings, window, cx);
            let id = alive(&self.agent_slots.settings, self, cx).map(|(id, _)| id);
            // The settings column to the right of the conversation.
            if let (Some(conv), Some(id)) = (conversation, id) {
                let node = self.area.read(cx).layout(DockPlacement::Right).and_then(|t| t.find_panel_node(conv));
                if let Some(node) = node {
                    // 280 px as in `layoutPreset.ts`; the conversation keeps the rest of the column.
                    let target = gpui_kit::component::dock::InsertTarget::Split { node, placement: gpui_kit::component::Placement::Right, size: Some(px(280.)) };
                    self.area.update(cx, |a, cx| a.move_panel(id, target, window, cx));
                }
            }
        }
        // The conversation takes what the columns leave, the editors keeping a strip.
        let width = f32::from(window.viewport_size().width);
        self.area.update(cx, |a, cx| {
            a.set_dock_size(DockPlacement::Left, px(300.), window, cx);
            a.set_dock_size(DockPlacement::Right, px((width - 580. - 160.).max(480.) + 280.), window, cx);
        });
    }

    /// « Disposition › Code »: the sessions and settings columns closed.
    pub(crate) fn code_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, e)) = alive(&self.agent_slots.sessions, self, cx) {
            self.close_panel(e, window, cx);
        }
        if let Some((_, e)) = alive(&self.agent_slots.settings, self, cx) {
            self.close_panel(e, window, cx);
        }
    }

    /// The activity bar's tooltip and badge: requests waiting (amber), then files to review.
    pub(super) fn agents_badge(&self, cx: &App) -> (String, usize, bool) {
        let (waiting, review) = self.agents.read(cx).badge();
        let mut label = vec!["Agents".to_string()];
        if waiting > 0 {
            label.push(trn!("count.request_waiting_one", "count.request_waiting_other", waiting));
        }
        if review > 0 {
            label.push(trn!("activityBar.to_review_one", "activityBar.to_review_other", review));
        }
        (label.join(", "), waiting + review, waiting > 0)
    }

    /// `AgentsStatus`: sessions at work and permissions waiting in every open project; opens the « Agents » layout.
    pub(super) fn agents_status(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let v = self.agents.read(cx);
        let active = v.all.iter().filter(|s| is_active(s)).count();
        let waiting: usize = v.all.iter().map(|s| s.pending_permissions.len()).sum();
        if active == 0 && waiting == 0 {
            return None;
        }
        let text = [(active > 0).then(|| trn!("count.active_one", "count.active_other", active)), (waiting > 0).then(|| trn!("count.permission_waiting_one", "count.permission_waiting_other", waiting))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let theme = cx.theme().clone();
        let color = if waiting > 0 { crate::style::tokens(cx).accent_2 } else { theme.muted_foreground };
        Some(
            h_flex()
                .id("status-agents")
                .h_6()
                .px_2()
                .gap(px(6.))
                .items_center()
                .flex_shrink_0()
                .whitespace_nowrap()
                .rounded(px(6.))
                .text_size(px(11.5))
                .text_color(color)
                .hover(|s| s.bg(theme.list_hover))
                .tip(Side::Top, tr!("agentsStatus.agent_sessions_open_the_agents"), None::<&str>)
                .child(icon(IconName::Sparkles, 14.))
                .child(text)
                .on_click(cx.listener(|this, _, window, cx| this.agents_layout(window, cx))),
        )
    }

    /// « Demander à l'agent » (`Ctrl+Maj+K`): the active editor's file as a chip, in the conversation.
    pub(crate) fn ask_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // shortcut: the editor's selection is not read yet (its state is private to the editor): the file goes as a chip.
        let file = self.active_file(window, cx);
        self.agents.update(cx, |v, cx| v.request_compose(file.into_iter().map(crate::agents::Chip::File).collect(), String::new(), cx));
        self.show_agents(Pane::Conversation, window, cx);
    }

    fn active_file(&self, window: &Window, cx: &App) -> Option<std::path::PathBuf> {
        let last = cx.try_global::<super::group::LastEditor>()?.0.get(&window.window_handle())?.clone();
        Some(last.view().downcast::<crate::editor::EditorPanel>().ok()?.read(cx).path().to_path_buf())
    }

    /// « Agents : corriger les erreurs du projet »: every error of the project to a session.
    pub(crate) fn fix_errors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let problems: Vec<_> = self.project.problems().into_iter().filter(|p| p.severity == 1).map(|p| (p.path, p.line, p.message)).collect();
        crate::agents::fix_with_agent(&self.agents.clone(), problems, window, cx);
    }

    /// The palette's `agents.*` commands.
    pub(super) fn run_agents(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.agents.clone();
        let shown = view.read(cx).shown().cloned();
        match (what, shown) {
            ("toggle", _) => self.toggle_agents(window, cx),
            ("ask", _) => self.ask_agent(window, cx),
            ("fix", _) => self.fix_errors(window, cx),
            ("layout", _) => self.agents_layout(window, cx),
            ("layoutCode", _) => self.code_layout(window, cx),
            ("rename", Some(s)) => crate::agents::rename_session(&view, &s, window, cx),
            ("stop", Some(s)) => crate::agents::stop_session(&view, &s, window, cx),
            ("resume", Some(s)) => crate::agents::resume_session(&view, &s, window, cx),
            ("continue", Some(s)) => crate::agents::continue_in_new(&view, &s, crate::agents::show_conversation, window, cx),
            ("close", Some(s)) => crate::agents::close_session(&view, &s, window, cx),
            _ => {}
        }
    }

    /// « Utiliser comme message du commit »: in the Git panel's field.
    pub(super) fn on_agents(&mut self, ev: &crate::agents::AgentsViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        let crate::agents::AgentsViewEvent::CommitMessage(text) = ev;
        if !window.is_window_active() {
            return;
        }
        self.show_git(window, cx);
        if let Some(panel) = self.git_panel.borrow().clone().and_then(|(_, p)| p.upgrade()) {
            panel.update(cx, |p, cx| p.set_message(text.clone(), window, cx));
        }
    }
}
