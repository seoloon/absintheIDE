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
    /// The debugging session's call stack and variables (« Débogage »).
    Debug,
    /// The debugging sessions' output and expressions (« Console de débogage »).
    DebugConsole,
    /// The project's Git changes, branches, stashes and worktrees (« Git »).
    Git,
}

impl PanelKind {
    /// Shown at most once per window (the activity bar and the menus focus the existing one).
    pub fn one_per_window(&self) -> bool {
        // No `_` arm: a new kind must choose.
        match self {
            PanelKind::Editor { .. } | PanelKind::Terminal { .. } | PanelKind::MarkdownPreview { .. } => false,
            PanelKind::Files
            | PanelKind::Welcome
            | PanelKind::Settings
            | PanelKind::Problems
            | PanelKind::Output
            | PanelKind::Cargo
            | PanelKind::Routes
            | PanelKind::Debug
            | PanelKind::DebugConsole
            | PanelKind::Git => true,
        }
    }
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
    /// The target already had a panel of this one-per-window kind (its id): the moved one was closed instead.
    pub kept: Option<PanelId>,
}

#[derive(Default)]
pub struct Registry {
    panels: std::collections::HashMap<PanelId, (PanelInfo, WindowId)>,
    drag: Option<PanelId>,
}

impl Registry {
    /// Returns the panel the window shows: `info`, or the one of its kind already there (one per window).
    pub fn add(&mut self, info: PanelInfo, window: &WindowId) -> PanelInfo {
        if let Some(existing) = self.single_in(window, &info.kind) {
            return existing.clone();
        }
        self.panels.insert(info.id.clone(), (info.clone(), window.clone()));
        info
    }

    /// The panel of `kind` already in `window`, for a one-per-window kind.
    fn single_in(&self, window: &WindowId, kind: &PanelKind) -> Option<&PanelInfo> {
        if !kind.one_per_window() {
            return None;
        }
        self.panels.values().find(|(i, w)| w == window && i.kind == *kind).map(|(i, _)| i)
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
        let (info, from) = self.panels.get(id).cloned().ok_or_else(|| format!("panneau {id} inconnu"))?;
        let kept = if from == *to { None } else { self.single_in(to, &info.kind).map(|p| p.id.clone()) };
        if kept.is_some() {
            self.panels.remove(id);
        } else if let Some((_, w)) = self.panels.get_mut(id) {
            *w = to.clone();
        }
        let source_now_empty = from != *to && !self.panels.values().any(|(_, w)| *w == from);
        Ok(Moved { from, source_now_empty, kept })
    }

    /// Moves every panel of `window` into `fallback`; returns the moved panels. A one-per-window panel that
    /// `fallback` already has is closed instead (these kinds hold no resources).
    pub fn close_window(&mut self, window: &WindowId, fallback: &WindowId) -> Vec<PanelInfo> {
        let mut ids: Vec<PanelId> = self.panels.iter().filter(|(_, (_, w))| w == window).map(|(id, _)| id.clone()).collect();
        ids.sort();
        let mut moved = Vec::new();
        for id in ids {
            if self.move_to(&id, fallback).is_ok_and(|m| m.kept.is_none()) {
                moved.extend(self.info(&id).cloned());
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

    fn side(id: &str, kind: PanelKind) -> PanelInfo {
        PanelInfo { id: id.into(), title: "s".into(), kind }
    }
    fn kinds(r: &Registry, window: &str) -> Vec<String> {
        r.panels_in(&w(window)).into_iter().map(|p| format!("{}:{:?}", p.id, p.kind)).collect()
    }

    #[test]
    fn closing_a_window_keeps_one_explorer_per_window() {
        // A second window with its own explorer and welcome is closed: they must not pile up next to the main ones.
        let mut r = Registry::default();
        r.add(side("p1", PanelKind::Files), &w("main"));
        r.add(side("p2", PanelKind::Welcome), &w("main"));
        r.add(side("p3", PanelKind::Welcome), &w("w1"));
        r.add(side("p4", PanelKind::Files), &w("w1"));
        r.add(term("p5", 1), &w("w1"));
        let moved = r.close_window(&w("w1"), &w("main"));
        assert_eq!(moved.into_iter().map(|p| p.id).collect::<Vec<_>>(), vec!["p5".into()]);
        assert_eq!(kinds(&r, "main"), ["p1:Files", "p2:Welcome", "p5:Terminal { term_id: TermId(1) }"]);
        assert_eq!(r.info(&"p4".into()), None);
    }

    #[test]
    fn closing_a_window_with_a_duplicate_moves_only_one() {
        let mut r = Registry::default();
        r.add(term("p1", 1), &w("main"));
        r.add(side("p2", PanelKind::Files), &w("w1"));
        r.add(side("p3", PanelKind::Files), &w("w1"));
        r.close_window(&w("w1"), &w("main"));
        assert_eq!(kinds(&r, "main"), ["p1:Terminal { term_id: TermId(1) }", "p2:Files"]);
    }

    #[test]
    fn adding_a_second_explorer_gives_back_the_first() {
        // Restoring a layout saved with two explorers, or the activity bar clicked twice: still one.
        let mut r = Registry::default();
        assert_eq!(r.add(side("p1", PanelKind::Files), &w("main")).id, "p1".into());
        assert_eq!(r.add(side("p2", PanelKind::Files), &w("main")).id, "p1".into());
        assert_eq!(r.add(side("p3", PanelKind::Files), &w("w1")).id, "p3".into()); // another window has its own
        assert_eq!(r.add(term("p4", 1), &w("main")).id, "p4".into());
        assert_eq!(r.add(term("p5", 2), &w("main")).id, "p5".into()); // terminals and editors are not limited
        assert_eq!(kinds(&r, "main").len(), 3);
    }

    #[test]
    fn moving_an_explorer_into_a_window_that_has_one_closes_it() {
        let mut r = Registry::default();
        r.add(side("p1", PanelKind::Files), &w("main"));
        r.add(side("p2", PanelKind::Files), &w("w1"));
        let m = r.move_to(&"p2".into(), &w("main")).unwrap();
        assert_eq!(m.kept, Some("p1".into())); // the target reveals its own
        assert!(m.source_now_empty);
        assert_eq!(kinds(&r, "main"), ["p1:Files"]);
        assert_eq!(r.info(&"p2".into()), None);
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
