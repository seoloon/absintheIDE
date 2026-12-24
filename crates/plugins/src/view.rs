//! A panel as the app draws it: the view a plugin answers to `on-panel-message` or sends with `post-to-panel`, and
//! the events the IDE sends back. The elements are `absinthe_plugin_ui`'s; here is what guards them: the input is
//! untrusted, parsed with limits, only these nodes exist.

use absinthe_i18n::tr;
use std::collections::BTreeMap;
use std::path::Path;

pub use absinthe_plugin_ui::{apply, trim_logs, Patch, Op, Choice, Context, Div, Item, Length, Node, Shape, Style, TableRow, TreeItem, View};
use sha2::{Digest, Sha256};

/// Past this many rows, a list, a table or a tree only builds those in sight (the app draws it so).
pub const LONG: usize = 200;
/// Elements, list and table entries, options and shapes of one view that are drawn whole.
const MAX_DRAWN: usize = 5_000;
/// The same with the entries and cells of the long lists, tables and trees.
const MAX_NODES: usize = 50_000;
const MAX_DEPTH: usize = 16;
/// The view's JSON, pictures included.
const MAX_BYTES: usize = 4 << 20;
const MAX_CANVAS: f32 = 8_000.;

/// What the user did, sent to `on-panel-message` with the components' states.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Event {
    pub name: &'static str,
    pub id: String,
    pub item: String,
    pub index: Option<usize>,
    pub key: String,
    /// Of a `pointer` event, from the canvas's top left corner.
    pub at: Option<(f32, f32)>,
}

impl Event {
    pub fn new(name: &'static str, id: impl Into<String>) -> Self {
        Event { name, id: id.into(), ..Event::default() }
    }

    pub fn item(mut self, item: impl Into<String>) -> Self {
        self.item = item.into();
        self
    }

    /// A gesture of the user (not the panel's own `open`, a pointer's move, typing): what may open a file dialog.
    pub fn by_user(&self) -> bool {
        matches!(self.name, "click" | "submit" | "select" | "menu" | "drop") || (self.name == "pointer" && self.item == "down")
    }

    /// Whether `next` makes this one, not sent yet, useless: only the last typed text or pointer position matters.
    pub fn superseded_by(&self, next: &Event) -> bool {
        let repeats = self.name == "change" || (self.name == "pointer" && self.item == "move");
        repeats && (self.name, &self.id, &self.item) == (next.name, &next.id, &next.item)
    }

    pub fn json(&self, values: &BTreeMap<String, String>, context: &Context) -> String {
        use serde_json::json;
        let mut out = json!({ "event": self.name, "values": values, "context": context });
        for (field, text) in [("id", &self.id), ("item", &self.item), ("key", &self.key)] {
            if !text.is_empty() {
                out[field] = json!(text);
            }
        }
        if let Some(index) = self.index {
            out["index"] = json!(index);
        }
        if let Some((x, y)) = self.at {
            (out["x"], out["y"]) = (json!(x), json!(y));
        }
        out.to_string()
    }
}

/// What a plugin learns of the project at `root`: its folder's name, and a key that says nothing else of its path.
pub fn context(root: &Path, locale: &str, dark: bool) -> Context {
    let hash = Sha256::digest(root.to_string_lossy().as_bytes());
    Context {
        locale: locale.into(),
        dark,
        project: root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        project_key: hash.iter().take(8).map(|b| format!("{b:02x}")).collect(),
    }
}

/// The nodes a node holds.
fn inside(node: &Node) -> &[Node] {
    match node {
        Node::Div(d) => &d.items,
        Node::Row { items } | Node::Column { items } | Node::Split { items, .. } => items,
        _ => &[],
    }
}

fn tree_size(items: &[TreeItem], depth: usize) -> Result<usize, String> {
    if depth > MAX_DEPTH {
        return Err(tr!("rs.plugins.view.too_deep").into());
    }
    items.iter().try_fold(0, |total, i| Ok(total + 1 + tree_size(&i.children, depth + 1)?))
}

