//! The right side of every tab bar. Bottom panels: new terminal, detach, maximize. Others: split,
//! detach, and « ⋯ » (the editor's commands, split down, close the other tabs or all of them).
use std::rc::Rc;

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{GroupActions, TabGroupContext};
use gpui_kit::component::{h_flex, ActiveTheme as _, Placement};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::ui::menu::{self, Entry};
use crate::ui::{icon, Side, Tipped as _};

/// The panels of the bottom group.
const BOTTOM: [&str; 5] = ["terminal", "problems", "cargo", "output", "debugConsole"];

pub fn install(cx: &mut App) {
    cx.set_global(GroupActions(Rc::new(|group, window, cx| actions(group, window, cx).into_any_element())));
}

/// Each window's group whose tab has the focus, as last drawn: what the palette's tab commands act on.
#[derive(Default)]
pub struct Focused(pub std::collections::HashMap<AnyWindowHandle, TabGroupContext>);

impl Global for Focused {}

/// Each window's active group's active tab: set when a group is focused or a tab becomes active in it. The
/// status bar shows the editor's status only while it is this tab (`onDidActiveChange`).
#[derive(Default)]
pub struct LastEditor(pub std::collections::HashMap<AnyWindowHandle, std::sync::Arc<dyn gpui_kit::component::dock::BasePanelView>>);

impl Global for LastEditor {}

/// Each window's last active *editor*: unlike `LastEditor`, a plugin panel or a terminal does not replace it.
#[derive(Default)]
pub struct LastFile(pub std::collections::HashMap<AnyWindowHandle, WeakEntity<crate::editor::EditorPanel>>);

impl Global for LastFile {}

/// Each group's active tab as last drawn, to see an editor become active (its status replaces the shown one).
#[derive(Default)]
struct Shown(std::collections::HashMap<(AnyWindowHandle, gpui_kit::component::dock::NodeId), gpui_kit::component::dock::PanelId>);

impl Global for Shown {}

pub fn focused(window: &Window, cx: &App) -> Option<TabGroupContext> {
    cx.try_global::<Focused>()?.0.get(&window.window_handle()).cloned()
}

/// An `IconButton size="sm"`: 16 px, its icon 14 px, ghost; dimmed and inert when disabled.
fn button(id: &'static str, name: IconName, label: String, shortcut: Option<String>, disabled: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (hover, fg) = (theme.list_hover, theme.foreground);
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .size_4()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .text_color(theme.muted_foreground)
        .when(disabled, |s| s.opacity(0.5))
        .when(!disabled, |s| s.hover(move |s| s.bg(hover).text_color(fg)))
        .tip(Side::Top, label, shortcut)
        .child(icon(name, 14.))
}

