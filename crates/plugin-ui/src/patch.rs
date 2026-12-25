//! Partial updates of a view: a plugin sends what changed, the IDE applies it to the view it kept.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{Event, Item, Node, TableRow, View};

/// How deep elements may be nested.
pub const MAX_DEPTH: usize = 16;
/// A log keeps its last lines, this many at most.
const LOG_LINES: usize = 10_000;
/// The lines and the text all the logs of a view keep, shared between them.
const ALL_LINES: usize = 40_000;
// Under the 4 MiB of a message: a whole view carries the logs too.
const LOG_BYTES: usize = 3 << 20;
/// Operations in one patch: each is applied on the UI's thread.
pub const MAX_OPS: usize = 5_000;
/// Elements the inserts and removals of one patch push along, together: a virtual list may hold tens of thousands.
const MAX_MOVED: usize = 2_000_000;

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
    /// More at the end of the element `id`: `lines` of a log, `rows` of a table, `items` of a list, `nodes` of a virtual one.
    Append {
        id: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        lines: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rows: Vec<TableRow>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<Item>,
        /// Rows of a virtual list.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        nodes: Vec<Node>,
    },
}

/// The list holding `at`, and its rank there.
fn parent<'a>(mut items: &'a mut Vec<Node>, at: &[usize]) -> Option<(&'a mut Vec<Node>, usize)> {
    let (last, above) = at.split_last()?;
    for i in above {
        items = items.get_mut(*i)?.items_mut()?;
    }
    Some((items, *last))
}

/// The first element `id` that rows, items or lines can be added to, and how many elements it is within.
fn growing<'a>(items: &'a mut [Node], id: &str, above: usize) -> Option<(&'a mut Node, usize)> {
    for n in items {
        if matches!(&*n, Node::Log { id: i, .. } | Node::Table { id: i, .. } | Node::List { id: i, .. } | Node::Virtual { id: i, .. } if i == id) {
            return Some((n, above));
        }
        // The rows of a virtual list hold nothing that grows: not searched, however many there are.
        if matches!(&*n, Node::Virtual { .. }) {
            continue;
        }
        if let Some(found) = n.items_mut().and_then(|items| growing(items, id, above + 1)) {
            return Some(found);
        }
    }
    None
}

/// Levels of elements, this one included.
fn depth(node: &Node) -> usize {
    1 + node.items().iter().map(depth).max().unwrap_or(0)
}

/// Whether `patch` only adds lines to logs of `view`: it then applies in place and cannot fail.
pub fn only_logs(view: &View, patch: &Patch) -> bool {
    fn first<'a>(items: &'a [Node], id: &str) -> Option<&'a Node> {
        items.iter().find_map(|n| match n {
            Node::Log { id: i, .. } | Node::Table { id: i, .. } | Node::List { id: i, .. } | Node::Virtual { id: i, .. } if i == id => Some(n),
            Node::Virtual { .. } => None,
            _ => first(n.items(), id),
        })
    }
    view.rev == Some(patch.base)
        && patch.patch.len() <= MAX_OPS
        && patch.patch.iter().all(|op| matches!(op, Op::Append { id, rows, items, nodes, .. } if rows.is_empty() && items.is_empty() && nodes.is_empty() && matches!(first(&view.items, id), Some(Node::Log { .. }))))
}

