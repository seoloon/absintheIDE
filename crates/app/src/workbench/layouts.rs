//! « Disposition »: which tool panels are open on each side, and how wide. The editors and the terminals are never
//! touched. « Code » and « Agents » come back as this project left them; the user's own are saved, exported and shared as
//! JSON files (`<data>/layouts.json`).
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{BasePanelView, DockPlacement, InsertTarget, PanelId};
use gpui_kit::component::Placement;
use gpui_kit::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{drop_empty_docks, Workbench};
use crate::agents::Pane;
use crate::ui::dialog::{self, Answer, Confirm, Prompt};
use crate::ui::menu::Entry;

const FORMAT: u32 = 1;
pub(super) const CODE: &str = "code";
pub(super) const AGENTS: &str = "agents";
/// A project's current layout and its arrangements (`Store::save_project`).
const STATE: &str = "layout-state";
/// The sides, with their key in a dumped dock area.
const SIDES: [(DockPlacement, &str); 3] = [(DockPlacement::Left, "left_dock"), (DockPlacement::Right, "right_dock"), (DockPlacement::Bottom, "bottom_dock")];
/// What a layout holds: the other panels (editors, terminals, previews…) are the user's work.
const TOOLS: [&str; 16] = ["explorer", "search", "git", "dependencies", "docker", "history", "debug", "debugConsole", "problems", "output", "cargo", "dbExplorer", "agentSessions", "agentConversation", "agentSettings", "plugin"];

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
pub(super) struct Layout {
    #[serde(rename = "absintheLayout")]
    format: u32,
    name: String,
    #[serde(default)]
    left: Side,
    #[serde(default)]
    right: Side,
    #[serde(default)]
    bottom: Side,
}

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
struct Side {
    #[serde(default)]
    size: Option<f32>,
    /// The groups are one under the other, else side by side.
    #[serde(default)]
    vertical: bool,
    /// Each group's share of a split side, in pixels.
    #[serde(default)]
    sizes: Vec<f32>,
    /// Tab groups, each a list of panels.
    #[serde(default)]
    groups: Vec<Vec<Leaf>>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
struct Leaf {
    panel: String,
    /// A plugin's panel: the plugin, and which of its panels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    plugin: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<String>,
}

impl Leaf {
    fn new(panel: &str) -> Self {
        Self { panel: panel.into(), plugin: None, id: None }
    }
}

#[derive(Serialize, Deserialize, Default)]
pub(super) struct State {
    /// `code`, `agents` or `custom:<name>`.
    current: Option<String>,
    #[serde(default)]
    arranged: BTreeMap<String, Layout>,
}

/// The tool panels of a dumped dock area (`DockAreaState`).
fn capture(dump: &Value, name: &str) -> Layout {
    fn walk(node: &Value, side: &mut Side, outer: bool) {
        if let Some(stack) = node["info"].get("stack") {
            if outer {
                side.vertical = stack["axis"] == 1;
            }
            for (i, child) in node["children"].as_array().into_iter().flatten().enumerate() {
                let before = side.groups.len();
                walk(child, side, false);
                if outer && side.groups.len() > before {
                    side.sizes.push(stack["sizes"][i].as_f64().unwrap_or_default() as f32);
                }
            }
            return;
        }
        let leaves: Vec<Leaf> = node["children"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let panel = c["panel_name"].as_str().filter(|n| TOOLS.contains(n))?;
                let info = &c["info"]["panel"];
                let text = |k: &str| (panel == "plugin").then(|| info[k].as_str().map(str::to_string)).flatten();
                Some(Leaf { panel: panel.into(), plugin: text("plugin"), id: text("panel") })
            })
            .collect();
        if !leaves.is_empty() {
            side.groups.push(leaves);
        }
    }
    let side = |key: &str| {
        let dock = &dump[key];
        let mut side = Side::default();
        if dock["open"] != false {
            walk(&dock["panel"], &mut side, true);
        }
        if !side.groups.is_empty() {
            side.size = dock["size"].as_f64().map(|s| s as f32);
        }
        side
    };
    Layout { format: FORMAT, name: name.into(), left: side(SIDES[0].1), right: side(SIDES[1].1), bottom: side(SIDES[2].1) }
}

