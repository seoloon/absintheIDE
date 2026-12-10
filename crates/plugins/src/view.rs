//! A panel as the GPUI app draws it: the view a plugin answers to `on-panel-message` or sends with `post-to-panel`, and
//! the events the IDE sends back. Untrusted input: parsed with limits, only these nodes exist.

use absinthe_i18n::tr;
use std::collections::BTreeMap;

use serde::Deserialize;

const MAX_NODES: usize = 2_000;
const MAX_DEPTH: usize = 8;

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Node {
    Heading { text: String },
    Text { text: String, #[serde(default)] muted: bool },
    Code { text: String },
    /// `lines` above 1: several lines (Enter makes a new line instead of `submit`).
    Input { id: String, value: Option<String>, placeholder: Option<String>, lines: Option<u32> },
    Button { id: String, label: String, #[serde(default)] primary: bool },
    List { id: String, items: Vec<Item> },
    Row { items: Vec<Node> },
    Separator,
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub label: String,
    pub detail: Option<String>,
    /// Its right-click menu's labels.
    #[serde(default)]
    pub menu: Vec<String>,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub items: Vec<Node>,
}

/// What the user did, sent to `on-panel-message` with the inputs' current text.
pub enum Event<'a> {
    Open,
    Click(&'a str),
    Select { list: &'a str, item: &'a str },
    Menu { list: &'a str, item: &'a str, index: usize },
    /// Enter in a single-line input.
    Submit(&'a str),
}

impl Event<'_> {
    pub fn json(&self, values: &BTreeMap<String, String>) -> String {
        use serde_json::json;
        let mut out = match self {
            Event::Open => json!({ "event": "open" }),
            Event::Click(id) => json!({ "event": "click", "id": id }),
            Event::Select { list, item } => json!({ "event": "select", "id": list, "item": item }),
            Event::Menu { list, item, index } => json!({ "event": "menu", "id": list, "item": item, "index": index }),
            Event::Submit(id) => json!({ "event": "submit", "id": id }),
        };
        out["values"] = json!(values);
        out.to_string()
    }
}

fn count(nodes: &[Node], depth: usize, total: &mut usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(tr!("rs.plugins.view.too_deep").into());
    }
    for n in nodes {
        *total += 1 + if let Node::List { items, .. } = n { items.len() } else { 0 };
        if *total > MAX_NODES {
            return Err(tr!("rs.plugins.view.too_many_elements").into());
        }
        if let Node::Row { items } = n {
            count(items, depth + 1, total)?;
        }
    }
    Ok(())
}

pub fn parse(json: &str) -> Result<View, String> {
    let view: View = serde_json::from_str(json).map_err(|e| tr!("rs.plugins.view.invalid_view", e = e))?;
    count(&view.items, 0, &mut 0)?;
    Ok(view)
}

impl View {
    /// Its inputs, rows included, in order.
    pub fn inputs(&self) -> Vec<&Node> {
        fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
            for n in nodes {
                match n {
                    Node::Input { .. } => out.push(n),
                    Node::Row { items } => walk(items, out),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(&self.items, &mut out);
        out
    }

    /// The values the view sets replace the kept ones; an input without `value` keeps its own.
    pub fn settle(&self, kept: &mut BTreeMap<String, String>) {
        for n in self.inputs() {
            if let Node::Input { id, value: Some(v), .. } = n {
                kept.insert(id.clone(), v.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{parse, Event, Node};
    use std::collections::BTreeMap;

    #[test]
    fn every_node_parses() {
        let view = parse(
            r#"{"items":[{"type":"heading","text":"H"},{"type":"text","text":"t","muted":true},{"type":"code","text":"c"},
            {"type":"row","items":[{"type":"input","id":"q","placeholder":"p"},{"type":"button","id":"go","label":"Go","primary":true}]},
            {"type":"separator"},{"type":"list","id":"l","items":[{"id":"a","label":"A","detail":"d","menu":["Open"]}]}]}"#,
        )
        .unwrap();
        assert_eq!(view.items.len(), 6);
        assert!(matches!(&view.items[1], Node::Text { muted: true, .. }));
        assert_eq!(view.inputs().len(), 1, "inputs inside rows are found");
    }

    #[test]
    fn an_input_without_value_keeps_the_kept_one() {
        let mut kept = BTreeMap::from([("text".to_string(), "typed".to_string()), ("other".to_string(), "x".to_string())]);
        parse(r#"{"items":[{"type":"input","id":"text"},{"type":"input","id":"other","value":"set"}]}"#).unwrap().settle(&mut kept);
        assert_eq!((kept["text"].as_str(), kept["other"].as_str()), ("typed", "set"));
        let sent: serde_json::Value = serde_json::from_str(&Event::Click("count").json(&kept)).unwrap();
        assert_eq!((sent["event"].as_str(), sent["id"].as_str(), sent["values"]["text"].as_str()), (Some("click"), Some("count"), Some("typed")));
    }

    #[test]
    fn an_invalid_view_says_why() {
        for bad in [r#"{"items":[{"type":"script","src":"x"}]}"#, r#"{"items":[{"type":"button","id":"b"}]}"#, "not json", r#"{"items":[{"type":"text","text":"t","html":"<b>"}]}"#] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        let deep = (0..20).fold(r#"{"type":"separator"}"#.to_string(), |inner, _| format!(r#"{{"type":"row","items":[{inner}]}}"#));
        assert!(parse(&format!(r#"{{"items":[{deep}]}}"#)).is_err(), "rows nested without end");
    }
}