fn check(nodes: &[Node], depth: usize, total: &mut usize, drawn: &mut usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(tr!("rs.plugins.view.too_deep").into());
    }
    let bad = |what: &str| Err(tr!("rs.plugins.view.invalid_view", e = what));
    for n in nodes {
        // What it holds, and whether only the rows in sight are built.
        let (held, long) = match n {
            Node::List { items, .. } => (items.len(), items.len() > LONG),
            // Every row draws every column, the cells it left out too.
            Node::Table { columns, rows, .. } => {
                let cells: usize = rows.iter().map(|r| 1 + r.cells.len().max(columns.len())).sum();
                (columns.len() + cells, rows.len() > LONG)
            }
            Node::Tree { items, .. } => {
                let held = tree_size(items, depth)?;
                (held, held > LONG)
            }
            Node::Radio { options, .. } | Node::Select { options, .. } | Node::Tabs { options, .. } => (options.len(), false),
            Node::Canvas { shapes, .. } => (shapes.iter().map(|s| if let Shape::Path { points, .. } = s { points.len() } else { 1 }).sum(), false),
            _ => (0, false),
        };
        *total = total.saturating_add(1 + held);
        *drawn = drawn.saturating_add(1 + if long { 0 } else { held });
        if *total > MAX_NODES || *drawn > MAX_DRAWN {
            return Err(tr!("rs.plugins.view.too_many_elements").into());
        }
        match n {
            Node::Slider { min, max, step, .. } if !(min.is_finite() && max.is_finite() && min < max && step.is_none_or(|s| s > 0.)) => return bad("slider: min < max, step > 0"),
            Node::Canvas { width, height, .. } if !(*width > 0. && *height > 0. && *width <= MAX_CANVAS && *height <= MAX_CANVAS) => return bad("canvas: width, height"),
            // An event names its element.
            Node::Div(d) if d.id.is_none() && (d.click || d.drop || !d.keys.is_empty() || !d.menu.is_empty()) => return bad("div: id"),
            _ => {}
        }
        check(inside(n), depth + 1, total, drawn)?;
    }
    Ok(())
}

pub fn parse(json: &str) -> Result<View, String> {
    if json.len() > MAX_BYTES {
        return Err(tr!("rs.plugins.view.too_many_elements").into());
    }
    let mut view: View = serde_json::from_str(json).map_err(|e| tr!("rs.plugins.view.invalid_view", e = e))?;
    trim_logs(&mut view);
    check(&view.items, 0, &mut 0, &mut 0)?;
    Ok(view)
}

/// Every node of `nodes`, depth first.
pub fn walk<'a>(nodes: &'a [Node], each: &mut impl FnMut(&'a Node)) {
    for n in nodes {
        each(n);
        walk(inside(n), each);
    }
}

/// The states the view gives replace the kept ones; a component without one keeps its own.
pub fn settle(view: &View, kept: &mut BTreeMap<String, String>) {
    walk(&view.items, &mut |n| {
        let given = match n {
            Node::Input { id, value: Some(v), .. } => (id, v.clone()),
            Node::Checkbox { id, checked: Some(v), .. } | Node::Switch { id, checked: Some(v), .. } => (id, v.to_string()),
            Node::Radio { id, selected: Some(v), .. }
            | Node::Select { id, selected: Some(v), .. }
            | Node::Tabs { id, selected: Some(v), .. }
            | Node::List { id, selected: Some(v), .. }
            | Node::Table { id, selected: Some(v), .. }
            | Node::Tree { id, selected: Some(v), .. } => (id, v.clone()),
            Node::Slider { id, value: Some(v), .. } => (id, v.to_string()),
            _ => return,
        };
        kept.insert(given.0.clone(), given.1);
    });
}

#[cfg(test)]
mod tests {
    use super::{context, parse, settle, walk, Event, Node};
    use std::collections::BTreeMap;
    use std::path::Path;

    #[test]
    fn only_a_gesture_is_the_user_s() {
        assert!(Event::new("click", "b").by_user() && Event::new("pointer", "c").item("down").by_user());
        assert!(!Event::new("open", "").by_user() && !Event::new("pointer", "c").item("move").by_user() && !Event::new("change", "q").by_user());
    }

