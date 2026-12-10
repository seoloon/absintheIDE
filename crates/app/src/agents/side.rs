//! « RÉGLAGES DE LA SESSION » (`SessionSettingsPanel.tsx`, jet-01 Agents, right column), for the session the
//! conversation shows: the permission mode, what the session may touch, the rules (`RulesEditor.tsx`) and the MCP
//! servers a session gets.
use absinthe_agents::rules::{Rule, Scope, Verdict};
use absinthe_agents::workspace::CopyKind;
use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::sessions::{caps, pill};
use super::{AgentsView, Tone};
use crate::style;
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, segment, segmented, Side, Tipped as _};

/// The modes as Réglages names them (`MODE_LABEL` of SessionSettingsPanel.tsx).
fn mode_label(id: &str, name: &str) -> String {
    match id {
        "default" => tr!("sessionSettingsPanel.ask").into(),
        "acceptEdits" => tr!("sessionSettingsPanel.edits").into(),
        "plan" => tr!("sessionSettingsPanel.plan_only").into(),
        "auto" => "Auto".into(),
        _ => name.to_string(),
    }
}

const KINDS: [&str; 5] = ["execute", "edit", "read", "delete", "fetch"];

fn kind_label(k: &str) -> &'static str {
    match k {
        "execute" => tr!("rulesEditor.command"),
        "edit" => tr!("rulesEditor.edit"),
        "read" => tr!("rulesEditor.read"),
        "delete" => tr!("rulesEditor.delete"),
        _ => tr!("rulesEditor.network"),
    }
}

fn verdict_look(v: Verdict) -> (&'static str, Tone) {
    match v {
        Verdict::Always => (tr!("rulesEditor.always"), Tone::Accent),
        Verdict::Ask => (tr!("rulesEditor.ask"), Tone::Warn),
        Verdict::Never => (tr!("rulesEditor.never"), Tone::Danger),
    }
}

pub struct SettingsPanel {
    view: Entity<AgentsView>,
    /// (shipped, global, project).
    rules: (Vec<Rule>, Vec<Rule>, Vec<Rule>),
    mcp: Vec<String>,
    kind: &'static str,
    verdict: Verdict,
    scope: Scope,
    pattern: Entity<InputState>,
    focus: FocusHandle,
    pub shown: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for SettingsPanel {}

impl Focusable for SettingsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for SettingsPanel {
    fn panel_name(&self) -> &'static str {
        "agentSettings"
    }

    fn set_active(&mut self, active: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.shown = active;
        if active {
            self.load(cx);
        }
        cx.notify();
    }
}

impl Panel for SettingsPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex().gap_2().child(icon(IconName::Shield, 14.).flex_shrink_0()).child(tr!("sessionSettingsPanel.session_settings"))
    }

    fn title_bar(&self, _: &App) -> bool {
        false
    }
}

impl SettingsPanel {
    pub fn new(view: Entity<AgentsView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let pattern = cx.new(|cx| InputState::new(window, cx).placeholder("cargo test * · git push"));
        let subs = vec![
            cx.observe(&view, |_, _, cx| cx.notify()),
            cx.subscribe_in(&pattern, window, |this: &mut Self, _, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => this.add(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            }),
        ];
        let mut this = Self { view, rules: Default::default(), mcp: Vec::new(), kind: "execute", verdict: Verdict::Ask, scope: Scope::Project, pattern, focus: cx.focus_handle(), shown: false, _subs: subs };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &App) {
        let project = &self.view.read(cx).project;
        self.rules = project.agent_rules();
        self.mcp = project.mcp_names();
    }