/// « Code » and « Agents » as they are before the user arranges them (`width`: the window's).
fn builtin(name: &str, width: f32) -> Layout {
    let side = |size: f32, panels: &[&str], sizes: Vec<f32>| Side { size: Some(size), vertical: false, sizes, groups: panels.iter().map(|p| vec![Leaf::new(p)]).collect() };
    let mut layout = Layout { format: FORMAT, name: name.into(), ..Default::default() };
    if name == AGENTS {
        // jet-01 Agents: sessions (300) | conversation | session settings (280), the editors keeping a strip.
        let conversation = (width - 580. - 160.).max(480.);
        layout.left = side(300., &["agentSessions"], Vec::new());
        layout.right = side(conversation + 280., &["agentConversation", "agentSettings"], vec![conversation, 280.]);
    } else {
        layout.left = side(254., &["explorer"], Vec::new());
    }
    layout
}

/// A layout read from a file someone else may have written.
fn parse(bytes: &[u8]) -> Option<Layout> {
    let mut layout: Layout = serde_json::from_slice(bytes).ok()?;
    layout.name = layout.name.trim().chars().take(60).collect();
    for side in [&mut layout.left, &mut layout.right, &mut layout.bottom] {
        side.size = side.size.filter(|s| s.is_finite()).map(|s| s.clamp(150., 4000.));
        side.groups.truncate(6);
        side.groups.iter_mut().for_each(|g| g.retain(|l| TOOLS.contains(&l.panel.as_str())));
    }
    (layout.format == FORMAT && !layout.name.is_empty()).then_some(layout)
}

fn custom_file(w: &Workbench) -> PathBuf {
    w.project.shell().store.data_dir().join("layouts.json")
}

