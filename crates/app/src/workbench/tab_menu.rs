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
    cx.set_global(TabMenu(Rc::new(|group, ix, at, window, cx| menu::show(items(group, ix, cx), at, false, window, cx))));
}

fn items(group: &TabGroupContext, ix: usize, cx: &App) -> Vec<Entry> {
    let ids: Vec<_> = group.panels().iter().map(|p| p.panel_id(cx)).collect();
    let Some(panel) = group.panels().get(ix) else { return Vec::new() };
    let id = ids[ix];
    let path = panel.view().downcast::<EditorPanel>().ok().map(|e| e.read(cx).path().to_path_buf());
    // shortcut: the Tauri app lists the project's other windows here and moves the tab between them; GPUI windows don't
    // share panels yet (step 3).
    let mut items = vec![Entry::label(tr!("tab.send_to_window")), Entry::item(tr!("tab.new_window"), |_, _| {}).icon(IconName::SquareArrowOutUpRight)];
    if let Some(path) = path {
        items.push(Entry::Separator);
        // shortcut: the comparisons and the history open Git's diff and history panels, ported at step 3.
        items.push(Entry::submenu(
            tr!("compare.compare_with"),
            Some(IconName::GitCompareArrows),
            vec![
                Entry::item("HEAD", |_, _| {}).icon(IconName::GitCommitHorizontal),
                Entry::item(tr!("compare.a_branch_or_a_commit"), |_, _| {}).icon(IconName::GitBranch),
                Entry::Separator,
                Entry::item(tr!("compare.a_file"), |_, _| {}).icon(IconName::FileText),
                Entry::item(tr!("compare.the_clipboard"), |_, _| {}).icon(IconName::Clipboard),
            ],
        ));
        items.push(Entry::item(tr!("compare.file_history"), |_, _| {}).svg("brand/history.svg"));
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
    items
}
