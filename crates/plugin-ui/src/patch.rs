//! Partial updates of a view: a plugin sends what changed, the IDE applies it to the view it kept.

use serde::{Deserialize, Serialize};

use crate::{Item, Node, TableRow, View};

/// A log keeps its last lines, this many at most.
const LOG_LINES: usize = 10_000;
/// The lines and the text all the logs of a view keep, shared between them.
const ALL_LINES: usize = 40_000;
const LOG_BYTES: usize = 4 << 20;

/// `base`: the revision it changes; `rev`: the one it makes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Patch {
    pub base: u64,
    pub rev: u64,
    pub patch: Vec<Op>,
}

/// `at`: the ranks from the root, through `div`, `row`, `column` and `split`. Operations apply one after the other.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "lowercase", deny_unknown_fields)]
pub enum Op {
    Replace { at: Vec<usize>, node: Node },
    Insert { at: Vec<usize>, node: Node },
    Remove { at: Vec<usize> },
    /// More at the end of the element `id`: `lines` of a log, `rows` of a table, `items` of a list.
    Append {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<TableRow>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<Item>,
    },
}

fn inside(node: &mut Node) -> Option<&mut Vec<Node>> {
    match node {
        Node::Div(d) => Some(&mut d.items),
        Node::Row { items } | Node::Column { items } | Node::Split { items, .. } => Some(items),
        _ => None,
    }
}

/// The list holding `at`, and its rank there.
fn parent<'a>(mut items: &'a mut Vec<Node>, at: &[usize]) -> Option<(&'a mut Vec<Node>, usize)> {
    let (last, above) = at.split_last()?;
    for i in above {
        items = inside(items.get_mut(*i)?)?;
    }
    Some((items, *last))
}

/// The first element `id` that rows, items or lines can be added to.
fn growing<'a>(items: &'a mut [Node], id: &str) -> Option<&'a mut Node> {
    for n in items {
        if matches!(&*n, Node::Log { id: i, .. } | Node::Table { id: i, .. } | Node::List { id: i, .. } if i == id) {
            return Some(n);
        }
        if let Some(found) = inside(n).and_then(|items| growing(items, id)) {
            return Some(found);
        }
    }
    None
}

/// `patch` onto `view`. On an error the view is half changed: apply to a copy.
pub fn apply(view: &mut View, patch: &Patch) -> Result<(), &'static str> {
    if view.rev != Some(patch.base) {
        return Err("patch: base is not the view's rev");
    }
    for op in &patch.patch {
        match op {
            Op::Replace { at, node } => {
                let (items, i) = parent(&mut view.items, at).ok_or("replace: at")?;
                *items.get_mut(i).ok_or("replace: at")? = node.clone();
            }
            Op::Insert { at, node } => {
                let (items, i) = parent(&mut view.items, at).filter(|(items, i)| *i <= items.len()).ok_or("insert: at")?;
                items.insert(i, node.clone());
            }
            Op::Remove { at } => {
                let (items, i) = parent(&mut view.items, at).filter(|(items, i)| *i < items.len()).ok_or("remove: at")?;
                items.remove(i);
            }
            Op::Append { id, lines, rows, items } => match growing(&mut view.items, id).ok_or("append: id")? {
                Node::Log { lines: old, .. } if rows.is_empty() && items.is_empty() => old.extend_from_slice(lines),
                Node::Table { rows: old, .. } if lines.is_empty() && items.is_empty() => old.extend_from_slice(rows),
                Node::List { items: old, .. } if lines.is_empty() && rows.is_empty() => old.extend_from_slice(items),
                _ => return Err("append: this element does not take that"),
            },
        }
    }
    trim_logs(view);
    view.rev = Some(patch.rev);
    Ok(())
}

fn logs<'a>(items: &'a mut [Node], found: &mut Vec<&'a mut Vec<String>>) {
    for n in items {
        match n {
            Node::Log { lines, .. } => found.push(lines),
            Node::Div(d) => logs(&mut d.items, found),
            Node::Row { items } | Node::Column { items } | Node::Split { items, .. } => logs(items, found),
            _ => {}
        }
    }
}

