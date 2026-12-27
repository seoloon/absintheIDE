//! The tool bar (left): which tools, in what order, and drawing it.

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::Workbench;
use crate::ui::menu::{self, Entry};
use crate::ui::{self, icon, Side, Tipped as _};
use super::NewTerminal;
use crate::{keymap, style};

/// A separator in the bar's order.
pub(super) const SEP: &str = "|";

/// The IDE's tools in their first order.
const BUILTIN: [&str; 13] = ["files", "search", "git", SEP, "deps", "db", "docker", SEP, "debug", "terminal", SEP, "agents", SEP];

/// `stored`, with the tools it does not know yet: after the tool that precedes them in `default`, or in a group of
/// their own at the end. Ids `default` no longer has stay: a plugin turned off keeps its place.
pub(super) fn full(default: &[String], stored: &[String]) -> Vec<String> {
    if stored.is_empty() {
        return default.to_vec();
    }
    let mut out = stored.to_vec();
    for (i, id) in default.iter().enumerate() {
        if id == SEP || out.contains(id) {
            continue;
        }
        match default[..i].iter().rev().take_while(|p| *p != SEP).find_map(|p| out.iter().position(|o| o == p)) {
            Some(at) => out.insert(at + 1, id.clone()),
            None => {
                // The first of its group: a new one, unless a group mate is placed later from it.
                out.push(SEP.into());
                out.push(id.clone());
            }
        }
    }
    out
}

/// What the bar shows: `full` without the hidden and the absent, and without empty groups.
pub(super) fn arrange(default: &[String], stored: &[String], hidden: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in full(default, stored) {
        if id == SEP {
            if out.last().is_some_and(|l| l != SEP) {
                out.push(id);
            }
        } else if default.contains(&id) && !hidden.contains(&id) && !out.contains(&id) {
            out.push(id);
        }
    }
    if out.last().is_some_and(|l| l == SEP) {
        out.pop();
    }
    out
}

/// `order` with `dragged` at `target`'s place; unchanged if either is not in it.
pub(super) fn moved(order: &[String], dragged: &str, target: &str) -> Vec<String> {
    let mut out = order.to_vec();
    let at = |id: &str| order.iter().position(|o| o == id);
    if let (Some(from), Some(to)) = (at(dragged), at(target))
        && from != to
    {
        let item = out.remove(from);
        out.insert(to.min(out.len()), item);
    }
    out
}

/// Whether a separator is shown right under `tool`, and whether a tool is shown further down.
fn below(shown: &[String], tool: &str) -> Option<bool> {
    let at = shown.iter().position(|s| s == tool)?;
    shown.get(at + 1).map(|next| next == SEP)
}

/// `order` with a separator under `tool`, or without those between `tool` and the next shown one.
fn toggled_separator(order: &[String], shown: &[String], tool: &str) -> Vec<String> {
    let mut out = order.to_vec();
    let (Some(at), Some(separated)) = (order.iter().position(|o| o == tool), below(shown, tool)) else { return out };
    if !separated {
        out.insert(at + 1, SEP.into());
        return out;
    }
    let end = order[at + 1..].iter().position(|o| o != SEP && shown.contains(o)).map_or(order.len(), |n| at + 1 + n);
    let kept: Vec<String> = out.drain(at + 1..end).filter(|o| o != SEP).collect();
    out.splice(at + 1..at + 1, kept);
    out
}

/// A tool's button, as a dragged one is known.
#[derive(Clone)]
struct DraggedTool(String);

struct Ghost(IconName, Option<SharedString>);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().flex().size_8().items_center().justify_center().rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).text_color(theme.foreground).map(|d| match &self.1 {
            Some(path) => d.child(svg().path(path.clone()).size(px(16.)).text_color(theme.foreground)),
            None => d.child(icon(self.0, 16.)),
        })
    }
}

/// A tool the bar can show.
struct Tool {
    id: String,
    icon: IconName,
    /// The asset path of an icon instead: a plugin's (a Tabler one, or its own).
    named: Option<SharedString>,
    label: String,
    shortcut: Option<String>,
    active: bool,
    badge: Option<(usize, Hsla)>,
}

