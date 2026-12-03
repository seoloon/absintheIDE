//! Which panel lives in which window. The core owns this; windows only display it.
use serde::{Deserialize, Serialize};

use crate::ids::{DocId, PanelId, TermId, WindowId};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PanelKind {
    Editor { doc: DocId, path: String },
    Terminal { term_id: TermId },
    Files,
    Welcome,
    Settings,
    /// Rendered view of a Markdown document (follows its edits live).
    MarkdownPreview { doc: DocId, path: String },
    /// Diagnostics of the project's files (« Problèmes »).
    Problems,
    /// Language servers' logs (« Sortie »).
    Output,
    /// Cargo's build, check and clippy runs (« Cargo »).
    Cargo,
    /// The pages of the project's Next.js apps (« Routes »).
    Routes,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PanelInfo {
    pub id: PanelId,
    pub title: String,
    pub kind: PanelKind,
}

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum DropPosition {
    Left,
    Right,
    Top,
    Bottom,
    Center,
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DropTarget {
    pub group_id: Option<String>,
    pub position: DropPosition,
}

#[derive(Debug)]
pub struct Moved {
    pub from: WindowId,
    pub source_now_empty: bool,
}

#[derive(Default)]
pub struct Registry {
    panels: std::collections::HashMap<PanelId, (PanelInfo, WindowId)>,
    drag: Option<PanelId>,
}

impl Registry {
    pub fn add(&mut self, info: PanelInfo, window: &WindowId) {
        self.panels.insert(info.id.clone(), (info, window.clone()));
    }

    pub fn remove(&mut self, id: &PanelId) -> Option<PanelInfo> {
        self.panels.remove(id).map(|(info, _)| info)
    }

    pub fn window_of(&self, id: &PanelId) -> Option<&WindowId> {
        self.panels.get(id).map(|(_, w)| w)
    }

    pub fn info(&self, id: &PanelId) -> Option<&PanelInfo> {
        self.panels.get(id).map(|(info, _)| info)
    }

    pub fn panels(&self) -> impl Iterator<Item = (&PanelInfo, &WindowId)> {
        self.panels.values().map(|(i, w)| (i, w))
    }

    /// Sorted by id for a stable order.
    pub fn panels_in(&self, window: &WindowId) -> Vec<PanelInfo> {
        let mut v: Vec<PanelInfo> = self.panels.values().filter(|(_, w)| w == window).map(|(i, _)| i.clone()).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    pub fn move_to(&mut self, id: &PanelId, to: &WindowId) -> Result<Moved, String> {
        let (_, w) = self.panels.get_mut(id).ok_or_else(|| format!("panneau {id} inconnu"))?;
        let from = std::mem::replace(w, to.clone());
        let source_now_empty = from != *to && !self.panels.values().any(|(_, w)| *w == from);
        Ok(Moved { from, source_now_empty })
    }

    /// Moves every panel of `window` into `fallback`; returns the moved panels.
    pub fn close_window(&mut self, window: &WindowId, fallback: &WindowId) -> Vec<PanelInfo> {
        let mut moved = Vec::new();
        for (info, w) in self.panels.values_mut() {
            if w == window {
                *w = fallback.clone();
                moved.push(info.clone());
            }
        }
        moved
    }

    pub fn begin_drag(&mut self, id: &PanelId) {
        self.drag = Some(id.clone());
    }

    pub fn end_drag(&mut self) -> Option<PanelId> {
        self.drag.take()
    }

    pub fn drag(&self) -> Option<&PanelId> {
        self.drag.as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn term(id: &str, t: u32) -> PanelInfo {
        PanelInfo { id: id.into(), title: "t".into(), kind: PanelKind::Terminal { term_id: TermId(t) } }
    }
    fn w(s: &str) -> WindowId {
        s.into()
    }

    #[test]
    fn move_changes_window() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("main"));
        r.add(term("p2", 2), &w("main"));
        let m = r.move_to(&"p1".into(), &w("w1")).unwrap();
        assert_eq!(m.from, w("main"));
        assert!(!m.source_now_empty);
        assert_eq!(r.window_of(&"p1".into()), Some(&w("w1")));
    }

    #[test]
    fn move_last_panel_reports_empty_source() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("w1"));
        assert!(r.move_to(&"p1".into(), &w("main")).unwrap().source_now_empty);
    }

    #[test]
    fn move_unknown_panel_errors() {
        assert!(Registry::default().move_to(&"nope".into(), &w("main")).is_err());
    }

    #[test]
    fn drag_cancel_leaves_panel_in_place() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("main"));
        r.begin_drag(&"p1".into());
        assert_eq!(r.end_drag(), Some("p1".into()));
        assert_eq!(r.end_drag(), None);
        assert_eq!(r.window_of(&"p1".into()), Some(&w("main")));
    }

    #[test]
    fn close_window_moves_panels_to_fallback() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("w1"));
        r.add(term("p2", 2), &w("main"));
        let moved = r.close_window(&w("w1"), &w("main"));
        assert_eq!(moved.len(), 1);
        assert_eq!(r.panels_in(&w("main")).len(), 2);
    }

    #[test]
    fn remove_forgets_panel() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("main"));
        assert_eq!(r.remove(&"p1".into()).map(|p| p.id), Some("p1".into()));
        assert_eq!(r.window_of(&"p1".into()), None);
    }

    #[test]
    fn panel_kind_serializes_camel_case() {
        assert_eq!(serde_json::to_value(PanelKind::Terminal { term_id: TermId(3) }).unwrap(), json!({"type": "terminal", "termId": 3}));
        assert_eq!(
            serde_json::to_value(DropTarget { group_id: None, position: DropPosition::Center }).unwrap(),
            json!({"groupId": null, "position": "center"})
        );
    }
}