    #[test]
    #[ignore = "a measure, not a check: run with --release --nocapture"]
    fn bench_views() {
        let rows: Vec<_> = (0..1_200).map(|i| format!(r#"{{"id":"{i}","cells":["row {i}","a value of some length"]}}"#)).collect();
        let json = format!(r#"{{"items":[{{"type":"text","text":"t"}},{{"type":"table","id":"t","columns":["A","B"],"rows":[{}]}}]}}"#, rows.join(","));
        let start = std::time::Instant::now();
        for _ in 0..50 {
            parse(&json).unwrap();
        }
        eprintln!("parse+check, {} KiB: {:?}", json.len() / 1024, start.elapsed() / 50);
    }

    #[test]
    fn every_node_parses() {
        let view = parse(
            r##"{"style":{"padding":0},"items":[{"type":"heading","text":"H"},{"type":"text","text":"t","muted":true},{"type":"code","text":"c","language":"rust"},
            {"type":"row","items":[{"type":"input","id":"q","placeholder":"p"},{"type":"button","id":"go","label":"Go","primary":true}]},
            {"type":"separator"},{"type":"list","id":"l","items":[{"id":"a","label":"A","detail":"d","menu":["Open"]}]},
            {"type":"div","id":"d","click":true,"style":{"direction":"row","width":"50%","height":40},"items":[{"type":"markdown","text":"# m"},{"type":"spacer"}]},
            {"type":"checkbox","id":"c"},{"type":"switch","id":"s","label":"S"},{"type":"radio","id":"r","options":[{"id":"1","label":"One"}]},
            {"type":"select","id":"se","options":[]},{"type":"tabs","id":"ta","options":[]},{"type":"slider","id":"sl","min":0,"max":10},
            {"type":"table","id":"tb","columns":["A"],"rows":[{"id":"1","cells":["x"]}]},{"type":"tree","id":"tr","items":[{"id":"1","label":"a","children":[{"id":"2","label":"b"}]}]},
            {"type":"progress","value":40},{"type":"badge","text":"new"},{"type":"icon","name":"plus"},{"type":"image","data":"","format":"png"},
            {"type":"split","id":"sp","items":[{"type":"column","items":[]}]},
            {"type":"canvas","id":"cv","width":10,"height":10,"shapes":[{"shape":"rect","x":0,"y":0,"w":1,"h":1,"color":"accent"},{"shape":"path","points":[[0,0],[1,1]],"color":"#ffffff"}]}]}"##,
        )
        .unwrap();
        assert_eq!(view.items.len(), 21);
        let mut inputs = 0;
        walk(&view.items, &mut |n| inputs += usize::from(matches!(n, Node::Input { .. })));
        assert_eq!(inputs, 1, "nodes inside rows are found");
    }

    #[test]
    fn a_state_the_view_leaves_out_is_kept() {
        let mut kept = BTreeMap::from([("text".to_string(), "typed".to_string()), ("other".to_string(), "x".to_string())]);
        let view = parse(r#"{"items":[{"type":"input","id":"text"},{"type":"div","items":[{"type":"input","id":"other","value":"set"},{"type":"checkbox","id":"c","checked":true}]}]}"#).unwrap();
        settle(&view, &mut kept);
        assert_eq!((kept["text"].as_str(), kept["other"].as_str(), kept["c"].as_str()), ("typed", "set", "true"));
        let sent = Event::new("menu", "count").item("a").json(&kept, &context(Path::new("/home/me/proj"), "fr", true));
        let sent: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!((sent["event"].as_str(), sent["id"].as_str(), sent["values"]["text"].as_str()), (Some("menu"), Some("count"), Some("typed")));
        assert_eq!((sent["context"]["project"].as_str(), sent["context"]["project_key"].as_str().unwrap().len()), (Some("proj"), 16));
        assert!(!sent.to_string().contains("/home/me"), "the project's path is not told");
    }

    #[test]
    fn only_typing_and_pointer_moves_are_superseded() {
        let (typing, click) = (Event::new("change", "a"), Event::new("click", "a"));
        assert!(typing.superseded_by(&typing) && !click.superseded_by(&click));
        assert!(!typing.superseded_by(&Event::new("change", "b")));
        let at = |item: &str| Event::new("pointer", "c").item(item);
        assert!(at("move").superseded_by(&at("move")) && !at("down").superseded_by(&at("down")) && !at("move").superseded_by(&at("up")));
    }

    #[test]
    fn an_invalid_view_says_why() {
        for bad in [
            r#"{"items":[{"type":"script","src":"x"}]}"#,
            r#"{"items":[{"type":"button","label":"b"}]}"#,
            "not json",
            r#"{"items":[{"type":"text","text":"t","html":"<b>"}]}"#,
            r#"{"items":[{"type":"div","click":true}]}"#,
            r#"{"items":[{"type":"div","style":{"behavior":"x"}}]}"#,
            r#"{"items":[{"type":"slider","id":"s","min":5,"max":5}]}"#,
            r#"{"items":[{"type":"canvas","id":"c","width":1e9,"height":1,"shapes":[]}]}"#,
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let deep = (0..30).fold(r#"{"type":"separator"}"#.to_string(), |inner, _| format!(r#"{{"type":"row","items":[{inner}]}}"#));
        assert!(parse(&format!(r#"{{"items":[{deep}]}}"#)).is_err(), "rows nested without end");
        let many = vec![r#"{"type":"separator"}"#; 50_001].join(",");
        assert!(parse(&format!(r#"{{"items":[{many}]}}"#)).is_err());
        // Only the rows of a long list, table or tree are built as they come in sight: the rest keeps the low limit.
        let rows = |n: usize| (0..n).map(|i| format!(r#"{{"id":"{i}","cells":[]}}"#)).collect::<Vec<_>>().join(",");
        let table = |columns: usize, n: usize| format!(r#"{{"items":[{{"type":"table","id":"t","columns":[{}],"rows":[{}]}}]}}"#, vec![r#""c""#; columns].join(","), rows(n));
        assert!(parse(&table(2, 10_000)).is_ok());
        assert!(parse(&table(2, 30_000)).is_err());
        assert!(parse(&table(2_000, 2_000)).is_err(), "empty cells are drawn too");
        assert!(parse(&table(60, 100)).is_err(), "a short table is drawn whole");
    }
}