/// `patch` onto `view`. On an error the view is half changed: apply to a copy.
pub fn apply(view: &mut View, patch: &Patch) -> Result<(), &'static str> {
    if view.rev != Some(patch.base) {
        return Err("patch: base is not the view's rev");
    }
    if patch.patch.len() > MAX_OPS {
        return Err("patch: too many operations");
    }
    let mut moved = 0;
    for op in &patch.patch {
        // Before it goes in: a tree nested without end would exhaust the stack of whatever walks it.
        if let Op::Replace { at, node } | Op::Insert { at, node } = op
            && at.len() + depth(node) > MAX_DEPTH + 2
        {
            return Err("patch: nested too deep");
        }
        match op {
            Op::Replace { at, node } => {
                let (items, i) = parent(&mut view.items, at).ok_or("replace: at")?;
                *items.get_mut(i).ok_or("replace: at")? = node.clone();
            }
            Op::Insert { at, node } => {
                let (items, i) = parent(&mut view.items, at).filter(|(items, i)| *i <= items.len()).ok_or("insert: at")?;
                moved += items.len() - i;
                if moved > MAX_MOVED {
                    return Err("patch: too much to move");
                }
                items.insert(i, node.clone());
            }
            Op::Remove { at } => {
                let (items, i) = parent(&mut view.items, at).filter(|(items, i)| *i < items.len()).ok_or("remove: at")?;
                moved += items.len() - i - 1;
                if moved > MAX_MOVED {
                    return Err("patch: too much to move");
                }
                items.remove(i);
            }
            Op::Append { id, lines, rows, items, nodes } => {
                let (target, above) = growing(&mut view.items, id, 0).ok_or("append: id")?;
                // Where they land, not on their own: a list appended to can itself have just been appended.
                if nodes.iter().any(|n| above + 1 + depth(n) > MAX_DEPTH + 2) {
                    return Err("patch: nested too deep");
                }
                let given = [!lines.is_empty(), !rows.is_empty(), !items.is_empty(), !nodes.is_empty()];
                let only = |kind: usize| given.iter().enumerate().all(|(i, is)| i == kind || !is);
                match target {
                    Node::Log { lines: old, .. } if only(0) => old.extend_from_slice(lines),
                    Node::Table { rows: old, .. } if only(1) => old.extend_from_slice(rows),
                    Node::List { items: old, .. } if only(2) => old.extend_from_slice(items),
                    Node::Virtual { rows: old, .. } if only(3) => old.extend_from_slice(nodes),
                    _ => return Err("append: this element does not take that"),
                }
            }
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
            n => {
                if let Some(items) = n.items_mut() {
                    logs(items, found);
                }
            }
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
            // As a message writes it: quotes and comma, and six characters for a control one (colored output).
            bytes += l.len() + 3 + 5 * l.bytes().filter(|b| *b < 0x20).count();
            bytes <= share
        });
        let gone = lines.len() - kept.count();
        lines.drain(..gone);
    }
}

/// The state a node gives its component, as the IDE keeps it.
pub fn given(node: &Node) -> Option<(&str, String)> {
    Some(match node {
        Node::Input { id, value: Some(v), .. } | Node::Number { id, value: Some(v), .. } | Node::Date { id, value: Some(v), .. } | Node::Color { id, value: Some(v), .. } | Node::Editor { id, value: Some(v), .. } => (id, v.clone()),
        Node::Checkbox { id, checked: Some(v), .. } | Node::Switch { id, checked: Some(v), .. } => (id, v.to_string()),
        Node::Radio { id, selected: Some(v), .. }
        | Node::Select { id, selected: Some(v), .. }
        | Node::Tabs { id, selected: Some(v), .. }
        | Node::List { id, selected: Some(v), .. }
        | Node::Table { id, selected: Some(v), .. }
        | Node::Tree { id, selected: Some(v), .. }
        | Node::Combobox { id, selected: Some(v), .. } => (id, v.clone()),
        Node::Popover { id, open: Some(v), .. } | Node::Dialog { id, open: Some(v), .. } | Node::Collapsible { id, open: Some(v), .. } => (id, v.to_string()),
        Node::Slider { id, value: Some(v), .. } => (id, v.to_string()),
        _ => return None,
    })
}

