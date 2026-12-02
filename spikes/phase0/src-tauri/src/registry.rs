//! Which panel lives in which window. Pure logic, no Tauri: the core owns this, windows only display it.
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PanelKind {
    Editor { path: String },
    #[serde(rename_all = "camelCase")]
    Terminal { term_id: u32 },
    Welcome,
}

#[derive(Clone, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PanelInfo {
    pub id: String,
    pub title: String,
    pub kind: PanelKind,
}

#[derive(Debug)]
pub struct Moved {
    pub from: String,
    pub source_now_empty: bool,
}

#[derive(Default)]
pub struct Registry {
    panels: std::collections::HashMap<String, (PanelInfo, String)>,
    drag: Option<String>,
}

impl Registry {
    pub fn add(&mut self, info: PanelInfo, window: &str) {
        self.panels.insert(info.id.clone(), (info, window.to_string()));
    }

    pub fn remove(&mut self, id: &str) -> Option<PanelInfo> {
        self.panels.remove(id).map(|(info, _)| info)
    }

    pub fn window_of(&self, id: &str) -> Option<&str> {
        self.panels.get(id).map(|(_, w)| w.as_str())
    }

    pub fn info(&self, id: &str) -> Option<&PanelInfo> {
        self.panels.get(id).map(|(info, _)| info)
    }

    /// Sorted by id for a stable order.
    pub fn panels_in(&self, window: &str) -> Vec<PanelInfo> {
        let mut v: Vec<PanelInfo> = self.panels.values().filter(|(_, w)| w == window).map(|(i, _)| i.clone()).collect();
        v.sort_by(|a, b| a.id.cmp(&b.id));
        v
    }

    pub fn move_to(&mut self, id: &str, to: &str) -> Result<Moved, String> {
        let (_, w) = self.panels.get_mut(id).ok_or_else(|| format!("panneau {id} inconnu"))?;
        let from = std::mem::replace(w, to.to_string());
        let source_now_empty = from != to && !self.panels.values().any(|(_, w)| *w == from);
        Ok(Moved { from, source_now_empty })
    }

    /// Moves every panel of `window` into `fallback`; returns the moved panels.
    pub fn close_window(&mut self, window: &str, fallback: &str) -> Vec<PanelInfo> {
        let mut moved = Vec::new();
        for (info, w) in self.panels.values_mut() {
            if w == window {
                *w = fallback.to_string();
                moved.push(info.clone());
            }
        }
        moved
    }

    pub fn begin_drag(&mut self, id: &str) {
        self.drag = Some(id.to_string());
    }

    pub fn end_drag(&mut self) -> Option<String> {
        self.drag.take()
    }

    pub fn drag(&self) -> Option<&str> {
        self.drag.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(id: &str, t: u32) -> PanelInfo {
        PanelInfo { id: id.into(), title: "t".into(), kind: PanelKind::Terminal { term_id: t } }
    }

    #[test]
    fn move_changes_window() {
        let mut r = Registry::default();
        r.add(term("p1", 1), "main");
        r.add(term("p2", 2), "main");
        let m = r.move_to("p1", "w1").unwrap();
        assert_eq!(m.from, "main");
        assert!(!m.source_now_empty);
        assert_eq!(r.window_of("p1"), Some("w1"));
    }

    #[test]
    fn move_last_panel_reports_empty_source() {
        let mut r = Registry::default();
        r.add(term("p1", 1), "w1");
        assert!(r.move_to("p1", "main").unwrap().source_now_empty);
    }

    #[test]
    fn move_unknown_panel_errors() {
        assert!(Registry::default().move_to("nope", "main").is_err());
    }

    #[test]
    fn drag_cancel_leaves_panel_in_place() {
        let mut r = Registry::default();
        r.add(term("p1", 1), "main");
        r.begin_drag("p1");
        assert_eq!(r.end_drag().as_deref(), Some("p1"));
        assert_eq!(r.end_drag(), None);
        assert_eq!(r.window_of("p1"), Some("main"));
    }

    #[test]
    fn close_window_moves_panels_to_fallback() {
        let mut r = Registry::default();
        r.add(term("p1", 1), "w1");
        r.add(term("p2", 2), "main");
        let moved = r.close_window("w1", "main");
        assert_eq!(moved.len(), 1);
        assert_eq!(r.panels_in("main").len(), 2);
    }

    #[test]
    fn remove_forgets_panel() {
        let mut r = Registry::default();
        r.add(term("p1", 1), "main");
        assert_eq!(r.remove("p1").map(|p| p.id), Some("p1".to_string()));
        assert_eq!(r.window_of("p1"), None);
    }
}
