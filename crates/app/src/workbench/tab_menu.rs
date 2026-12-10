//! The right click on a tab (`Tab.tsx`): send it to a window, the file's comparisons, history and path, then close it,
//! the others, those on its right, or all.
use std::rc::Rc;

use absinthe_i18n::tr;
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{TabGroupContext, TabMenu};
use gpui_kit::*;

use crate::editor::EditorPanel;
use crate::ui::menu::{self, Entry};

pub fn install(cx: &mut App) {
    cx.set_global(TabMenu(Rc::new(|group, ix, at, window, cx| menu::show(items(group, ix, window, cx), at, false, window, cx))));
}

fn items(group: &TabGroupContext, ix: usize, window: &Window, cx: &App) -> Vec<Entry> {
    let ids: Vec<_> = group.panels().iter().map(|p| p.panel_id(cx)).collect();
    let Some(panel) = group.panels().get(ix) else { return Vec::new() };
    let id = ids[ix];
    let path = panel.view().downcast::<EditorPanel>().ok().map(|e| e.read(cx).path().to_path_buf());
    let wb = super::of_window(window, cx);
    let send = |to: Option<AnyWindowHandle>| {
        let (wb, group) = (wb.clone(), group.clone());
        move |window: &mut Window, cx: &mut App| drop(wb.update(cx, |w, cx| w.send_to_window(&group, id, to, window, cx)))
    };
    let mut items = vec![Entry::label(tr!("tab.send_to_window"))];
    for (handle, n) in super::detach::other_windows(window, cx) {
        items.push(Entry::item(tr!("rs.app.windows.window_n", n = n), send(Some(handle))).icon(IconName::AppWindow));
    }
    items.push(Entry::item(tr!("tab.new_window"), send(None)).icon(IconName::SquareArrowOutUpRight));
    if let Some(path) = path.clone() {
        items.push(Entry::Separator);
        items.push(super::compare_menu(path.clone(), window, cx));
        items.push(super::history_entry(path.clone(), window, cx));
        let text = path.display().to_string();
        items.push(Entry::item(tr!("tab.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone()))).icon(IconName::Copy));
        items.push(Entry::item(tr!("tab.reveal_in_the_ide_explorer"), |window, cx| window.dispatch_action(Box::new(super::ShowExplorer), cx)).icon(IconName::ListTree));
    }
    items.push(Entry::Separator);
    let close = |which: Vec<_>| {
        let group = group.clone();
        move |window: &mut Window, cx: &mut App| gpui_kit::component::dock::close_tabs(&group, which.clone(), window, cx)
    };
    let others: Vec<_> = ids.iter().copied().filter(|i| *i != id).collect();
    let right: Vec<_> = ids[ix + 1..].to_vec();
    items.push(Entry::item(tr!("tab.close"), close(vec![id])).icon(IconName::X).shortcut(crate::keymap::label("closeTab")));
    items.push(Entry::item(tr!("tab.close_others"), close(others)).icon(IconName::CopyX).disabled(ids.len() < 2));
    items.push(Entry::item(tr!("tab.close_tabs_to_the_right"), close(right.clone())).icon(IconName::ArrowRightToLine).disabled(right.is_empty()));
    items.push(Entry::item(tr!("tab.close_all"), close(ids.clone())).icon(IconName::SquareX));
    if let Some(path) = &path {
        items.extend(super::plugin_menu("editor-tab", path, false, None, window, cx));
    }
    items
}