fn custom(w: &Workbench) -> Vec<Layout> {
    std::fs::read(custom_file(w)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_custom(w: &Workbench, all: &[Layout]) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(all).map_err(|e| e.to_string())?;
    absinthe_core::persist::write_atomic_sync(&custom_file(w), &bytes).map_err(|e| e.to_string())
}

impl Workbench {
    fn layout_state(&self) -> State {
        self.project.shell().store.load_project(&self.project.root, STATE).unwrap_or_default()
    }

    fn save_layout_state(&self, state: &State) {
        // Only the next switch would be less faithful: nothing to tell.
        let _ = self.project.shell().store.save_project(&self.project.root, STATE, state);
    }

    fn current_of(&self, state: &State, cx: &App) -> String {
        state.current.clone().unwrap_or_else(|| if self.agents_sessions_open(cx) { AGENTS.into() } else { CODE.into() })
    }

    /// The name of the layout in use, as the title row shows it.
    pub(super) fn layout_name(&self, cx: &App) -> String {
        let current = self.current_of(&self.layout_state(), cx);
        match current.strip_prefix("custom:") {
            Some(name) => name.into(),
            None if current == AGENTS => "Agents".into(),
            None => "Code".into(),
        }
    }

    fn arrangement(&self, name: &str, cx: &App) -> Layout {
        capture(&serde_json::to_value(self.area.read(cx).dump(cx)).unwrap_or_default(), name)
    }

    /// Leaves the current layout (« Code » and « Agents » remember how they are left) for `target`. The current one
    /// chosen again goes back to what it is by default.
    pub(crate) fn switch_layout(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let mut state = self.layout_state();
        let current = self.current_of(&state, cx);
        let again = current == target;
        if !again && (current == CODE || current == AGENTS) {
            state.arranged.insert(current.clone(), self.arrangement(&current, cx));
        }
        let layout = match target.strip_prefix("custom:") {
            Some(name) => custom(self).into_iter().find(|l| l.name == name),
            None => Some(state.arranged.get(target).filter(|_| !again).cloned().unwrap_or_else(|| builtin(target, f32::from(window.viewport_size().width)))),
        };
        let Some(layout) = layout else { return };
        state.current = Some(target.into());
        self.save_layout_state(&state);
        self.apply_layout(&layout, window, cx);
    }

    /// « Réinitialiser la disposition »: the arrangements are forgotten too.
    pub(super) fn forget_layout_state(&self) {
        self.save_layout_state(&State { current: Some(CODE.into()), ..Default::default() });
    }

    fn apply_layout(&mut self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        for (at, _) in SIDES {
            let area = self.area.read(cx);
            let tools: Vec<_> = area.layout(at).into_iter().flat_map(|t| t.panels()).filter_map(|id| area.panel(id).cloned()).filter(|p| TOOLS.contains(&p.panel_name(cx))).collect();
            for view in tools {
                self.remove_view(&view, window, cx);
            }
        }
        for (at, side) in [(DockPlacement::Left, &layout.left), (DockPlacement::Right, &layout.right), (DockPlacement::Bottom, &layout.bottom)] {
            let mut previous = None;
            for (i, group) in side.groups.iter().enumerate() {
                let mut node = None;
                for leaf in group {
                    // A panel of a plugin that is not installed here is left out.
                    let Some(id) = self.open_tool(leaf, window, cx) else { continue };
                    if let Some(node) = node {
                        self.area.update(cx, |a, cx| a.move_panel(id, InsertTarget::Tabs { node, ix: None, activate: false }, window, cx));
                    } else if let Some(beside) = previous {
                        let placement = if side.vertical { Placement::Bottom } else { Placement::Right };
                        let size = side.sizes.get(i).filter(|s| **s >= 100.).map(|s| px(*s));
                        self.area.update(cx, |a, cx| a.move_panel(id, InsertTarget::Split { node: beside, placement, size }, window, cx));
                    } else if self.area.read(cx).layout(at).is_none_or(|t| t.find_panel_node(id).is_none())
                        && let Some(view) = self.area.read(cx).panel(id).cloned()
                    {
                        self.remove_view(&view, window, cx);
                        self.area.update(cx, |a, cx| a.add_panel_view(view, at, side.size.map(px), window, cx));
                    }
                    node = self.area.read(cx).layout(at).and_then(|t| t.find_panel_node(id));
                }
                previous = node.or(previous);
            }
            if let Some(size) = side.size {
                self.area.update(cx, |a, cx| a.set_dock_size(at, px(size), window, cx));
            }
        }
        drop_empty_docks(&self.area, window, cx);
        cx.notify();
    }

    /// Opens the panel `leaf` names, where it opens by default; its id.
    fn open_tool(&mut self, leaf: &Leaf, window: &mut Window, cx: &mut Context<Self>) -> Option<PanelId> {
        match leaf.panel.as_str() {
            "explorer" => self.show_explorer(window, cx),
            "search" => self.show_search(&super::ShowSearch, window, cx),
            "git" => self.show_git(window, cx),
            "dependencies" => self.show_deps(window, cx),
            "docker" => self.show_docker(window, cx),
            "history" => self.show_history(None, window, cx),
            "debug" => self.show_debug(window, cx),
            "debugConsole" => self.show_debug_console(window, cx),
            "problems" => self.show_problems(window, cx),
            "output" => self.show_output(None, window, cx),
            "cargo" => self.show_cargo(window, cx),
            "dbExplorer" => self.show_db(window, cx),
            "agentSessions" => self.show_agents(Pane::Sessions, window, cx),
            "agentConversation" => self.show_agents(Pane::Conversation, window, cx),
            "agentSettings" => self.show_agents(Pane::Settings, window, cx),
            "plugin" => self.show_plugin_panel(leaf.plugin.as_deref()?, leaf.id.as_deref()?, window, cx),
            _ => return None,
        }
        let area = self.area.read(cx);
        [DockPlacement::Left, DockPlacement::Right, DockPlacement::Bottom, DockPlacement::Center].into_iter().filter_map(|at| area.layout(at)).flat_map(|t| t.panels()).find(|id| {
            area.panel(*id).is_some_and(|p| {
                p.panel_name(cx) == leaf.panel
                    && p.view().downcast::<crate::plugins::PluginPanel>().ok().is_none_or(|p| {
                        let p = p.read(cx);
                        leaf.plugin.as_deref() == Some(p.plugin.as_str()) && leaf.id.as_deref() == Some(p.panel.as_str())
                    })
            })
        })
    }

    fn remove_view(&mut self, view: &Arc<dyn BasePanelView>, window: &mut Window, cx: &mut Context<Self>) {
        macro_rules! remove {
            ($($panel:ty),*) => {$(
                if let Ok(panel) = view.view().downcast::<$panel>() {
                    return self.area.update(cx, |a, cx| a.remove_panel(panel, window, cx));
                }
            )*};
        }
        remove!(
            crate::explorer::Explorer, crate::search_panel::SearchPanel, super::git_panel::GitPanel, super::deps_panel::DepsPanel, super::docker_panel::DockerPanel,
            super::history_panel::HistoryPanel, crate::debug::DebugPanel, crate::debug::DebugConsole, crate::problems::ProblemsPanel, crate::output::OutputPanel,
            super::cargo::CargoPanel, crate::db::DbExplorer, crate::agents::SessionsPanel, crate::agents::ConversationPanel, crate::agents::SettingsPanel,
            crate::plugins::PluginPanel
        );
    }

    /// The title row's « Disposition » menu.
    pub(super) fn layout_items(&self, this: &WeakEntity<Self>, cx: &App) -> Vec<Entry> {
        let current = self.current_of(&self.layout_state(), cx);
        let all = custom(self);
        let act = |f: Box<dyn Fn(&mut Self, &mut Window, &mut Context<Self>)>| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| drop(this.update(cx, |w, cx| f(w, window, cx)))
        };
        let switch = |label: &str, target: String| Entry::check(label.to_string(), current == target, act(Box::new(move |w, window, cx| w.switch_layout(&target, window, cx))));
        let mut items = vec![switch("Code", CODE.into()), switch("Agents", AGENTS.into())];
        items.extend(all.iter().map(|l| switch(&l.name, format!("custom:{}", l.name))));
        items.push(Entry::Separator);
        items.push(Entry::item(tr!("rs.app.layouts.save"), act(Box::new(|w, window, cx| w.save_custom_layout(window, cx)))).icon(IconName::Save));
        items.push(Entry::item(tr!("rs.app.layouts.import"), act(Box::new(|w, window, cx| w.import_layout(window, cx)))).icon(IconName::FilePlus));
        items.push(Entry::item(tr!("rs.app.layouts.export"), act(Box::new(|w, window, cx| w.export_layout(window, cx)))).icon(IconName::SquareArrowOutUpRight));
        if !all.is_empty() {
            let remove = all
                .iter()
                .map(|l| {
                    let name = l.name.clone();
                    Entry::item(l.name.clone(), act(Box::new(move |w, window, cx| w.delete_layout(name.clone(), window, cx)))).danger()
                })
                .collect();
            items.push(Entry::submenu(tr!("rs.app.layouts.delete"), Some(IconName::X), remove));
        }
        items
    }

    /// Keeps `layout` among the user's own (one of the same name is replaced) and makes it the current one.
    fn keep_layout(&mut self, layout: Layout, window: &mut Window, cx: &mut Context<Self>) {
        let target = format!("custom:{}", layout.name);
        let mut all = custom(self);
        all.retain(|l| l.name != layout.name);
        all.push(layout);
        if let Err(e) = write_custom(self, &all) {
            return dialog::fail(e, window, cx);
        }
        self.switch_layout(&target, window, cx);
    }

    fn save_custom_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let initial = self.current_of(&self.layout_state(), cx).strip_prefix("custom:").unwrap_or_default().to_string();
        let p = Prompt { title: tr!("rs.app.layouts.save_title").into(), body: Some(tr!("rs.app.layouts.save_body").into()), label: Some(tr!("rs.app.layouts.name").into()), initial, confirm_label: tr!("rs.app.layouts.keep").into(), ..Default::default() };
        let asked = dialog::prompt(p, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(name)) = asked.await else { return };
            let name: String = name.trim().chars().take(60).collect();
            if name.is_empty() {
                return;
            }
            this.update_in(cx, |w, window, cx| {
                let layout = w.arrangement(&name, cx);
                w.keep_layout(layout, window, cx);
            })
            .ok();
        })
        .detach();
    }

    fn import_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(mut paths))) = asked.await else { return };
            let Some(path) = paths.pop() else { return };
            let read = std::fs::read(&path).ok().and_then(|b| parse(&b));
            this.update_in(cx, |w, window, cx| {
                let Some(mut layout) = read else { return dialog::fail(tr!("rs.app.layouts.invalid"), window, cx) };
                // A file of someone else's never replaces one of the user's.
                let names: Vec<String> = custom(w).into_iter().map(|l| l.name).collect();
                let base = layout.name.clone();
                let mut n = 2;
                while names.contains(&layout.name) {
                    layout.name = format!("{base} {n}");
                    n += 1;
                }
                w.keep_layout(layout, window, cx);
            })
            .ok();
        })
        .detach();
    }

    /// The arrangement on screen, as a file to share.
    fn export_layout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let layout = self.arrangement(&self.layout_name(cx), cx);
        let file: String = layout.name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        let asked = cx.prompt_for_new_path(&self.project.root, Some(&format!("{file}.layout.json")));
        cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(path))) = asked.await else { return };
            let written = serde_json::to_vec_pretty(&layout).map_err(|e| e.to_string()).and_then(|b| std::fs::write(&path, b).map_err(|e| e.to_string()));
            if let Err(e) = written {
                cx.update(|window, cx| dialog::fail(e, window, cx)).ok();
            }
        })
        .detach();
    }

    fn delete_layout(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let asked = dialog::confirm(Confirm { title: tr!("rs.app.layouts.delete_title", name = name.as_str()), confirm_label: tr!("rs.app.layouts.delete_confirm").into(), ..Default::default() }, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if asked.await != Ok(Answer::Yes) {
                return;
            }
            this.update_in(cx, |w, window, cx| {
                let mut all = custom(w);
                all.retain(|l| l.name != name);
                if let Err(e) = write_custom(w, &all) {
                    return dialog::fail(e, window, cx);
                }
                let mut state = w.layout_state();
                if state.current.as_deref() == Some(format!("custom:{name}").as_str()) {
                    state.current = Some(CODE.into());
                    w.save_layout_state(&state);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_layout_holds_the_tool_panels_and_not_the_users_work() {
        let tabs = |names: &[&str]| json!({ "panel_name": "TabPanel", "info": { "tabs": { "active_index": 0 } }, "children": names.iter().map(|n| json!({ "panel_name": n, "children": [], "info": { "panel": { "plugin": "p", "panel": "q" } } })).collect::<Vec<_>>() });
        let dump = json!({
            "left_dock": { "panel": tabs(&["explorer", "plugin"]), "size": 254.0, "open": true },
            "right_dock": { "panel": { "panel_name": "StackPanel", "info": { "stack": { "sizes": [500.0, 280.0], "axis": 0 } }, "children": [tabs(&["agentConversation"]), tabs(&["agentSettings"])] }, "size": 780.0, "open": true },
            "bottom_dock": { "panel": tabs(&["terminal"]), "size": 246.0, "open": true },
        });
        let l = super::capture(&dump, "x");
        assert_eq!(l.left.groups[0].iter().map(|l| (l.panel.as_str(), l.id.as_deref())).collect::<Vec<_>>(), [("explorer", None), ("plugin", Some("q"))]);
        assert_eq!((l.right.groups.len(), &l.right.sizes, l.right.vertical), (2, &vec![500., 280.], false));
        assert_eq!(l.bottom, Default::default(), "a terminal is not part of a layout");
        assert_eq!(super::parse(&serde_json::to_vec(&l).unwrap()), Some(l));
    }

    #[test]
    fn a_shared_file_is_checked() {
        assert_eq!(super::parse(br#"{"absintheLayout":2,"name":"x"}"#), None);
        assert_eq!(super::parse(br#"{"absintheLayout":1,"name":" "}"#), None);
        let l = super::parse(br#"{"absintheLayout":1,"name":"x","left":{"size":1,"groups":[[{"panel":"terminal"},{"panel":"git"}]]}}"#).unwrap();
        assert_eq!((l.left.size, l.left.groups[0].len()), (Some(150.), 1));
    }
}
