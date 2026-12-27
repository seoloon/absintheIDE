//! Panels Absinthe no longer has, taken out of a saved layout: left there, each would be restored as a blank one.

use serde_json::Value;

/// The `panel_name`s of the panels taken out: `routes` is an extension now, `settings` a modal.
const RETIRED: [&str; 2] = ["routes", "settings"];

/// `false`: nothing of this panel or group is left.
fn kept(panel: &mut Value) -> bool {
    if panel["panel_name"].as_str().is_some_and(|n| RETIRED.contains(&n)) {
        return false;
    }
    let Some(children) = panel["children"].as_array_mut().filter(|c| !c.is_empty()) else { return true };
    let mut gone = Vec::new();
    let mut at = 0;
    children.retain_mut(|c| {
        let keep = kept(c);
        if !keep {
            gone.push(at);
        }
        at += 1;
        keep
    });
    let left = children.len();
    if let Some(sizes) = panel.pointer_mut("/info/stack/sizes").and_then(Value::as_array_mut) {
        let len = sizes.len();
        for i in gone.iter().rev().filter(|i| **i < len) {
            sizes.remove(*i);
        }
    }
    if let Some(active) = panel.pointer_mut("/info/tabs/active_index")
        && let Some(i) = active.as_u64()
    {
        // The same tab stays in front, or the one before it.
        let before = gone.iter().filter(|g| (**g as u64) < i).count() as u64;
        *active = i.saturating_sub(before).min(left.saturating_sub(1) as u64).into();
    }
    left > 0
}

/// Takes the retired panels out of a saved `DockAreaState`.
pub(super) fn retire(layout: &mut Value) {
    let Some(layout) = layout.as_object_mut() else { return };
    // The centre stays, even empty.
    if let Some(center) = layout.get_mut("center") {
        kept(center);
    }
    for dock in ["left_dock", "right_dock", "bottom_dock"] {
        if layout.get_mut(dock).is_some_and(|d| d.get_mut("panel").is_some_and(|p| !kept(p))) {
            layout.remove(dock);
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    fn leaf(name: &str) -> serde_json::Value {
        json!({ "panel_name": name, "children": [], "info": { "panel": null } })
    }

    fn tabs(children: Vec<serde_json::Value>, active: usize) -> serde_json::Value {
        json!({ "panel_name": "TabPanel", "children": children, "info": { "tabs": { "active_index": active } } })
    }

    fn stack(children: Vec<serde_json::Value>, sizes: &[f32]) -> serde_json::Value {
        json!({ "panel_name": "StackPanel", "children": children, "info": { "stack": { "sizes": sizes, "axis": 1 } } })
    }

    #[test]
    fn the_routes_panel_leaves_a_saved_layout() {
        let mut layout = json!({
            "center": stack(vec![tabs(vec![leaf("editor")], 0)], &[600.]),
            "left_dock": { "panel": stack(vec![tabs(vec![leaf("explorer"), leaf("routes")], 1), tabs(vec![leaf("routes")], 0)], &[300., 200.]), "placement": "left", "size": 256.0, "open": true },
            "right_dock": { "panel": tabs(vec![leaf("routes")], 0), "placement": "right", "size": 256.0, "open": true },
        });
        super::retire(&mut layout);
        assert_eq!(layout["center"], stack(vec![tabs(vec![leaf("editor")], 0)], &[600.]));
        assert_eq!(layout["left_dock"]["panel"], stack(vec![tabs(vec![leaf("explorer")], 0)], &[300.]));
        assert!(layout.get("right_dock").is_none(), "a dock left with nothing goes");
    }
}