/// `node` without what it holds: two containers alike but for that are compared child by child.
fn shell(node: &Node) -> Option<Node> {
    // Cloned without its content, which may be large.
    let mut shell = match node {
        Node::Div(d) => Node::Div(Box::new(crate::Div { items: Vec::new(), ..(**d).clone() })),
        Node::Row { .. } => Node::Row { items: Vec::new() },
        Node::Column { .. } => Node::Column { items: Vec::new() },
        Node::Split { id, vertical, sizes, .. } => Node::Split { id: id.clone(), vertical: *vertical, sizes: sizes.clone(), items: Vec::new() },
        Node::Popover { id, trigger, open, change, .. } => Node::Popover { id: id.clone(), trigger: trigger.clone(), items: Vec::new(), open: *open, change: *change },
        Node::Dialog { id, title, trigger, open, change, .. } => Node::Dialog { id: id.clone(), title: title.clone(), items: Vec::new(), trigger: trigger.clone(), open: *open, change: *change },
        Node::Collapsible { id, title, open, change, .. } => Node::Collapsible { id: id.clone(), title: title.clone(), items: Vec::new(), open: *open, change: *change },
        Node::Virtual { id, row_height, fill, .. } => Node::Virtual { id: id.clone(), row_height: *row_height, rows: Vec::new(), fill: *fill },
        _ => return None,
    };
    shell.items_mut()?;
    Some(shell)
}

/// A panel as the plugin last sent it: give it each new view and it sends what changed. One per panel.
#[derive(Default)]
pub struct Panel {
    last: Option<View>,
    /// Never used twice, so another window's copy of the panel cannot take a patch made for this one.
    // shortcut: starts again with the plugin; an old copy could then match by chance until its next `open`.
    rev: u64,
    /// The components' states as the IDE has them.
    kept: BTreeMap<String, String>,
}

impl Panel {
    pub const fn new() -> Self {
        Panel { last: None, rev: 0, kept: BTreeMap::new() }
    }

    /// The answer to `on-panel-message`: the whole view at `open`, then what changed.
    pub fn answer(&mut self, view: View, event: &Event) -> String {
        self.kept = event.values.clone();
        if event.event == "open" {
            self.last = None;
        }
        self.update(view)
    }

    /// What changed, for `post-to-panel`.
    pub fn update(&mut self, mut view: View) -> String {
        let base = self.rev;
        self.rev += 1;
        view.rev = Some(self.rev);
        trim_logs(&mut view);
        let patch = self.last.as_ref().filter(|last| last.style == view.style && last.header == view.header).map(|last| {
            let mut patch = Vec::new();
            self.compare(&last.items, &view.items, &mut Vec::new(), &mut patch);
            Patch { base, rev: self.rev, patch }
        });
        let patch = patch.filter(|p| p.patch.len() <= MAX_OPS);
        let patch = patch.and_then(|p| serde_json::to_string(&p).ok());
        let whole = view.to_json();
        self.remember(&view.items);
        self.last = Some(view);
        patch.filter(|p| p.len() < whole.len()).unwrap_or(whole)
    }

    /// `lines` at the end of the log `id`, without building the view again.
    pub fn append(&mut self, id: &str, lines: impl IntoIterator<Item = String>) -> String {
        let append = Op::Append { id: id.into(), lines: lines.into_iter().collect(), rows: Vec::new(), items: Vec::new(), nodes: Vec::new() };
        let patch = Patch { base: self.rev, rev: self.rev + 1, patch: vec![append] };
        // Refused here (no such log): the IDE refuses it too and asks for the whole view.
        if self.last.as_mut().is_some_and(|last| apply(last, &patch).is_ok()) {
            self.rev += 1;
        }
        serde_json::to_string(&patch).unwrap_or_default()
    }

    fn remember(&mut self, items: &[Node]) {
        for n in items {
            if let Some((id, state)) = given(n) {
                self.kept.insert(id.to_string(), state);
            }
            self.remember(n.items());
        }
    }

    fn sets_own(&self, node: &Node) -> bool {
        given(node).is_some_and(|(id, state)| self.kept.get(id) != Some(&state))
    }