impl Workbench {
    /// Every tool of this window, in the first order.
    fn tools(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Tool> {
        let primary = cx.theme().primary;
        let accent_2 = style::tokens(cx).accent_2;
        let changes = self.git_changes();
        let git = match changes {
            0 => "Git".to_string(),
            1 => format!("Git, {}", tr!("count.change_one", count = changes)),
            n => format!("Git, {}", tr!("count.change_other", count = n)),
        };
        let (agents, n, waiting) = self.agents_badge(cx);
        let tool = |id: &str, icon: IconName, label: String, key: Option<&str>, active: bool| Tool { id: id.into(), icon, named: None, label, shortcut: key.map(keymap::label), active, badge: None };
        let mut tools = vec![
            tool("files", IconName::Files, tr!("activityBar.explorer").to_string(), None, self.explorer_shown(cx)),
            tool("search", IconName::Search, tr!("activityBar.search_in_project").to_string(), Some("searchPanel"), self.search_shown(cx)),
            Tool { badge: (changes > 0).then_some((changes, primary)), ..tool("git", IconName::GitBranch, git, Some("gitPanel"), self.git_shown(cx)) },
            tool("deps", IconName::Package, tr!("activityBar.dependencies").to_string(), Some("depsPanel"), self.deps_shown(cx)),
            tool("db", IconName::Database, tr!("activityBar.databases").to_string(), Some("dbPanel"), self.db_shown(window, cx)),
            tool("docker", IconName::Container, "Docker".into(), Some("dockerPanel"), self.docker_shown(cx)),
            tool("debug", IconName::Play, tr!("activityBar.run_and_debug").to_string(), None, self.debug_shown(cx)),
            tool("terminal", IconName::SquareTerminal, tr!("activityBar.new_terminal").to_string(), Some("newTerminal"), false),
            Tool { badge: (n > 0).then_some((n, if waiting { accent_2 } else { primary })), ..tool("agents", IconName::Sparkles, agents, Some("agentsDashboard"), self.agents_shown(cx)) },
        ];
        let french = absinthe_i18n::language() == "fr";
        let merged = self.project.shell().plugins_merged(Some(&self.project.root));
        for p in merged.panels.iter().filter(|p| p.item.toolbar) {
            let count = self.project.plugin_badge(&p.plugin, &p.item.id) as usize;
            tools.push(Tool {
                id: format!("plugin:{}/{}", p.plugin, p.item.id),
                icon: IconName::LayoutDashboard,
                named: p.item.icon.as_ref().and_then(|icon| match icon.ends_with(".svg") {
                    true => merged.panel_icons.get(&format!("{}/{}", p.plugin, p.item.id)).map(|svg| crate::plugins::panel_icon(svg).into()),
                    false => crate::icons::tabler(icon).map(|_| format!("tabler/{icon}.svg").into()),
                }),
                label: p.item.label(french).to_string(),
                shortcut: None,
                active: self.plugin_panel_shown(&p.plugin, &p.item.id, cx),
                badge: (count > 0).then_some((count, primary)),
            });
        }
        tools
    }

    fn default_order(tools: &[Tool]) -> Vec<String> {
        let mut order: Vec<String> = BUILTIN.iter().map(|s| s.to_string()).collect();
        order.extend(tools.iter().map(|t| t.id.clone()).filter(|id| id.starts_with("plugin:")));
        order
    }

    fn press_tool(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match id {
            "files" => self.toggle_explorer(window, cx),
            "search" => self.toggle_search(window, cx),
            "git" => self.toggle_git(window, cx),
            "deps" => self.toggle_deps(window, cx),
            "db" => self.toggle_db(window, cx),
            "docker" => self.toggle_docker(window, cx),
            "debug" => self.toggle_debug(window, cx),
            "terminal" => self.new_terminal(&NewTerminal, window, cx),
            "agents" => self.toggle_agents(window, cx),
            _ => {
                if let Some((plugin, panel)) = id.strip_prefix("plugin:").and_then(|p| p.split_once('/')) {
                    self.toggle_plugin_panel(plugin, panel, window, cx);
                }
            }
        }
    }

    /// The list of tools, ticked when shown; `at` where it opens, `under` the tool it was opened on.
    pub(super) fn toolbar_menu(&mut self, at: Option<Point<Pixels>>, under: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let shell = self.project.shell().clone();
        let settings = crate::settings::current(&shell, cx);
        let tools = self.tools(window, cx);
        let default = Self::default_order(&tools);
        let shown = arrange(&default, &settings.toolbar_order, &settings.toolbar_hidden);
        let mut items: Vec<Entry> = Vec::new();
        if let Some((tool, separated)) = under.and_then(|t| below(&shown, &t).map(|s| (t, s))) {
            let (shell, me) = (shell.clone(), cx.weak_entity());
            let label = if separated { tr!("rs.app.toolbar.remove_separator") } else { tr!("rs.app.toolbar.add_separator") };
            items.push(Entry::item(label, move |_, cx| {
                let (default, shown, tool) = (default.clone(), shown.clone(), tool.clone());
                crate::settings::update(&shell, move |s| s.toolbar_order = toggled_separator(&full(&default, &s.toolbar_order), &shown, &tool), cx);
                me.update(cx, |_, cx| cx.notify()).ok();
            }));
            items.push(Entry::Separator);
        }
        items.extend(tools.into_iter().map(|t| {
            let (shell, me) = (shell.clone(), cx.weak_entity());
            let shown = !settings.toolbar_hidden.contains(&t.id);
            // The Git and agents labels carry a count: the list names the tool alone.
            let label = match t.id.as_str() {
                "git" => "Git".to_string(),
                "agents" => "Agents".to_string(),
                _ => t.label,
            };
            Entry::check(label, shown, move |_, cx| {
                let id = t.id.clone();
                crate::settings::update(&shell, move |s| {
                    s.toolbar_hidden.retain(|h| *h != id);
                    if shown {
                        s.toolbar_hidden.push(id);
                    }
                }, cx);
                me.update(cx, |_, cx| cx.notify()).ok();
            })
        }));
        let me = cx.weak_entity();
        items.push(Entry::Separator);
        items.push(Entry::item(tr!("rs.app.toolbar.reset"), move |_, cx| {
            crate::settings::update(&shell, |s| {
                s.toolbar_order.clear();
                s.toolbar_hidden.clear();
            }, cx);
            me.update(cx, |_, cx| cx.notify()).ok();
        }).icon(IconName::RefreshCw));
        let at = at.unwrap_or_else(|| point(px(64.), px(96.)));
        menu::show(items, at, false, window, cx);
    }

    /// The tool bar: the island on the left, 48 px wide, 32 px buttons; settings stay at the bottom, the rest scrolls.
    pub(super) fn activity_bar(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = cx.theme().clone();
        let accent_muted = style::tokens(cx).accent_muted;
        let arranging = window.modifiers().shift;
        let shell = self.project.shell().clone();
        let settings = crate::settings::current(&shell, cx);
        let mut tools = self.tools(window, cx);
        let default = Self::default_order(&tools);
        let shown = arrange(&default, &settings.toolbar_order, &settings.toolbar_hidden);
        let button = |id: SharedString, active: bool| {
            let (hover, fg) = (theme.list_hover, theme.foreground);
            div().id(id).relative().flex().flex_shrink_0().size_8().items_center().justify_center().rounded(px(8.)).map(|s| {
                if active { s.bg(accent_muted).text_color(theme.primary) } else { s.text_color(theme.muted_foreground).hover(move |s| s.bg(hover).text_color(fg)) }
            })
        };
        let mut list = gpui_kit::component::v_flex().id("toolbar").w_full().flex_1().min_h_0().overflow_y_scroll().items_center().gap_1();
        // The last tool drawn: what a right click on a separator acts on.
        let mut above = None;
        for (i, id) in shown.into_iter().enumerate() {
            if id == SEP {
                let under = above.clone();
                list = list.child(div().id(("toolbar-sep", i)).flex().w_full().justify_center().flex_shrink_0().py_1().child(ui::rule_h(20., cx)).on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.toolbar_menu(Some(e.position), under.clone(), window, cx);
                })));
                continue;
            }
            above = Some(id.clone());
            let under = id.clone();
            let Some(at) = tools.iter().position(|t| t.id == id) else { continue };
            let t = tools.swap_remove(at);
            let (icon_name, named, press, drop_on) = (t.icon, t.named.clone(), id.clone(), id.clone());
            let b = button(SharedString::from(format!("act-{id}")), t.active)
                .tip(Side::Right, t.label.clone(), t.shortcut)
                .map(|b| match &t.named {
                    Some(path) => b.child(svg().path(path.clone()).size(px(16.)).text_color(if t.active { theme.primary } else { theme.muted_foreground })),
                    None => b.child(icon(t.icon, 16.)),
                })
                .when_some(t.badge, |b, (n, color)| b.child(ui::badge_dot(n, color, cx)))
                .on_click(cx.listener(move |this, _, window, cx| this.press_tool(&press, window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.toolbar_menu(Some(e.position), Some(under.clone()), window, cx);
                }))
                // Shift+drag arranges; without Shift a press stays a click, however the pointer moves.
                .when(arranging, |b| b.cursor_grab().on_drag(DraggedTool(id.clone()), move |_, _, _, cx| cx.new(|_| Ghost(icon_name, named.clone()))))
                .drag_over::<DraggedTool>(move |s, _, _, _| s.bg(accent_muted))
                .on_drop(cx.listener({
                    let default = default.clone();
                    move |this, dragged: &DraggedTool, _, cx| {
                        let (default, from, to) = (default.clone(), dragged.0.clone(), drop_on.clone());
                        crate::settings::update(&this.project.shell().clone(), move |s| s.toolbar_order = moved(&full(&default, &s.toolbar_order), &from, &to), cx);
                        cx.notify();
                    }
                }));
            list = list.child(b);
        }
        gpui_kit::component::v_flex()
            .w(px(48.))
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .py_2()
            .rounded(theme.radius_lg)
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .shadow(style::tokens(cx).shadow_float())
            .on_mouse_down(MouseButton::Right, cx.listener(|this, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.toolbar_menu(Some(e.position), None, window, cx);
            }))
            .child(list)
            .child(
                button("act-settings".into(), false)
                    .tip(Side::Right, tr!("activityBar.settings").to_string(), Some(keymap::label("settings")))
                    .child(icon(IconName::Settings2, 16.))
                    .on_click(cx.listener(|this, _, window, cx| drop(this.show_settings(crate::settings::Tab::General, window, cx)))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{arrange, moved, toggled_separator, SEP};

    fn v(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_stored_order_is_kept_and_new_tools_find_their_place() {
        let default = v("files git | deps db | term");
        assert_eq!(arrange(&default, &[], &[]), default);
        // Stored by the user; `db` and a plugin's tool arrived since.
        let stored = v("term files | git deps |");
        assert_eq!(arrange(&default, &stored, &[]), v("term files | git deps db"));
        let with_plugin = v("files git | deps db | term | plugin:a/p");
        assert_eq!(arrange(&with_plugin, &stored, &[]), v("term files | git deps db | plugin:a/p"));
        // A tool that is gone (its plugin is off) leaves no hole.
        assert_eq!(arrange(&default, &v("plugin:gone/x | files git | deps db | term"), &[]), default);
    }

    #[test]
    fn hidden_tools_leave_no_empty_group() {
        let default = v("files git | deps db | term");
        assert_eq!(arrange(&default, &[], &v("deps db")), v("files git | term"));
        assert_eq!(arrange(&default, &[], &v("files git")), v("deps db | term"));
        assert!(arrange(&default, &[], &v("files git deps db term")).is_empty());
    }

    #[test]
    fn a_separator_is_added_or_removed_under_a_tool() {
        let order = v("files git | deps db");
        let shown = order.clone();
        assert_eq!(toggled_separator(&order, &shown, "files"), v("files | git | deps db"));
        assert_eq!(toggled_separator(&order, &shown, "git"), v("files git deps db"));
        // Nothing to separate under the last tool.
        assert_eq!(toggled_separator(&order, &shown, "db"), order);
        // Separators around a hidden tool show as one: both go, the tool keeps its place.
        let order = v("files | deps | git");
        assert_eq!(toggled_separator(&order, &v("files | git"), "files"), v("files deps git"));
    }

    #[test]
    fn a_dragged_tool_takes_the_place_it_is_dropped_on() {
        let order = v("files git | deps");
        assert_eq!(moved(&order, "files", "git"), v("git files | deps"));
        assert_eq!(moved(&order, "deps", "files"), v("deps files git |"));
        assert_eq!(moved(&order, "files", "deps"), v("git | deps files"));
        assert_eq!(moved(&order, "files", "files"), order);
        assert_eq!(moved(&order, "nothing", "files"), order);
        assert_eq!(SEP, "|");
    }
}