    fn save(&mut self, scope: Scope, list: Vec<Rule>, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.view.read(cx).project.agent_rules_set(scope == Scope::Project, &list) {
            crate::ui::dialog::fail(e, window, cx);
        }
        self.load(cx);
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = self.pattern.read(cx).value().trim().to_string();
        if pattern.is_empty() {
            return;
        }
        let Ok(kind) = serde_json::from_value(serde_json::Value::from(self.kind)) else { return };
        let mut list = if self.scope == Scope::Project { self.rules.2.clone() } else { self.rules.1.clone() };
        list.push(Rule { kind, pattern, verdict: self.verdict, scope: self.scope });
        self.save(self.scope, list, window, cx);
        self.pattern.update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// A select of the rules editor: the field, its menu.
    fn select(id: &'static str, label: String, items: Vec<(String, Box<dyn Fn(&mut Self, &mut Context<Self>)>)>, cx: &mut Context<Self>) -> Div {
        let theme = cx.theme().clone();
        let me = cx.entity().downgrade();
        let items = std::rc::Rc::new(items);
        let trigger = h_flex().id(id).h_7().min_w(px(110.)).flex_1().items_center().gap_1().rounded(px(6.)).border_1().border_color(theme.border).bg(style::tokens(cx).surface_raised).px(px(6.)).text_size(px(12.)).child(div().flex_1().child(label)).child(icon(IconName::ChevronDown, 12.).text_color(theme.muted_foreground));
        menu::dropdown(trigger, false, move |_, _| {
            (0..items.len())
                .map(|i| {
                    let (me, items) = (me.clone(), items.clone());
                    Entry::item(items[i].0.clone(), move |_, cx| {
                        me.update(cx, |this, cx| {
                            (items[i].1)(this, cx);
                            cx.notify();
                        })
                        .ok();
                    })
                })
                .collect()
        })
        .flex_1()
        .min_w(px(110.))
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kinds = Self::select("rule-kind", kind_label(self.kind).into(), KINDS.iter().map(|k| (kind_label(k).to_string(), Box::new(move |this: &mut Self, _: &mut Context<Self>| this.kind = k) as Box<dyn Fn(&mut Self, &mut Context<Self>)>)).collect(), cx);
        let verdicts = Self::select("rule-verdict", verdict_look(self.verdict).0.into(), [Verdict::Always, Verdict::Ask, Verdict::Never].into_iter().map(|v| (verdict_look(v).0.to_string(), Box::new(move |this: &mut Self, _: &mut Context<Self>| this.verdict = v) as Box<dyn Fn(&mut Self, &mut Context<Self>)>)).collect(), cx);
        let scopes = Self::select(
            "rule-scope",
            if self.scope == Scope::Project { tr!("rulesEditor.project").into() } else { "Global".into() },
            vec![(tr!("rulesEditor.project").to_string(), Box::new(|this: &mut Self, _: &mut Context<Self>| this.scope = Scope::Project) as Box<dyn Fn(&mut Self, &mut Context<Self>)>), ("Global".to_string(), Box::new(|this: &mut Self, _: &mut Context<Self>| this.scope = Scope::Global))],
            cx,
        );
        let theme = cx.theme().clone();
        let v = self.view.read(cx);
        let s = v.shown().cloned();
        let mode = s.as_ref().and_then(|s| v.conversations.get(&s.id.0).and_then(|c| c.mode.clone()).or_else(|| s.modes.as_ref().map(|m| m.current_mode_id.clone())));
        let modes: Vec<(String, String)> = s.as_ref().and_then(|s| s.modes.as_ref()).map(|m| m.available_modes.iter().filter(|m| m.id != "bypassPermissions").map(|m| (m.id.clone(), m.name.clone())).collect()).unwrap_or_default();
        let h = |text: &'static str| div().pb_2().text_size(px(13.)).text_color(theme.muted_foreground).child(text);
        let fact = |ok: bool, text: &'static str| {
            h_flex().items_center().gap_2().text_size(px(13.)).child(icon(if ok { IconName::Check } else { IconName::X }, 15.).flex_shrink_0().text_color(if ok { theme.primary } else { theme.muted_foreground })).child(div().flex_1().min_w_0().when(!ok, |d| d.text_color(theme.muted_foreground)).child(text))
        };
        let mode_row = s.as_ref().filter(|_| !modes.is_empty()).map(|s| {
            let chosen = mode.clone().unwrap_or_else(|| modes[0].0.clone());
            v_flex().child(h(tr!("sessionSettingsPanel.permission_mode"))).child(segmented(cx).children(modes.iter().map(|(id, name)| {
                let (view, sid, m) = (self.view.clone(), s.id.0.clone(), id.clone());
                segment(SharedString::from(format!("mode-{id}")), mode_label(id, name), chosen == *id, cx).on_click(move |_, window, cx| super::set_mode(&view, &sid, m.clone(), window, cx))
            })))
        });
        let access = s.as_ref().map(|s| {
            let worktree = matches!(s.copy.kind, CopyKind::Worktree { .. });
            v_flex()
                .child(h(tr!("sessionSettingsPanel.project_access")))
                .child(v_flex().gap(px(6.)).child(fact(true, tr!("sessionSettingsPanel.read_the_whole_repository_in"))).child(fact(true, if worktree { tr!("sessionSettingsPanel.write_the_session_s_copy") } else { tr!("sessionSettingsPanel.write_the_session_copy") })).child(fact(false, tr!("sessionSettingsPanel.env_files_and_files_ignored"))))
        });
        // The global file starts as the shipped rules: those are shown once, locked.
        let (shipped, global, project) = &self.rules;
        let same = |a: &Rule, b: &Rule| a.kind == b.kind && a.pattern == b.pattern && a.verdict == b.verdict;
        let all: Vec<(Rule, bool)> = project.iter().map(|r| (r.clone(), false)).chain(global.iter().filter(|g| !shipped.iter().any(|r| same(r, g))).map(|r| (r.clone(), false))).chain(shipped.iter().map(|r| (r.clone(), true))).collect();
        let lines = [Verdict::Always, Verdict::Ask, Verdict::Never].into_iter().filter(|v| all.iter().any(|(r, _)| r.verdict == *v)).map(|verdict| {
            let (label, tone) = verdict_look(verdict);
            h_flex().items_start().gap_2().text_size(px(12.5)).child(pill(label, tone, cx).mt(px(2.))).child(h_flex().flex_1().min_w_0().flex_wrap().gap_x_2().gap_y_1().font_family("JetBrains Mono").children(all.iter().enumerate().filter(|(_, (r, _))| r.verdict == verdict).map(|(i, (r, locked))| {
                let tip = if *locked { tr!("rulesEditor.rule_shipped_with_the_ide") } else if r.scope == Scope::Project { tr!("rulesEditor.rule_of_this_project") } else { tr!("rulesEditor.global_rule") };
                let rule = r.clone();
                h_flex().id(("rule", i)).items_center().gap_1().tip(Side::Top, tip, None::<&str>).child(r.pattern.clone()).when(!locked, |d| {
                    d.child(
                        div()
                            .id(("rule-x", i))
                            .text_color(theme.muted_foreground)
                            .hover(|s| s.text_color(theme.danger))
                            .child(icon(IconName::X, 12.))
                            .tip(Side::Top, tr!("rulesEditor.delete_rule", pattern = rule.pattern.as_str()), None::<&str>)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                let list: Vec<Rule> = if rule.scope == Scope::Project { this.rules.2.clone() } else { this.rules.1.clone() }.into_iter().filter(|x| *x != rule).collect();
                                this.save(rule.scope, list, window, cx);
                            })),
                    )
                })
            })))
        });
        let can_add = !self.pattern.read(cx).value().trim().is_empty();
        let t = style::tokens(cx);
        let rules = v_flex()
            .gap_2()
            .children(lines)
            .child(
                v_flex()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .pt_3()
                    .child(h_flex().flex_wrap().gap_2().child(kinds).child(verdicts).child(scopes))
                    .child(div().h_8().rounded(px(6.)).border_1().border_color(theme.border).bg(t.surface_raised).px(px(6.)).flex().items_center().child(Input::new(&self.pattern).appearance(false).font_family("JetBrains Mono").text_size(px(12.))))
                    .child(
                        h_flex().justify_end().child(
                            h_flex()
                                .id("rule-add")
                                .h_7()
                                .items_center()
                                .gap_1()
                                .rounded(px(8.))
                                .border_1()
                                .border_color(theme.border)
                                .bg(t.surface_raised)
                                .px_2()
                                .text_size(px(12.))
                                .child(icon(IconName::Plus, 14.))
                                .child(tr!("rulesEditor.add"))
                                .tip(Side::Top, tr!("rulesEditor.add_rule"), None::<&str>)
                                .when(!can_add, |b| b.opacity(0.5))
                                .when(can_add, |b| b.hover(|s| s.bg(theme.list_hover)).on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))),
                        ),
                    ),
            );
        let accent = theme.primary;
        let servers = v_flex()
            .child(h(tr!("sessionSettingsPanel.mcp_servers")))
            .child(v_flex().gap(px(6.)).children(self.mcp.iter().map(|n| h_flex().items_center().gap_2().text_size(px(13.)).child(icon(IconName::Plug, 15.).flex_shrink_0().text_color(theme.muted_foreground)).child(n.clone()))))
            .when(self.mcp.is_empty(), |d| d.child(div().text_size(px(12.5)).text_color(theme.muted_foreground).child(tr!("sessionSettingsPanel.no_server"))))
            .child(div().id("mcp-manage").mt_2().text_size(px(12.5)).text_color(accent).hover(|s| s.underline()).child(tr!("sessionSettingsPanel.manage_servers")).on_click(|_, window, cx| {
                let wb = crate::workbench::of_window(window, cx);
                wb.update(cx, |w, cx| w.show_settings(crate::settings::Tab::Mcp, window, cx)).ok();
            }));
        let none = s.is_none().then(|| div().text_size(px(12.5)).text_color(theme.muted_foreground).child(tr!("sessionSettingsPanel.no_open_session_in_this")));
        let _ = window;
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(h_flex().h(px(48.)).flex_shrink_0().items_center().pl_4().pr(px(10.)).child(caps(tr!("sessionSettingsPanel.session_settings"), cx)))
            .child(v_flex().id("agent-settings").flex_1().min_h_0().overflow_y_scroll().gap_6().px_4().pb_4().children(mode_row).children(access).child(v_flex().child(h(tr!("sessionSettingsPanel.rules"))).child(rules)).child(servers).children(none))
    }
}