    /// Whether `node` gives a state the IDE does not have: sent again even unchanged, as a whole view would set it.
    fn sets(&self, node: &Node) -> bool {
        self.sets_own(node) || node.items().iter().any(|n| self.sets(n))
    }

    /// The operations that make `new` of `old`, the children of the element at `at`, rank by rank.
    fn compare(&self, old: &[Node], new: &[Node], at: &mut Vec<usize>, ops: &mut Vec<Op>) {
        for (i, (a, b)) in old.iter().zip(new).enumerate() {
            at.push(i);
            // A container whose own state must be set again is sent whole.
            if shell(a).is_some_and(|a| Some(a) == shell(b)) && !self.sets_own(b) {
                self.compare(a.items(), b.items(), at, ops);
            } else if a != b || self.sets(b) {
                ops.push(Op::Replace { at: at.clone(), node: b.clone() });
            }
            at.pop();
        }
        let place = |i: usize| at.iter().copied().chain([i]).collect();
        ops.extend(new.iter().enumerate().skip(old.len()).map(|(i, n)| Op::Insert { at: place(i), node: n.clone() }));
        ops.extend((new.len()..old.len()).rev().map(|i| Op::Remove { at: place(i) }));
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
        Op::Append { id: id.into(), lines: Vec::new(), rows: Vec::new(), items: Vec::new(), nodes: Vec::new() }
    }

    #[test]
    fn each_operation_changes_its_place() {
        let mut v = base();
        let row = TableRow { id: "r".into(), cells: vec!["x".into()] };
        apply(&mut v, &patch(vec![
            Op::Replace { at: vec![0], node: text("A") },
            Op::Insert { at: vec![1, 2], node: text("d") },
            Op::Remove { at: vec![1, 0] },
            Op::Append { id: "out".into(), lines: vec!["2".into()], rows: Vec::new(), items: Vec::new(), nodes: Vec::new() },
            Op::Append { id: "t".into(), lines: Vec::new(), rows: vec![row.clone()], items: Vec::new(), nodes: Vec::new() },
            Op::Append { id: "l".into(), lines: Vec::new(), rows: Vec::new(), items: vec![item("i", "I")], nodes: Vec::new() },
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
        let rows = Op::Append { id: "out".into(), lines: Vec::new(), rows: vec![TableRow::default()], items: Vec::new(), nodes: Vec::new() };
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

        let big = "x".repeat(2 << 20);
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
    fn inserts_cannot_nest_without_end() {
        let mut v = view([column([])]);
        v.rev = Some(1);
        let mut at = vec![0, 0];
        let refused = (0..1_000).any(|_| {
            let op = Op::Insert { at: at.clone(), node: column([]) };
            at.push(0);
            let ok = apply(&mut v, &Patch { base: 1, rev: 1, patch: vec![op] }).is_ok();
            !ok
        });
        assert!(refused && at.len() <= 20, "{}", at.len());
    }

    #[test]
    fn a_patch_has_a_bounded_number_of_operations() {
        let mut v = view([text("a")]);
        v.rev = Some(1);
        let ops = |n| patch(vec![Op::Replace { at: vec![0], node: text("b") }; n]);
        assert!(apply(&mut v.clone(), &ops(MAX_OPS)).is_ok() && apply(&mut v, &ops(MAX_OPS + 1)).is_err());

        let many = |t: &str| view((0..=MAX_OPS).map(|_| text(t)));
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(many("a long enough text that replacing all is still shorter")));
        assert_eq!(receive(&mut held, &panel.update(many("b"))), usize::MAX);
    }

    #[test]
    fn a_full_log_still_fits_a_whole_view() {
        let line = format!("\u{1b}[32m{}", "x".repeat(500));
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(view([log("out", std::iter::repeat_n(line.as_str(), 10_000))])));
        assert!(held.to_json().len() < 4 << 20);
    }

    fn event(name: &str, values: &[(&str, &str)]) -> Event {
        Event { event: name.into(), values: values.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), ..Event::default() }
    }

    /// The IDE's side: a whole view, or the patch applied to the one it holds.
    fn receive(held: &mut View, sent: &str) -> usize {
        match serde_json::from_str::<Patch>(sent) {
            Ok(p) => {
                apply(held, &p).unwrap();
                p.patch.len()
            }
            Err(_) => {
                *held = serde_json::from_str(sent).unwrap();
                usize::MAX
            }
        }
    }

    fn shown(n: usize, extra: bool) -> View {
        let mut inner = vec![text("kept"), text(format!("count {n}"))];
        inner.extend(extra.then(|| text("more")));
        view([heading("A long enough heading that a patch is shorter than the whole"), column(inner), log("out", ["a line that is long enough to weigh something"])])
    }

    #[test]
    fn applying_the_answer_gives_the_view() {
        let (mut panel, mut held) = (Panel::new(), View::default());
        assert_eq!(receive(&mut held, &panel.answer(shown(0, false), &event("open", &[]))), usize::MAX);
        for (n, extra) in [(0, true), (1, true), (1, false)] {
            assert!(receive(&mut held, &panel.answer(shown(n, extra), &event("click", &[]))) <= 2);
            assert_eq!(held.items, shown(n, extra).items);
        }
    }

    #[test]
    fn open_answers_a_whole_view() {
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(shown(0, false)));
        let before = held.rev;
        assert_eq!(receive(&mut held, &panel.answer(shown(0, false), &event("open", &[]))), usize::MAX);
        assert!(held.rev > before, "a revision is never used twice");
    }