fn actions(group: &TabGroupContext, window: &mut Window, cx: &mut App) -> Div {
    let row = h_flex().h_full().items_center().gap(px(2.)).pr(px(6.));
    let Some(active) = group.active_panel().cloned() else { return row };
    if active.focus_handle(cx).contains_focused(window, cx) {
        cx.default_global::<Focused>().0.insert(window.window_handle(), group.clone());
    }
    // The active group: the one focused, or where a tab was just opened or selected (a new group's first tab
    // counts as one).
    let key = (window.window_handle(), group.node());
    let id = active.panel_id(cx);
    let before = cx.default_global::<Shown>().0.insert(key, id);
    // shortcut: a restored layout's groups are all new: the last drawn is taken as the active one; keep the saved active group if it matters.
    let became = before != Some(id);
    if became || active.focus_handle(cx).contains_focused(window, cx) {
        if let Ok(editor) = active.view().downcast::<crate::editor::EditorPanel>() {
            cx.default_global::<LastFile>().0.insert(window.window_handle(), editor.downgrade());
        }
        let old = cx.default_global::<LastEditor>().0.insert(window.window_handle(), active.clone());
        // The status bar was drawn before the groups: drawn again with the new tab.
        if old.is_none_or(|o| o.panel_id(cx) != id) {
            window.refresh();
        }
    }
    let panels: Vec<_> = group.panels().iter().map(|p| (p.panel_id(cx), p.panel_name(cx))).collect();
    let active_id = active.panel_id(cx);
    let name = active.panel_name(cx);
    let zoomed = group.is_zoomed();
    let detach = {
        let (wb, g) = (super::of_window(window, cx), group.clone());
        button("detach", IconName::SquareArrowOutUpRight, tr!("groupActions.detach_to_a_new_window").into(), None, false, cx)
            .on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.send_to_window(&g, active_id, None, window, cx))))
    };

    if panels.iter().any(|(_, n)| BOTTOM.contains(n)) {
        let (label, chevron) = if zoomed { (tr!("groupActions.restore_panel"), IconName::ChevronDown) } else { (tr!("groupActions.maximize_panel"), IconName::ChevronUp) };
        let g = group.clone();
        return row
            .child(
                button("new-terminal", IconName::Plus, tr!("groupActions.new_terminal").into(), Some(crate::keymap::label("newTerminal")), false, cx)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(super::NewTerminal), cx)),
            )
            // Another shell than the settings': PowerShell, Git Bash… (a remote project has its host's only).
            .child({
                let wb = super::of_window(window, cx);
                let trigger = button("new-terminal-shell", IconName::ChevronDown, tr!("groupActions.new_terminal").into(), None, false, cx);
                menu::dropdown(trigger, true, move |_, _| {
                    absinthe_core::terminal::launch::shells()
                        .into_iter()
                        .map(|shell| {
                            let wb = wb.clone();
                            Entry::item(shell.label, move |window, cx| {
                                drop(wb.update(cx, |w, cx| {
                                    let root = w.project.root.clone();
                                    w.terminal_with(&root, Some(std::path::Path::new(&shell.path)), window, cx);
                                }))
                            })
                            .icon(IconName::SquareTerminal)
                        })
                        .collect()
                })
            })
            .child(detach)
            .child(button("maximize", chevron, label.into(), None, false, cx).on_click(move |_, window, cx| g.toggle_zoom(window, cx)));
    }

    let editor = name == "editor";
    let can_split = editor || panels.len() > 1;
    let node = group.node();
    // shortcut: splitting moves the editor's tab (as it does for other panels) instead of showing the document twice, until
    // the editor shares its buffer between views.
    let split = move |placement: Placement| {
        move |window: &mut Window, cx: &mut App| {
            if let Some(area) = super::area_of(window, cx) {
                area.update(cx, |a, cx| super::split_tab(a, node, active_id, placement, window, cx));
            }
        }
    };
    let g = group.clone();
    let focus = active.focus_handle(cx);
    let file = active.view().downcast::<crate::editor::EditorPanel>().ok().map(|e| (e.read(cx).path().to_path_buf(), e.read(cx).has_servers()));
    let path = file.as_ref().map(|f| f.0.clone()).unwrap_or_default();
    let (rust, slint, slint_ready) = (
        editor && (path.extension().is_some_and(|e| e == "rs") || path.file_name().is_some_and(|n| n == "Cargo.toml")),
        editor && crate::editor::is_slint(&path),
        file.as_ref().is_some_and(|f| f.1),
    );
    let wb = super::of_window(window, cx);
    let restricted = wb.upgrade().is_some_and(|w| w.read(cx).restricted);
    let slint_preview = {
        let f = focus.clone();
        move |window: &mut Window, cx: &mut App| {
            window.focus(&f, cx);
            f.dispatch_action(&crate::editor::SlintPreview, window, cx);
        }
    };
    let more_slint = slint_preview.clone();
    let more_wb = wb.clone();
    let more = move |window: &mut Window, cx: &mut App| {
        let mut items = Vec::new();
        if editor {
            let f = focus.clone();
            items.push(Entry::item(tr!("keymap.save"), move |window, cx| f.dispatch_action(&crate::editor::Save, window, cx)).icon(IconName::Save).shortcut(crate::keymap::label("save")));
            let f = focus.clone();
            items.push(Entry::item(tr!("keymap.find_replace_in_file"), move |window, cx| f.dispatch_action(&gpui_kit::component::input::Search, window, cx)).icon(IconName::Search).shortcut(crate::keymap::label("find")));
            items.push(Entry::Separator);
            use gpui_kit::component::input::{GoToDefinition, ToggleCodeActions};
            let run = |action: Box<dyn Action>| {
                let f = focus.clone();
                move |window: &mut Window, cx: &mut App| {
                    window.focus(&f, cx);
                    f.dispatch_action(action.boxed_clone().as_ref(), window, cx);
                }
            };
            items.push(Entry::item(tr!("keymap.show_fixes"), run(Box::new(ToggleCodeActions))).icon(IconName::Wand).shortcut(crate::keymap::label("quickFix")));
            items.push(Entry::item(tr!("keymap.rename_symbol"), run(Box::new(crate::editor::RenameSymbol))).icon(IconName::Pencil).shortcut(crate::keymap::label("rename")));
            items.push(Entry::item(tr!("keymap.go_to_definition"), run(Box::new(GoToDefinition))).icon(IconName::Crosshair).shortcut(crate::keymap::label("definition")));
            items.push(Entry::item(tr!("keymap.find_references"), run(Box::new(crate::editor::FindReferences))).icon(IconName::Link).shortcut(crate::keymap::label("references")));
            items.push(Entry::item(tr!("keymap.format_document"), run(Box::new(crate::editor::FormatDocument))).icon(IconName::TextAlignStart).shortcut(crate::keymap::label("format")));
            items.push(Entry::Separator);
            // The project's Cargo build (its panel shows the output); also on « Cargo »'s own bar.
            if rust {
                let (wb, title) = (more_wb.clone(), crate::keymap::title("cargoBuild"));
                let label = if restricted { tr!("projectStore.restricted_label", label = title) } else { title };
                items.push(Entry::item(label, move |window, cx| drop(wb.update(cx, |w, cx| w.run_cargo("build", window, cx)))).icon(IconName::Hammer).shortcut(crate::keymap::label("cargoBuild")).disabled(restricted));
                items.push(Entry::Separator);
            }
            if slint {
                items.extend(crate::editor::slint_entries(slint_ready, restricted, more_slint.clone(), window, cx));
                items.push(Entry::Separator);
            }
        }
        items.push(Entry::item(tr!("groupActions.split_down"), split(Placement::Bottom)).icon(IconName::Rows2).disabled(!can_split));
        items.push(Entry::Separator);
        let others: Vec<_> = panels.iter().map(|(id, _)| *id).filter(|id| *id != active_id).collect();
        let all: Vec<_> = panels.iter().map(|(id, _)| *id).collect();
        let (g1, g2) = (g.clone(), g.clone());
        items.push(
            Entry::item(tr!("groupActions.close_other_tabs"), move |window, cx| others.iter().for_each(|id| g1.close(*id, window, cx)))
                .icon(IconName::CopyX)
                .disabled(panels.len() < 2),
        );
        items.push(Entry::item(tr!("groupActions.close_all_tabs"), move |window, cx| all.iter().for_each(|id| g2.close(*id, window, cx))).icon(IconName::SquareX));
        items
    };
    let md = editor && super::preview::is_previewable(&path);
    row
        .when(md, |r| {
            let (wb, path) = (wb.clone(), path.clone());
            r.child(button("preview", IconName::Eye, tr!("groupActions.open_preview").into(), Some(crate::keymap::label("preview")), false, cx).on_click(move |_, window, cx| drop(wb.update(cx, |w, cx| w.open_preview(path.clone(), window, cx)))))
        })
        .when(slint, |r| {
            r.child(button("slint-preview", IconName::Eye, tr!("groupActions.slint_preview").into(), Some(crate::keymap::label("preview")), !slint_ready, cx).when(slint_ready, |b| b.on_click(move |_, window, cx| slint_preview(window, cx))))
        })
        .child(button("split", IconName::Columns2, tr!("groupActions.split_right").into(), None, !can_split, cx).when(can_split, |b| {
            let right = split(Placement::Right);
            b.on_click(move |_, window, cx| right(window, cx))
        }))
        .child(detach)
        .child(menu::dropdown(button("more", IconName::Ellipsis, tr!("groupActions.more_actions").into(), None, false, cx), true, more))
}