/// The oldest lines go: past [`LOG_LINES`] a log, past [`LOG_BYTES`] for all of them.
pub fn trim_logs(view: &mut View) {
    let mut found = Vec::new();
    logs(&mut view.items, &mut found);
    let (share, most) = (LOG_BYTES / found.len().max(1), LOG_LINES.min(ALL_LINES / found.len().max(1)));
    for lines in found {
        let mut bytes = 0;
        let kept = lines.iter().rev().take(most).take_while(|l| {
            bytes += l.len();
            bytes <= share
        });
        let gone = lines.len() - kept.count();
        lines.drain(..gone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;

    fn base() -> View {
        let mut v = view([text("a"), column([text("b"), text("c")]), log("out", ["1"]), table("t", ["A"], []), list("l", [])]);
        v.rev = Some(1);
        v
    }

    fn patch(ops: Vec<Op>) -> Patch {
        Patch { base: 1, rev: 2, patch: ops }
    }

    fn append(id: &str) -> Op {
        Op::Append { id: id.into(), lines: Vec::new(), rows: Vec::new(), items: Vec::new() }
    }

    #[test]
    fn each_operation_changes_its_place() {
        let mut v = base();
        let row = TableRow { id: "r".into(), cells: vec!["x".into()] };
        apply(&mut v, &patch(vec![
            Op::Replace { at: vec![0], node: text("A") },
            Op::Insert { at: vec![1, 2], node: text("d") },
            Op::Remove { at: vec![1, 0] },
            Op::Append { id: "out".into(), lines: vec!["2".into()], rows: Vec::new(), items: Vec::new() },
            Op::Append { id: "t".into(), lines: Vec::new(), rows: vec![row.clone()], items: Vec::new() },
            Op::Append { id: "l".into(), lines: Vec::new(), rows: Vec::new(), items: vec![item("i", "I")] },
        ]))
        .unwrap();
        let mut want = view([text("A"), column([text("c"), text("d")]), log("out", ["1", "2"]), table("t", ["A"], [row]), list("l", [item("i", "I")])]);
        want.rev = Some(2);
        assert_eq!(v, want);
    }

    #[test]
    fn a_wrong_base_is_refused() {
        for rev in [None, Some(7)] {
            let mut v = base();
            v.rev = rev;
            assert!(apply(&mut v, &patch(Vec::new())).is_err());
        }
    }

    #[test]
    fn a_wrong_path_is_refused() {
        for at in [vec![9], vec![], vec![0, 0], vec![1, 9]] {
            assert!(apply(&mut base(), &patch(vec![Op::Remove { at: at.clone() }])).is_err(), "{at:?}");
        }
        assert!(apply(&mut base(), &patch(vec![Op::Insert { at: vec![6], node: text("x") }])).is_err());
    }

    #[test]
    fn append_needs_the_right_element() {
        assert!(apply(&mut base(), &patch(vec![append("none")])).is_err());
        let rows = Op::Append { id: "out".into(), lines: Vec::new(), rows: vec![TableRow::default()], items: Vec::new() };
        assert!(apply(&mut base(), &patch(vec![rows])).is_err());
    }

    #[test]
    fn the_oldest_log_lines_go() {
        let mut v = view([log("out", [])]);
        if let Node::Log { lines, .. } = &mut v.items[0] {
            *lines = (0..10_005).map(|i| i.to_string()).collect();
        }
        trim_logs(&mut v);
        let Node::Log { lines, .. } = &v.items[0] else { unreachable!() };
        assert_eq!((lines.len(), lines[0].as_str()), (10_000, "5"));

        let big = "x".repeat(3 << 20);
        let mut v = view([log("out", [big.as_str(), big.as_str()])]);
        trim_logs(&mut v);
        let Node::Log { lines, .. } = &v.items[0] else { unreachable!() };
        assert_eq!(lines.len(), 1);

        // Empty lines weigh nothing: the logs of a view share a count too.
        let mut v = view((0..100).map(|i| log(i.to_string(), [])).collect::<Vec<_>>());
        for n in &mut v.items {
            if let Node::Log { lines, .. } = n {
                *lines = vec![String::new(); 10_000];
            }
        }
        trim_logs(&mut v);
        let Node::Log { lines, .. } = &v.items[0] else { unreachable!() };
        assert_eq!(lines.len(), 400);
    }

    #[test]
    fn a_patch_is_read_back() {
        let sent = r#"{"base":1,"rev":2,"patch":[{"op":"append","id":"out","lines":["x"]},{"op":"remove","at":[0]}]}"#;
        let read: Patch = serde_json::from_str(sent).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), sent);
    }
}