    #[test]
    fn one_text_is_one_operation() {
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(shown(0, false)));
        assert_eq!(receive(&mut held, &panel.update(shown(1, false))), 1);
    }

    #[test]
    fn a_secret_cleared_again_is_sent_again() {
        let mut panel = Panel::new();
        let shown = || view([input("t").secret().value(""), text("x".repeat(500))]);
        panel.answer(shown(), &event("open", &[]));
        let sent = panel.answer(shown(), &event("change", &[]));
        assert!(sent.contains(r#""op":"replace""#), "{sent}");
    }

    #[test]
    fn a_state_given_again_is_sent_again() {
        let form = || view([heading("A long enough heading that a patch is shorter than the whole view"), input("q").value("")]);
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.answer(form(), &event("open", &[])));
        assert_eq!(receive(&mut held, &panel.answer(form(), &event("click", &[("q", "")]))), 0);
        assert_eq!(receive(&mut held, &panel.answer(form(), &event("click", &[("q", "typed")]))), 1);
    }

    #[test]
    fn append_keeps_the_copy() {
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(shown(0, false)));
        assert_eq!(receive(&mut held, &panel.append("out", ["b".to_string()])), 1);
        let same = view([heading("A long enough heading that a patch is shorter than the whole"), column([text("kept"), text("count 0")]), log("out", ["a line that is long enough to weigh something", "b"])]);
        assert_eq!(receive(&mut held, &panel.update(same)), 0);
    }

    #[test]
    fn a_bigger_patch_is_sent_whole() {
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.update(view([text("a"), text("b")])));
        assert_eq!(receive(&mut held, &panel.update(view([text("c"), text("d")]))), usize::MAX);
    }

    #[test]
    fn paths_go_through_the_new_containers() {
        let make = |a: &str, row: &str| view([collapsible("c", "t", [text(a)]), virtual_list("v", 28., [text(row)])]);
        let mut v = make("a", "0");
        v.rev = Some(1);
        apply(&mut v, &patch(vec![
            Op::Replace { at: vec![0, 0], node: text("A") },
            Op::Replace { at: vec![1, 0], node: text("Z") },
            Op::Append { id: "v".into(), lines: Vec::new(), rows: Vec::new(), items: Vec::new(), nodes: vec![text("1")] },
        ]))
        .unwrap();
        assert_eq!(v.items, [collapsible("c", "t", [text("A")]), virtual_list("v", 28., [text("Z"), text("1")])]);
    }

    #[test]
    fn appended_rows_are_bounded_in_depth() {
        let mut v = view([virtual_list("v", 28., [])]);
        v.rev = Some(1);
        let deep = (0..20).fold(text("x"), |n, _| column([n]));
        let op = Op::Append { id: "v".into(), lines: Vec::new(), rows: Vec::new(), items: Vec::new(), nodes: vec![deep] };
        assert!(apply(&mut v, &patch(vec![op])).is_err());
    }

    #[test]
    fn chained_appends_cannot_nest_without_end() {
        let mut v = view([virtual_list("v0", 28., [])]);
        v.rev = Some(1);
        // Each list goes into the one the last operation added: every node alone is shallow.
        let ops = (0..1_000).map(|i| Op::Append { id: format!("v{i}"), lines: Vec::new(), rows: Vec::new(), items: Vec::new(), nodes: vec![virtual_list(format!("v{}", i + 1), 28., [])] });
        // A row is not searched: the second operation already finds no `v1`.
        assert_eq!(apply(&mut v, &patch(ops.collect())), Err("append: id"));
    }

    #[test]
    fn a_patch_moves_a_bounded_number_of_elements() {
        let mut v = view([virtual_list("v", 28., (0..1_000).map(|_| text("r")))]);
        v.rev = Some(1);
        let at_the_top = patch(vec![Op::Insert { at: vec![0, 0], node: text("x") }; MAX_OPS]);
        assert_eq!(apply(&mut v.clone(), &at_the_top), Err("patch: too much to move"));
        // At the end nothing moves: what `Panel` sends is never refused for this.
        let at_the_end = patch((0..MAX_OPS).map(|i| Op::Insert { at: vec![0, 1_000 + i], node: text("x") }).collect());
        assert!(apply(&mut v, &at_the_end).is_ok());
    }

    #[test]
    fn panel_sends_only_the_changed_row() {
        let make = |changed: &str| view([virtual_list("v", 28., (0..100).map(|i| text(if i == 7 { changed.to_string() } else { i.to_string() })))]);
        let mut panel = Panel::new();
        panel.answer(make("a"), &event("open", &[]));
        let sent = panel.update(make("b"));
        assert!(sent.contains(r#""op":"replace","at":[0,7]"#) && sent.len() < 200, "{sent}");
    }

    #[test]
    fn an_open_dialog_the_user_closed_is_sent_again() {
        let make = || view([heading("A long enough heading that a patch is shorter than the whole view"), dialog("d", "t", [text("x")]).open(true)]);
        let (mut panel, mut held) = (Panel::new(), View::default());
        receive(&mut held, &panel.answer(make(), &event("open", &[])));
        assert_eq!(receive(&mut held, &panel.answer(make(), &event("click", &[("d", "true")]))), 0);
        assert_eq!(receive(&mut held, &panel.answer(make(), &event("click", &[("d", "false")]))), 1);
    }

    #[test]
    fn a_log_in_a_dialog_is_trimmed() {
        let mut v = view([dialog("d", "t", [log("out", [])])]);
        if let Node::Log { lines, .. } = &mut v.items[0].items_mut().unwrap()[0] {
            *lines = vec!["x".into(); 10_005];
        }
        trim_logs(&mut v);
        let Node::Log { lines, .. } = &v.items[0].items()[0] else { unreachable!() };
        assert_eq!(lines.len(), 10_000);
    }

    #[test]
    fn a_patch_is_read_back() {
        let sent = r#"{"base":1,"rev":2,"patch":[{"op":"append","id":"out","lines":["x"]},{"op":"remove","at":[0]}]}"#;
        let read: Patch = serde_json::from_str(sent).unwrap();
        assert_eq!(serde_json::to_string(&read).unwrap(), sent);
    }
}
