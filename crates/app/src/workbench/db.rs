//! The databases in the window: « Bases de données » (left column, 256 px as `SIDE`), the SQL consoles (centre), the
//! activity bar's button and the palette's `db.*`.
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::dock::{register_panel, DockPlacement, PanelId, PanelInfo};
use gpui_kit::*;

use super::{add, handle, Restoring, Workbench};
use crate::db::{DbExplorer, DbView, SqlConsole};

type Slot = Rc<RefCell<Option<(PanelId, WeakEntity<DbExplorer>)>>>;

/// A window's explorer, once there is one (a restored one included).
#[derive(Default)]
struct Slots(HashMap<AnyWindowHandle, Slot>);

impl Global for Slots {}

fn slot(window: &Window, cx: &mut App) -> Slot {
    cx.default_global::<Slots>().0.entry(window.window_handle()).or_default().clone()
}

pub(super) fn register(cx: &mut App) {
    register_panel(cx, "dbExplorer", |_, window, cx| {
        let view = DbView::of(&cx.global::<Restoring>().project.clone(), cx);
        let panel = cx.new(|cx| DbExplorer::new(view, cx));
        *slot(window, cx).borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
    register_panel(cx, "sqlConsole", |ctx, window, cx| {
        let view = DbView::of(&cx.global::<Restoring>().project.clone(), cx);
        let id = match ctx.info() {
            PanelInfo::Panel(v) => v.get("console").and_then(|c| c.as_str()).unwrap_or_default().to_string(),
            _ => String::new(),
        };
        handle(cx.new(|cx| SqlConsole::new(id, view, window, cx)))
    });
}

impl Workbench {
    fn db_explorer(&self, window: &Window, cx: &mut App) -> Option<(PanelId, WeakEntity<DbExplorer>)> {
        let s = slot(window, cx);
        let shown = s.borrow().clone();
        shown.filter(|(id, _)| self.area.read(cx).panel(*id).is_some())
    }

    pub(super) fn show_db(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, _)) = self.db_explorer(window, cx) {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let view = DbView::of(&self.project, cx);
        let panel = cx.new(|cx| DbExplorer::new(view, cx));
        *slot(window, cx).borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Left, Some(px(256.)), window, cx);
    }

    /// The activity bar's « Bases de données » and `Ctrl+Maj+D`: shown or closed.
    pub(super) fn toggle_db(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.db_explorer(window, cx) {
            Some((_, e)) if e.upgrade().is_some_and(|e| e.read(cx).shown) => self.close_panel(e, window, cx),
            _ => self.show_db(window, cx),
        }
    }

    pub(super) fn db_shown(&self, window: &Window, cx: &mut App) -> bool {
        self.db_explorer(window, cx).and_then(|(_, e)| e.upgrade()).is_some_and(|e| e.read(cx).shown)
    }

    /// A console made by `db_console_new`, in the centre.
    pub(crate) fn open_sql_console(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = DbView::of(&self.project, cx);
        let panel = cx.new(|cx| SqlConsole::new(id, view, window, cx));
        add(&self.area, panel, DockPlacement::Center, None, window, cx);
    }

    /// The palette's `db.*` commands.
    pub(super) fn run_db(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "toggle" => self.toggle_db(window, cx),
            "console" => {
                self.show_db(window, cx);
                crate::db::open_console(&self.project, None, None, window, cx);
            }
            _ => {}
        }
    }
}
