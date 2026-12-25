//! A panel as the app draws it: the view a plugin answers to `on-panel-message` or sends with `post-to-panel`, and
//! the events the IDE sends back. The elements are `absinthe_plugin_ui`'s; here is what guards them: the input is
//! untrusted, parsed with limits, only these nodes exist.

use absinthe_i18n::tr;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;

pub use absinthe_plugin_ui::{Bound, Keep, MenuEntry, Span, only_logs, MAX_DEPTH, apply, given, trim_logs, Patch, Op, Choice, Context, Div, Item, Length, Node, Shape, Style, TableRow, TreeItem, View, ChartKind, Series};
use sha2::{Digest, Sha256};

/// Past this many rows, a list, a table or a tree only builds those in sight (the app draws it so).
pub const LONG: usize = 200;
/// Elements, list and table entries, options and shapes of one view that are drawn whole.
const MAX_DRAWN: usize = 5_000;
/// The same with the entries and cells of the long lists, tables and trees.
const MAX_NODES: usize = 50_000;
/// What a long element or a log counts as drawn: the rows in sight.
const IN_SIGHT: usize = 50;
/// The view's JSON, pictures included.
const MAX_BYTES: usize = 4 << 20;
const MAX_CANVAS: f32 = 8_000.;
/// Entries of one menu, its submenus included.
const MAX_ENTRIES: usize = 100;
const MAX_SPANS: usize = 1_000;
/// The bytes of an editor's text, and of each side of a diff; a patch holds both.
pub const MAX_CODE: usize = 256 << 10;
/// The editors, and the diffs, of a view: each is a whole editor.
const MAX_EDITORS: usize = 4;
/// The labels of a chart.
const MAX_POINTS: usize = 500;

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
    /// The closing of a popover or a dialog: its answer may open nothing.
    pub closes: bool,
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

    /// The only events that take what was typed in secret fields to the plugin: the user's click or Enter.
    pub fn carries_secrets(&self) -> bool {
        matches!(self.name, "click" | "submit")
    }

    pub fn closing(mut self) -> Self {
        self.closes = true;
        self
    }

    /// Something the user did, closing apart: its answer may open a popover or a dialog.
    pub fn gesture(&self) -> bool {
        !self.closes && (self.by_user() || matches!(self.name, "change" | "key"))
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

/// `event` to wait after those of `queue`: what a later one makes useless goes.
pub fn enqueue(queue: &mut VecDeque<Event>, event: Event) {
    // Enter and leave alternate: a waiting one and the one after it cancel out, wherever it waits. Else a pointer
    // sweeping boxes would pile up events without end.
    if event.name == "hover"
        && let Some(i) = queue.iter().position(|e| e.name == "hover" && e.id == event.id)
    {
        queue.remove(i);
        return;
    }
    match queue.back_mut() {
        Some(last) if last.superseded_by(&event) => *last = event,
        _ => queue.push_back(event),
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

fn tree_size(items: &[TreeItem], depth: usize) -> Result<usize, String> {
    if depth > MAX_DEPTH {
        return Err(tr!("rs.plugins.view.too_deep").into());
    }
    items.iter().try_fold(0, |total, i| Ok(total + 1 + tree_size(&i.children, depth + 1)?))
}

/// The rows a tree shows: what its open branches hold.
fn shown_rows(items: &[TreeItem]) -> usize {
    items.iter().map(|i| 1 + if i.open { shown_rows(&i.children) } else { 0 }).sum()
}

/// What an element is within: some may not hold others.
#[derive(Clone, Copy, Default)]
struct Within {
    /// A popover or a dialog: neither holds another.
    floating: bool,
    /// A row of a virtual list: nothing that keeps a state of its own.
    row: bool,
}

fn entries(list: &[MenuEntry], left: &mut usize) -> bool {
    list.iter().all(|e| {
        let fits = *left > 0 && (e.separator || (!e.id.is_empty() && !e.label.is_empty()));
        *left = left.saturating_sub(1);
        fits && entries(&e.entries, left)
    })
}

fn check(nodes: &[Node], depth: usize, within: Within, total: &mut usize, drawn: &mut usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(tr!("rs.plugins.view.too_deep").into());
    }
    let bad = |what: &str| Err(tr!("rs.plugins.view.invalid_view", e = what));
    for n in nodes {
        if within.row && !matches!(n, Node::Div(_) | Node::Row { .. } | Node::Column { .. } | Node::Text { .. } | Node::Heading { .. } | Node::Rich { .. } | Node::Badge { .. } | Node::Icon { .. } | Node::Button { .. } | Node::Checkbox { .. } | Node::Switch { .. } | Node::Progress { .. } | Node::Menu { .. } | Node::Spacer | Node::Separator) {
            return bad("virtual: this element cannot be in a row");
        }
        // What it holds, and what of it is built at once.
        let whole = |held: usize| (held, held);
        let long = |held: usize, rows: usize| (held, if rows > LONG { IN_SIGHT } else { held });
        let (held, built) = match n {
            Node::List { items, .. } => long(items.len(), items.len()),
            // Every row draws every column, the cells it left out too.
            Node::Table { columns, rows, .. } => {
                let cells: usize = rows.iter().map(|r| 1 + r.cells.len().max(columns.len())).sum();
                long(columns.len() + cells, rows.len())
            }
            Node::Tree { items, .. } => {
                let held = tree_size(items, depth)?;
                let shown = shown_rows(items);
                (held, if shown > LONG { IN_SIGHT } else { shown })
            }
            Node::Radio { options, .. } | Node::Select { options, .. } | Node::Tabs { options, .. } | Node::Combobox { options, .. } => whole(options.len()),
            Node::Canvas { shapes, .. } => whole(shapes.iter().map(|s| if let Shape::Path { points, .. } = s { points.len() } else { 1 }).sum::<usize>()),
            // Full from the start: lines added in place (`Resync::take`) then never raise the count.
            Node::Log { .. } => (0, IN_SIGHT),
            Node::Rich { spans, .. } => whole(spans.len()),
            Node::Menu { entries: list, .. } => {
                let mut left = MAX_ENTRIES;
                if !entries(list, &mut left) {
                    return bad("menu: 100 entries at most, each with an id and a label");
                }
                // The entries are built when it opens; the button always.
                (MAX_ENTRIES - left, 1)
            }
            Node::Popover { .. } => (1, 1),
            Node::Chart { labels, series, .. } => whole(labels.len().saturating_mul(series.len())),
            Node::Dialog { trigger, .. } => whole(trigger.is_some() as usize),
            _ => (0, 0),
        };
        *total = total.saturating_add(1 + held);
        *drawn = drawn.saturating_add(1 + built);
        if *total > MAX_NODES || *drawn > MAX_DRAWN {
            return Err(tr!("rs.plugins.view.too_many_elements").into());
        }
        let button = |trigger: &Node| matches!(trigger, Node::Button { .. });
        match n {
            Node::Slider { min, max, step, .. } if !(min.is_finite() && max.is_finite() && min < max && step.is_none_or(|s| s > 0.)) => return bad("slider: min < max, step > 0"),
            Node::Canvas { width, height, .. } if !(*width > 0. && *height > 0. && *width <= MAX_CANVAS && *height <= MAX_CANVAS) => return bad("canvas: width, height"),
            Node::Virtual { row_height, .. } if !(16. ..=400.).contains(row_height) => return bad("virtual: row_height from 16 to 400"),
            Node::Rich { spans, .. } if spans.len() > MAX_SPANS => return bad("rich: 1,000 spans at most"),
            Node::Popover { trigger, .. } | Node::Menu { trigger, .. } if !button(trigger) => return bad("trigger: a button"),
            Node::Dialog { trigger: Some(trigger), .. } if !button(trigger) => return bad("trigger: a button"),
            Node::Popover { .. } | Node::Dialog { .. } if within.floating => return bad("popover, dialog: not inside one another"),
            // One line, hidden: nothing may send it as it is typed, nor give it but to empty it.
            Node::Input { secret: true, value, change, lines, fill, .. } if value.as_ref().is_some_and(|v| !v.is_empty()) || *change || *fill || lines.is_some_and(|l| l > 1) => return bad("secret: one line, no value but \"\", no change"),
            Node::Number { value, min, max, step, .. } if !number_is_sound(value.as_deref(), min.as_ref(), max.as_ref(), *step) => return bad("number: min < max, step > 0, a number"),
            Node::Date { value, min, max, .. } if !date_is_sound(value.as_deref(), min.as_ref(), max.as_ref()) => return bad("date: YYYY-MM-DD, min <= max"),
            Node::Color { value: Some(v), .. } if !(v.is_empty() || v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit())) => return bad("color: #rrggbb"),
            Node::Chart { kind, labels, series, height, .. } if !chart_is_sound(*kind, labels.len(), series, *height) => return bad("chart: 1 to 5 series (1 for bar, pie, donut), one value per label, 500 labels, |value| <= 1e15, pie >= 0, height 80 to 600"),
            Node::Editor { value, height, .. } if value.as_ref().is_some_and(|v| v.len() > MAX_CODE) || !code_height(*height) => return bad("editor: 256 KiB at most, height 80 to 800"),
            Node::Diff { before, after, patch, height, .. } if !diff_is_sound(before.as_deref(), after.as_deref(), patch.as_deref()) || !code_height(*height) => return bad("diff: before and after (256 KiB each), or patch (512 KiB), height 80 to 800"),
            // An event names its element.
            Node::Div(d) if d.id.is_none() && (d.click || d.drop || d.on_hover || d.on_focus || !d.keys.is_empty() || !d.menu.is_empty()) => return bad("div: id"),
            _ => {}
        }
        match n {
            // Only the rows in sight are built: each row counts whole in `total`, the largest fifty times in `drawn`.
            Node::Virtual { rows, .. } => {
                let mut largest = 0;
                for row in rows {
                    let (mut held, mut built) = (0, 0);
                    check(std::slice::from_ref(row), depth + 1, Within { row: true, ..within }, &mut held, &mut built)?;
                    *total = total.saturating_add(held);
                    largest = largest.max(built);
                }
                *drawn = drawn.saturating_add(rows.len().min(IN_SIGHT).saturating_mul(largest));
                if *total > MAX_NODES || *drawn > MAX_DRAWN {
                    return Err(tr!("rs.plugins.view.too_many_elements").into());
                }
            }
            Node::Popover { .. } | Node::Dialog { .. } => check(n.items(), depth + 1, Within { floating: true, ..within }, total, drawn)?,
            _ => check(n.items(), depth + 1, within, total, drawn)?,
        }
    }
    Ok(())
}

/// A bound of a number: absent, or a finite one.
fn number_bound(b: Option<&Bound>) -> Option<Option<f64>> {
    match b {
        None => Some(None),
        Some(Bound::Number(v)) if v.is_finite() => Some(Some(*v)),
        Some(_) => None,
    }
}

fn number_is_sound(value: Option<&str>, min: Option<&Bound>, max: Option<&Bound>, step: Option<f32>) -> bool {
    let (Some(min), Some(max)) = (number_bound(min), number_bound(max)) else { return false };
    min.zip(max).is_none_or(|(a, b)| a < b)
        && step.is_none_or(|s| s.is_finite() && s > 0.)
        && value.is_none_or(|v| v.is_empty() || v.parse::<f64>().is_ok_and(f64::is_finite))
}

fn day(text: &str) -> Option<jiff::civil::Date> {
    (text.len() == 10).then(|| text.parse().ok()).flatten()
}

fn date_is_sound(value: Option<&str>, min: Option<&Bound>, max: Option<&Bound>) -> bool {
    let bound = |b: Option<&Bound>| match b {
        None => Some(None),
        Some(Bound::Date(d)) => day(d).map(Some),
        Some(Bound::Number(_)) => None,
    };
    let (Some(min), Some(max)) = (bound(min), bound(max)) else { return false };
    min.zip(max).is_none_or(|(a, b)| a <= b) && value.is_none_or(|v| v.is_empty() || day(v).is_some())
}

fn chart_is_sound(kind: ChartKind, labels: usize, series: &[Series], height: Option<f32>) -> bool {
    let several = matches!(kind, ChartKind::Line | ChartKind::Area);
    let slices = matches!(kind, ChartKind::Pie | ChartKind::Donut);
    (1..=if several { 5 } else { 1 }).contains(&series.len())
        && labels <= MAX_POINTS
        // Past this the axis arithmetic loses its meaning.
        && series.iter().all(|s| s.values.len() == labels && s.values.iter().all(|v| v.abs() <= 1e15 && (!slices || *v >= 0.)))
        && height.is_none_or(|h| (80. ..=600.).contains(&h))
}

fn code_height(height: Option<f32>) -> bool {
    height.is_none_or(|h| (80. ..=800.).contains(&h))
}

fn diff_is_sound(before: Option<&str>, after: Option<&str>, patch: Option<&str>) -> bool {
    match (before, after, patch) {
        (Some(a), Some(b), None) => a.len() <= MAX_CODE && b.len() <= MAX_CODE,
        (None, None, Some(p)) => p.len() <= 2 * MAX_CODE,
        _ => false,
    }
}

/// Every id of the view, triggers and rows included: how many elements carry it, and whether one is a secret.
fn ids<'a>(nodes: &'a [Node], found: &mut HashMap<&'a str, (usize, bool)>) {
    for n in nodes {
        if let Some(id) = n.ident() {
            let entry = found.entry(id).or_default();
            entry.0 += 1;
            entry.1 |= matches!(n.keeps(), Some((_, Keep::Secret)));
        }
        if let Node::Popover { trigger, .. } | Node::Menu { trigger, .. } | Node::Dialog { trigger: Some(trigger), .. } = n {
            ids(std::slice::from_ref(&**trigger), found);
        }
        ids(n.items(), found);
    }
}

/// The limits, then what only the whole view tells: a secret's id is its own.
fn check_view(items: &[Node]) -> Result<(), String> {
    check(items, 0, Within::default(), &mut 0, &mut 0)?;
    let mut contexts_fit = true;
    walk(items, &mut |n| {
        let mut fits = |list: &[MenuEntry]| contexts_fit &= entries(list, &mut { MAX_ENTRIES });
        match n {
            Node::Div(d) => fits(&d.context),
            Node::List { items, .. } => items.iter().for_each(|i| fits(&i.context)),
            _ => {}
        }
    });
    if !contexts_fit {
        return Err(tr!("rs.plugins.view.invalid_view", e = "context: 100 entries at most, each with an id and a label").into());
    }
    let (mut editors, mut diffs) = (0, 0);
    walk(items, &mut |n| match n {
        Node::Editor { .. } => editors += 1,
        Node::Diff { .. } => diffs += 1,
        _ => {}
    });
    if editors > MAX_EDITORS || diffs > MAX_EDITORS {
        return Err(tr!("rs.plugins.view.invalid_view", e = "editor, diff: 4 of each at most").into());
    }
    let mut found = HashMap::new();
    ids(items, &mut found);
    if found.values().any(|(count, secret)| *secret && *count > 1) {
        return Err(tr!("rs.plugins.view.invalid_view", e = "secret: its id is used twice").into());
    }
    Ok(())
}

/// The ids of the view's secret fields.
pub fn secret_ids(items: &[Node]) -> HashSet<&str> {
    let mut found = HashSet::new();
    walk(items, &mut |n| {
        if let Some((id, Keep::Secret)) = n.keeps() {
            found.insert(id);
        }
    });
    found
}

/// What was typed in a number field, as the plugin gets it: a `.` for the decimals, within the bounds, `""` when it
/// is not a number.
pub fn number_value(text: &str, min: Option<f64>, max: Option<f64>) -> String {
    let text = text.trim().replace(',', ".");
    match text.parse::<f64>() {
        Ok(v) if v.is_finite() => match (min, max) {
            (Some(min), _) if v < min => min.to_string(),
            (_, Some(max)) if v > max => max.to_string(),
            // As typed: a long integer keeps its digits.
            _ => text,
        },
        _ => String::new(),
    }
}

/// [`number_value`] over every number field of the view: a click does not wait for the field to be left.
pub fn clamp_numbers(items: &[Node], values: &mut BTreeMap<String, String>) {
    walk(items, &mut |n| {
        if let Node::Number { id, min, max, .. } = n
            && let Some(value) = values.get_mut(id)
        {
            *value = number_value(value, number_bound(min.as_ref()).flatten(), number_bound(max.as_ref()).flatten());
        }
    });
}

pub fn parse(json: &str) -> Result<View, String> {
    if json.len() > MAX_BYTES {
        return Err(tr!("rs.plugins.view.too_many_elements").into());
    }
    let mut view: View = serde_json::from_str(json).map_err(|e| tr!("rs.plugins.view.invalid_view", e = e))?;
    trim_logs(&mut view);
    check_view(&view.items)?;
    check_view(&view.header)?;
    if view.header.len() > 4 || view.header.iter().any(|n| !matches!(n, Node::Button { .. } | Node::Menu { .. })) {
        return Err(tr!("rs.plugins.view.invalid_view", e = "header: 4 buttons or menus at most").into());
    }
    Ok(view)
}

/// The length of `value` as JSON, without writing it.
fn json_len(value: &impl serde::Serialize) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

/// What a message of a plugin makes of the panel's view.
pub struct Received {
    pub view: View,
    /// The nodes this message brought: only their states replace the kept ones.
    pub brought: Vec<Node>,
    /// A whole view, not a partial update.
    pub whole: bool,
}

#[derive(Debug)]
pub enum Refused {
    /// An update that does not fit the view: ask the plugin for a whole one.
    Resync(String),
    Invalid(String),
}

/// A whole view, or a [`Patch`] onto `current`; the result passes the same checks either way.
pub fn receive(current: &View, json: &str) -> Result<Received, Refused> {
    #[derive(serde::Deserialize)]
    struct Probe {
        patch: Option<serde::de::IgnoredAny>,
    }
    let update = json.len() <= MAX_BYTES && serde_json::from_str::<Probe>(json).is_ok_and(|p| p.patch.is_some());
    if !update {
        let view = parse(json).map_err(Refused::Invalid)?;
        return Ok(Received { brought: view.items.clone(), view, whole: true });
    }
    let refused = |e: &dyn std::fmt::Display| Refused::Resync(tr!("rs.plugins.view.invalid_view", e = e).into());
    let patch: Patch = serde_json::from_str(json).map_err(|e| refused(&e))?;
    let mut view = current.clone();
    apply(&mut view, &patch).map_err(|e| refused(&e))?;
    check_view(&view.items).map_err(Refused::Resync)?;
    // Updates one after the other must not build what no message could carry; the logs have their own budget.
    let mut logs = 0;
    walk(&view.items, &mut |n| {
        if let Node::Log { lines, .. } = n {
            logs += json_len(lines);
        }
    });
    if json_len(&view) - logs > MAX_BYTES {
        return Err(Refused::Resync(tr!("rs.plugins.view.too_many_elements").into()));
    }
    let brought = patch.patch.into_iter().filter_map(|op| match op {
        Op::Replace { node, .. } | Op::Insert { node, .. } => Some(node),
        _ => None,
    });
    Ok(Received { brought: brought.collect(), view, whole: false })
}

/// What to do with a message of a plugin for its panel.
pub enum Outcome {
    /// A new view.
    Show(Box<Received>),
    /// Lines added to logs of the view, where it is.
    Appended,
    /// It does not fit: ask for the whole view. The text goes to the plugin's journal.
    Ask(String),
    /// It does not fit either, and the whole view is already asked for.
    Drop,
    /// `shown` in the panel, `logged` in the journal.
    Error { shown: String, logged: String },
}

/// A panel's way back when an update does not fit: one `open` at a time.
#[derive(Default)]
pub struct Resync {
    asking: bool,
}

impl Resync {
    /// An `open` is on its way to the plugin.
    pub fn asked(&mut self) {
        self.asking = true;
    }

    /// The `open` was answered without a view: the next update that does not fit asks again.
    pub fn answered(&mut self) {
        self.asking = false;
    }

    /// `json` onto `view`; `answers_open`: it is what the plugin answered to `open`.
    pub fn take(&mut self, view: &mut View, json: &str, answers_open: bool) -> Outcome {
        // A console adds its lines one message at a time: no copy of the view, no weighing of it.
        if json.len() <= MAX_BYTES && serde_json::from_str::<Patch>(json).is_ok_and(|p| only_logs(view, &p) && apply(view, &p).is_ok()) {
            return Outcome::Appended;
        }
        let asked = self.asking;
        if answers_open {
            self.asking = false;
        }
        match receive(view, json) {
            Ok(received) => {
                self.asking &= !received.whole;
                Outcome::Show(Box::new(received))
            }
            Err(Refused::Invalid(e)) => {
                self.asking = false;
                Outcome::Error { shown: e.clone(), logged: e }
            }
            Err(Refused::Resync(e)) if answers_open => Outcome::Error { shown: tr!("rs.plugins.view.out_of_step").into(), logged: e },
            Err(Refused::Resync(_)) if asked => Outcome::Drop,
            Err(Refused::Resync(e)) => {
                self.asking = true;
                Outcome::Ask(e)
            }
        }
    }
}

/// Every node of `nodes`, depth first.
pub fn walk<'a>(nodes: &'a [Node], each: &mut impl FnMut(&'a Node)) {
    for n in nodes {
        each(n);
        walk(n.items(), each);
    }
}

/// What was typed after the event this answers (its `change` still waits in `queue`) stays, whatever the view gave:
/// else a slow answer would take the text back, and the cursor with it.
pub fn keep_newer(queue: &VecDeque<Event>, before: &BTreeMap<String, String>, kept: &mut BTreeMap<String, String>) {
    for e in queue.iter().filter(|e| e.name == "change") {
        // Only what `settle` left there: a field that became secret is gone from `kept`, and must not come back to disk.
        if let (Some(value), Some(slot)) = (before.get(&e.id), kept.get_mut(&e.id)) {
            slot.clone_from(value);
        }
    }
}

/// The states the view gives replace the kept ones; a component without one keeps its own. Whether a popover or a
/// dialog is open goes to `shown`, never kept on disk, and opens only if `gesture`: the answer to what the user did.
/// A secret field's text is in `secrets` alone: an id that becomes one leaves `kept`, and the other way round.
/// Returns the ids whose kept state the view gave.
pub fn settle(nodes: &[Node], kept: &mut BTreeMap<String, String>, secrets: &mut BTreeMap<String, String>, shown: &mut BTreeMap<String, String>, gesture: bool) -> HashSet<String> {
    let mut gave = HashSet::new();
    walk(nodes, &mut |n| {
        let Some((id, keep)) = n.keeps() else { return };
        let state = given(n).map(|(_, state)| state);
        match keep {
            Keep::Secret => {
                kept.remove(id);
                if state.is_some_and(|s| s.is_empty()) {
                    secrets.remove(id);
                }
            }
            Keep::Disk => {
                secrets.remove(id);
                if let Some(state) = state {
                    kept.insert(id.to_string(), state);
                    gave.insert(id.to_string());
                }
            }
            Keep::Memory => {
                if let Some(state) = state.filter(|s| gesture || s == "false") {
                    shown.insert(id.to_string(), state);
                }
            }
        }
    });
    gave
}

#[cfg(test)]
mod tests {
    use super::{context, enqueue, number_value, parse, receive, settle, walk, Event, Node, Outcome, Refused, Resync, View};
    use std::collections::{BTreeMap, VecDeque};
    use std::path::Path;

    #[test]
    fn a_late_answer_does_not_take_back_what_was_typed_since() {
        let map = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
        // "ab" was sent; "abc" is waiting its turn when the answer to "ab" arrives.
        let queue = VecDeque::from([Event::new("change", "typed"), Event::new("click", "other")]);
        let before = map(&[("typed", "abc"), ("other", "x")]);
        let mut kept = map(&[("typed", "ab"), ("other", "given")]);
        super::keep_newer(&queue, &before, &mut kept);
        assert_eq!(kept, map(&[("typed", "abc"), ("other", "given")]));
        // A field that became secret meanwhile: `settle` dropped its text, and it stays dropped.
        let mut kept = BTreeMap::new();
        super::keep_newer(&queue, &before, &mut kept);
        assert!(kept.is_empty(), "{kept:?}");
    }

    #[test]
    fn settle_says_which_states_the_view_gave() {
        let view = parse(r#"{"items":[{"type":"number","id":"a","value":"5"},{"type":"number","id":"b"}]}"#).unwrap();
        let mut kept = [("a".to_string(), "5".to_string()), ("b".to_string(), "80".to_string())].into();
        let gave = settle(&view.items, &mut kept, &mut Default::default(), &mut Default::default(), false);
        // `a` is the plugin's, even unchanged; `b` is what the user typed, which the plugin was never told.
        assert_eq!(gave.into_iter().collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn the_assembled_components_pass_the_guard() {
        use absinthe_plugin_ui::*;
        let levels = || [choice("a", "A"), choice("b", "B")];
        let built = view([
            card("T", [alert(Tone::Info, "i"), alert(Tone::Success, "s"), alert(Tone::Warning, "w"), alert(Tone::Danger, "d")], [button("ok", "OK")]),
            toolbar([button("x", "").icon("trash"), separator()]),
            accordion([collapsible("c", "C", [text("t")])]),
            breadcrumb("crumbs", levels()),
            pagination("pages", 2, 3),
            steps("steps", levels(), "a"),
            form([("Token", input("token").secret())], button("send", "Send")),
        ]);
        parse(&built.to_json()).unwrap();
    }

    #[test]
    fn a_chart_is_bounded() {
        use absinthe_plugin_ui::*;
        let ok = |n: Node| parse(&view([n]).to_json()).is_ok();
        let many = |n: usize| (0..n).map(|i| series(i.to_string(), [1.])).collect::<Vec<_>>();
        let one = |kind, values: [f64; 2]| chart(kind, ["a", "b"], [series("s", values)]);
        assert!(ok(chart(ChartKind::Area, ["a"], many(5))) && ok(one(ChartKind::Bar, [-1., 1.])) && ok(one(ChartKind::Pie, [0., 0.])));
        assert!(ok(chart(ChartKind::Line, Vec::<String>::new(), [series("s", [])])));
        assert!(!ok(chart(ChartKind::Line, ["a"], many(6))) && !ok(chart(ChartKind::Line, ["a"], many(0))));
        assert!(!ok(chart(ChartKind::Bar, ["a"], many(2))) && !ok(chart(ChartKind::Donut, ["a"], many(2))));
        assert!(!ok(chart(ChartKind::Line, ["a", "b"], [series("s", [1.])])));
        assert!(!ok(one(ChartKind::Pie, [-1., 1.])) && !ok(one(ChartKind::Line, [1e16, 0.])));
        assert!(!ok(one(ChartKind::Line, [1., 2.]).height(10.)) && !ok(one(ChartKind::Line, [1., 2.]).height(900.)));
        let long = |n: usize| chart(ChartKind::Line, (0..n).map(|i| i.to_string()), [series("s", vec![1.; n])]);
        assert!(ok(long(500)) && !ok(long(501)));
    }

    #[test]
    fn a_header_holds_buttons_and_menus_and_context_menus_are_bounded() {
        use absinthe_plugin_ui::*;
        let ok = |v: View| parse(&v.to_json()).is_ok();
        assert!(ok(view([text("x")]).header([button("r", "").icon("refresh"), menu("m", button("mb", "M"), [entry("a", "A")])])));
        assert!(!ok(view([]).header([text("x")])));
        assert!(!ok(view([]).header((0..5).map(|i| button(i.to_string(), "b")))));
        let entries = |n: usize| (0..n).map(|i| entry(i.to_string(), "e")).collect::<Vec<_>>();
        assert!(ok(view([list("l", [item("a", "A").context(entries(100))])])));
        assert!(!ok(view([list("l", [item("a", "A").context(entries(101))])])));
        assert!(!ok(view([div().id("d").context(entries(101)).into()])));
    }

    #[test]
    fn code_elements_are_bounded() {
        use absinthe_plugin_ui::*;
        let ok = |n: Vec<Node>| parse(&view(n).to_json()).is_ok();
        let big = |n: usize| "x".repeat(n);
        assert!(ok(vec![editor("e").value(big(256 << 10))]) && !ok(vec![editor("e").value(big((256 << 10) + 1))]));
        assert!(!ok(vec![editor("e").height(10.)]) && !ok(vec![editor("e").height(900.)]));
        let editors = |n: usize| (0..n).map(|i| editor(i.to_string())).collect::<Vec<_>>();
        assert!(ok(editors(4)) && !ok(editors(5)));
        let diffs = |n: usize| (0..n).map(|i| diff(i.to_string(), "a", "b")).collect::<Vec<_>>();
        assert!(ok(diffs(4)) && !ok(diffs(5)));
        assert!(!ok(vec![diff("d", big((256 << 10) + 1), "")]) && !ok(vec![patch_diff("d", big((512 << 10) + 1))]));
        // One way to give it, whole.
        let none = r#"{"items":[{"type":"diff","id":"d"}]}"#;
        let half = r#"{"items":[{"type":"diff","id":"d","before":"a"}]}"#;
        let both = r#"{"items":[{"type":"diff","id":"d","before":"a","after":"b","patch":"p"}]}"#;
        assert!(parse(none).is_err() && parse(half).is_err() && parse(both).is_err());
    }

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

        // One text changed beside 10,000 cells, as the IDE receives it.
        let large = json.replacen(r#""items""#, r#""rev":1,"items""#, 1).replace("1_200", "");
        let cells: Vec<_> = (0..2_500).map(|i| format!(r#"{{"id":"{i}","cells":["row {i}","a","b","c"]}}"#)).collect();
        let large = format!("{}{}]}}]}}", &large[..large.find(r#""rows":["#).unwrap() + 8], cells.join(","));
        let current = receive(&View::default(), &large).unwrap().view;
        let patch = r#"{"base":1,"rev":2,"patch":[{"op":"replace","at":[0],"node":{"type":"text","text":"u"}}]}"#;
        let start = std::time::Instant::now();
        for _ in 0..50 {
            receive(&current, patch).unwrap();
        }
        eprintln!("patch on 10,000 cells: {:?}", start.elapsed() / 50);

        // One line at a time onto a full log.
        let lines = vec![format!(r#""{}""#, "x".repeat(80)); 10_000].join(",");
        let mut view = receive(&View::default(), &format!(r#"{{"rev":1,"items":[{{"type":"log","id":"l","lines":[{lines}]}}]}}"#)).unwrap().view;
        let mut sync = Resync::default();
        let start = std::time::Instant::now();
        for rev in 1..=1_000 {
            let patch = format!(r#"{{"base":{rev},"rev":{},"patch":[{{"op":"append","id":"l","lines":["y"]}}]}}"#, rev + 1);
            match sync.take(&mut view, &patch, false) {
                Outcome::Appended => {}
                Outcome::Show(r) => view = r.view,
                _ => panic!("refused"),
            }
        }
        eprintln!("1,000 lines, one by one: {:?}", start.elapsed());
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
        settle(&view.items, &mut kept, &mut BTreeMap::new(), &mut BTreeMap::new(), false);
        assert_eq!((kept["text"].as_str(), kept["other"].as_str(), kept["c"].as_str()), ("typed", "set", "true"));
        let sent = Event::new("menu", "count").item("a").json(&kept, &context(Path::new("/home/me/proj"), "fr", true));
        let sent: serde_json::Value = serde_json::from_str(&sent).unwrap();
        assert_eq!((sent["event"].as_str(), sent["id"].as_str(), sent["values"]["text"].as_str()), (Some("menu"), Some("count"), Some("typed")));
        assert_eq!((sent["context"]["project"].as_str(), sent["context"]["project_key"].as_str().unwrap().len()), (Some("proj"), 16));
        assert!(!sent.to_string().contains("/home/me"), "the project's path is not told");
    }

    fn shown(json: &str) -> View {
        receive(&View::default(), json).ok().unwrap().view
    }

    #[test]
    fn a_patch_before_any_view_asks_again() {
        assert!(matches!(receive(&View::default(), r#"{"base":1,"rev":2,"patch":[]}"#), Err(Refused::Resync(_))));
        assert!(matches!(receive(&View::default(), r#"{"patch":"no"}"#), Err(Refused::Resync(_))));
        assert!(matches!(receive(&View::default(), "not json"), Err(Refused::Invalid(_))));
    }

    #[test]
    fn a_refused_patch_leaves_the_view() {
        let view = shown(r#"{"rev":1,"items":[{"type":"text","text":"a"}]}"#);
        let bad = r#"{"base":1,"rev":2,"patch":[{"op":"remove","at":[0]},{"op":"remove","at":[5]}]}"#;
        assert!(matches!(receive(&view, bad), Err(Refused::Resync(_))));
        assert_eq!(view.items.len(), 1);
        let good = receive(&view, r#"{"base":1,"rev":2,"patch":[{"op":"remove","at":[0]}]}"#).ok().unwrap();
        assert!(!good.whole && good.view.items.is_empty() && good.view.rev == Some(2));
    }

    #[test]
    fn patches_cannot_pass_the_limits() {
        let view = shown(r#"{"rev":1,"items":[{"type":"list","id":"l","items":[]}]}"#);
        let items = (0..50_001).map(|i| format!(r#"{{"id":"{i}","label":""}}"#)).collect::<Vec<_>>().join(",");
        let patch = format!(r#"{{"base":1,"rev":2,"patch":[{{"op":"append","id":"l","items":[{items}]}}]}}"#);
        assert!(matches!(receive(&view, &patch), Err(Refused::Resync(_))));
    }

    #[test]
    fn updates_cannot_grow_a_view_past_a_message() {
        let mut view = shown(r#"{"rev":1,"items":[{"type":"column","items":[]},{"type":"log","id":"l"}]}"#);
        let text = "x".repeat(1 << 20);
        let refused = (0..10).position(|i| {
            let patch = format!(r#"{{"base":{},"rev":{},"patch":[{{"op":"insert","at":[0,0],"node":{{"type":"text","text":"{text}"}}}}]}}"#, i + 1, i + 2);
            receive(&view, &patch).map(|r| view = r.view).is_err()
        });
        assert_eq!(refused, Some(3));
        // A log's lines have their own budget: control characters that weigh six times more as JSON pass.
        let line = r"".repeat(200_000);
        for i in 0..6 {
            let rev = view.rev.unwrap();
            let patch = format!(r#"{{"base":{rev},"rev":{},"patch":[{{"op":"append","id":"l","lines":["{line}{i}"]}}]}}"#, rev + 1);
            view = receive(&view, &patch).ok().expect("logs").view;
        }
    }

    const WHOLE: &str = r#"{"rev":1,"items":[{"type":"log","id":"l"},{"type":"text","text":"a"}]}"#;
    const STALE: &str = r#"{"base":7,"rev":8,"patch":[]}"#;

    fn take(sync: &mut Resync, view: &mut View, json: &str, answers_open: bool) -> &'static str {
        match sync.take(view, json, answers_open) {
            Outcome::Show(r) => {
                *view = r.view;
                "show"
            }
            Outcome::Appended => "appended",
            Outcome::Ask(_) => "ask",
            Outcome::Drop => "drop",
            Outcome::Error { .. } => "error",
        }
    }

    #[test]
    fn patches_on_their_way_while_asking_are_dropped() {
        let (mut sync, mut view) = (Resync::default(), View::default());
        sync.asked();
        assert_eq!(take(&mut sync, &mut view, STALE, false), "drop");
        assert_eq!(take(&mut sync, &mut view, WHOLE, true), "show");
        assert_eq!(take(&mut sync, &mut view, STALE, false), "ask");
        assert_eq!(take(&mut sync, &mut view, STALE, false), "drop");
        // Only the answer to `open` not fitting is the plugin's fault, said in the user's words.
        let Outcome::Error { shown, logged } = sync.take(&mut view, STALE, true) else { panic!("an error") };
        assert!(!shown.contains("patch") && logged.contains("patch"), "{shown} / {logged}");
    }

    #[test]
    fn a_refused_whole_view_does_not_stop_asking() {
        let (mut sync, mut view) = (Resync::default(), View::default());
        assert_eq!(take(&mut sync, &mut view, WHOLE, false), "show");
        assert_eq!(take(&mut sync, &mut view, STALE, false), "ask");
        assert_eq!(take(&mut sync, &mut view, "not json", true), "error");
        assert_eq!(take(&mut sync, &mut view, STALE, false), "ask");
    }

    #[test]
    fn lines_for_a_log_change_the_view_where_it_is() {
        let (mut sync, mut view) = (Resync::default(), View::default());
        take(&mut sync, &mut view, WHOLE, false);
        let append = r#"{"base":1,"rev":2,"patch":[{"op":"append","id":"l","lines":["x"]}]}"#;
        assert_eq!(take(&mut sync, &mut view, append, false), "appended");
        assert!(matches!(&view.items[0], Node::Log { lines, .. } if lines == &["x"]) && view.rev == Some(2));
        let elsewhere = r#"{"base":2,"rev":3,"patch":[{"op":"append","id":"none","lines":["x"]}]}"#;
        assert_eq!(take(&mut sync, &mut view, elsewhere, false), "ask");
    }

    #[test]
    fn only_what_was_brought_sets_states() {
        let view = shown(r#"{"rev":1,"items":[{"type":"input","id":"q","value":"a"},{"type":"text","text":"t"}]}"#);
        let mut kept = BTreeMap::from([("q".to_string(), "typed".to_string())]);
        let got = receive(&view, r#"{"base":1,"rev":2,"patch":[{"op":"replace","at":[1],"node":{"type":"checkbox","id":"c","checked":true}}]}"#).ok().unwrap();
        settle(&got.brought, &mut kept, &mut BTreeMap::new(), &mut BTreeMap::new(), false);
        assert_eq!((kept["q"].as_str(), kept["c"].as_str()), ("typed", "true"));
    }

    #[test]
    fn what_is_drawn_whole_stays_bounded() {
        let view = |one: String, n: usize| format!(r#"{{"items":[{}]}}"#, (0..n).map(|i| one.replace("ID", &i.to_string())).collect::<Vec<_>>().join(","));
        let leaves = |n: usize| (0..n).map(|i| format!(r#"{{"id":"{i}","label":""}}"#)).collect::<Vec<_>>().join(",");
        // Long by what it holds, short by what it shows: drawn whole, so counted by what it shows.
        let tree = format!(r#"{{"type":"tree","id":"tID","items":[{{"id":"r","label":"","open":true,"children":[{}]}},{{"id":"s","label":"","children":[{}]}}]}}"#, leaves(150), leaves(100));
        assert!(parse(&view(tree.clone(), 20)).is_ok() && parse(&view(tree, 40)).is_err());
        // Two trees of one id were accepted before 1.3 and still are.
        assert!(parse(&view(r#"{"type":"tree","id":"same","items":[]}"#.into(), 2)).is_ok());
        // Each log builds the lines in sight.
        let log = format!(r#"{{"type":"log","id":"lID","lines":[{}]}}"#, vec![r#""""#; 100].join(","));
        assert!(parse(&view(log.clone(), 50)).is_ok() && parse(&view(log, 200)).is_err());
        // Empty ones count the same: lines added in place are not weighed again.
        assert!(parse(&view(r#"{"type":"log","id":"lID"}"#.into(), 200)).is_err());
    }

    fn view_of(items: Vec<Node>) -> Result<View, String> {
        parse(&absinthe_plugin_ui::view(items).to_json())
    }

    #[test]
    fn floating_content_counts_and_cannot_nest() {
        use absinthe_plugin_ui as ui;
        let pop = |items: Vec<Node>| ui::popover("p", ui::button("b", "B"), items);
        let dia = |items: Vec<Node>| ui::dialog("d", "D", items);
        assert!(view_of(vec![pop(vec![ui::text("x"); 5_001])]).is_err());
        assert!(view_of(vec![dia(vec![ui::column([pop(vec![])])])]).is_err());
        assert!(view_of(vec![pop(vec![dia(vec![])])]).is_err());
        assert!(view_of(vec![pop(vec![ui::menu("m", ui::button("mb", "M"), [ui::entry("a", "A")]), ui::select("s", [ui::choice("1", "1")])])]).is_ok());
        assert!(view_of(vec![ui::popover("p", ui::text("not a button"), [])]).is_err());
        assert!(view_of(vec![dia(vec![(0..20).fold(ui::text("x"), |n, _| ui::column([n]))])]).is_err());
    }

    #[test]
    fn a_virtual_list_counts_its_largest_row() {
        use absinthe_plugin_ui as ui;
        let rows = |n: usize, cells: usize| ui::virtual_list("v", 28., (0..n).map(|_| ui::row(vec![ui::text("c"); cells])));
        assert!(view_of(vec![rows(10_000, 3)]).is_ok());
        assert!(view_of(vec![rows(60, 100)]).is_err());
        assert!(view_of(vec![rows(13_000, 3)]).is_err());
        let held = |n: Node| view_of(vec![ui::virtual_list("v", 28., [ui::row([n])])]);
        for bad in [ui::input("i"), ui::image("", "png"), ui::canvas("c", 1., 1., []), ui::list("l", []), ui::virtual_list("w", 28., []), ui::popover("p", ui::button("b", "B"), [])] {
            assert!(held(bad.clone()).is_err(), "{bad:?}");
        }
        assert!(view_of(vec![ui::virtual_list("v", 15., [])]).is_err() && view_of(vec![ui::virtual_list("v", 401., [])]).is_err());
        let mut current = view_of(vec![ui::virtual_list("v", 28., [])]).unwrap();
        current.rev = Some(1);
        let patch = r#"{"base":1,"rev":2,"patch":[{"op":"append","id":"v","nodes":[{"type":"input","id":"i"}]}]}"#;
        assert!(matches!(receive(&current, patch), Err(Refused::Resync(_))));
    }

    #[test]
    fn menus_and_rich_text_are_bounded() {
        use absinthe_plugin_ui as ui;
        let menu = |entries: Vec<absinthe_plugin_ui::MenuEntry>| view_of(vec![ui::menu("m", ui::button("b", "B"), entries)]);
        let many = |n: usize| (0..n).map(|i| ui::entry(i.to_string(), "e")).collect::<Vec<_>>();
        assert!(menu(many(100)).is_ok() && menu(many(101)).is_err());
        assert!(menu(vec![ui::entry("s", "S").entries(many(100))]).is_err());
        assert!(menu(vec![ui::entry("", "nameless")]).is_err() && menu(vec![ui::separator_entry()]).is_ok());
        assert!(view_of(vec![ui::rich(vec![ui::span("a"); 1_001])]).is_err());
    }

    #[test]
    fn hover_and_focus_need_an_id() {
        use absinthe_plugin_ui as ui;
        assert!(view_of(vec![ui::div().on_hover().into()]).is_err() && view_of(vec![ui::div().on_focus().into()]).is_err());
        assert!(view_of(vec![ui::div().id("h").on_hover().on_focus().into()]).is_ok());
    }

    #[test]
    fn opening_takes_a_gesture() {
        use absinthe_plugin_ui as ui;
        let settled = |n: Node, gesture| {
            let (mut kept, mut shown) = (BTreeMap::new(), BTreeMap::new());
            settle(&[n], &mut kept, &mut BTreeMap::new(), &mut shown, gesture);
            (kept, shown)
        };
        let dia = |open| ui::dialog("d", "D", []).open(open);
        assert_eq!(settled(dia(true), false), (BTreeMap::new(), BTreeMap::new()));
        assert_eq!(settled(dia(true), true).1.get("d").map(String::as_str), Some("true"));
        assert_eq!(settled(dia(false), false).1.get("d").map(String::as_str), Some("false"));
        assert_eq!(settled(ui::collapsible("c", "C", []).open(true), false).0.get("c").map(String::as_str), Some("true"));
    }

    #[test]
    fn a_sweeping_pointer_does_not_pile_up_events() {
        let hover = |id: String, item: &str| Event::new("hover", id).item(item);
        let mut queue = VecDeque::new();
        enqueue(&mut queue, Event::new("click", "b"));
        for i in 0..200 {
            enqueue(&mut queue, hover(format!("row{i}"), "enter"));
            enqueue(&mut queue, hover(format!("row{i}"), "leave"));
        }
        assert_eq!(queue.len(), 1, "an enter and the leave that follows cancel out");
        enqueue(&mut queue, hover("a".into(), "leave"));
        enqueue(&mut queue, Event::new("click", "c"));
        enqueue(&mut queue, hover("a".into(), "enter"));
        assert_eq!(queue.iter().map(|e| e.name).collect::<Vec<_>>(), ["click", "click"]);
    }

    #[test]
    fn closing_is_not_a_gesture() {
        // Else a dialog with `change` could be opened again in the answer to its closing, for ever.
        assert!(!Event::new("change", "d").item("false").closing().gesture());
        assert!(Event::new("change", "c").item("false").gesture(), "a box unchecked is one");
    }

    #[test]
    fn a_popover_does_not_overwrite_a_field() {
        use absinthe_plugin_ui as ui;
        let (mut kept, mut shown) = (BTreeMap::new(), BTreeMap::new());
        settle(&[ui::popover("q", ui::button("b", "B"), [ui::input("q").value("x")]).open(true)], &mut kept, &mut BTreeMap::new(), &mut shown, true);
        assert_eq!(kept.get("q").map(String::as_str), Some("x"));
    }

    #[test]
    fn only_what_the_user_does_is_a_gesture() {
        for name in ["hover", "focus", "blur", "open"] {
            assert!(!Event::new(name, "h").gesture(), "{name}");
        }
        for name in ["click", "change", "key", "menu"] {
            assert!(Event::new(name, "h").gesture(), "{name}");
        }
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

    fn field(json: &str) -> bool {
        parse(&format!(r#"{{"items":[{json}]}}"#)).is_ok()
    }

    #[test]
    fn a_secret_stands_alone() {
        assert!(field(r#"{"type":"input","id":"t","secret":true,"value":""}"#));
        for more in [r#""value":"x""#, r#""change":true"#, r#""lines":2"#, r#""fill":true"#] {
            assert!(!field(&format!(r#"{{"type":"input","id":"t","secret":true,{more}}}"#)), "{more}");
        }
        assert!(!field(r#"{"type":"input","id":"t","secret":true},{"type":"button","id":"t"}"#));
        assert!(!field(r#"{"type":"input","id":"t","secret":true},{"type":"column","items":[{"type":"checkbox","id":"t"}]}"#));
        assert!(!field(r#"{"type":"popover","id":"p","trigger":{"type":"button","id":"t"},"items":[{"type":"input","id":"t","secret":true}]}"#));
    }

    #[test]
    fn values_that_cannot_be_read_are_refused() {
        for bad in [
            r#"{"type":"number","id":"n","min":2,"max":1}"#,
            r#"{"type":"number","id":"n","step":0}"#,
            r#"{"type":"number","id":"n","value":"abc"}"#,
            r#"{"type":"number","id":"n","min":"1"}"#,
            r#"{"type":"date","id":"d","value":"2026-02-30"}"#,
            r#"{"type":"date","id":"d","value":"2026-1-5"}"#,
            r#"{"type":"date","id":"d","min":3}"#,
            r#"{"type":"date","id":"d","min":"2026-02-01","max":"2026-01-01"}"#,
            r#"{"type":"color","id":"c","value":"red"}"#,
            r#"{"type":"virtual","id":"v","row_height":28,"rows":[{"type":"date","id":"d"}]}"#,
        ] {
            assert!(!field(bad), "{bad}");
        }
        assert!(field(r##"{"type":"number","id":"n","value":""},{"type":"date","id":"d","value":"2026-12-25"},{"type":"color","id":"c","value":"#aaBB00"}"##));
    }

    #[test]
    fn a_secret_never_stays_in_what_is_kept() {
        let (mut kept, mut secrets, mut shown) = (BTreeMap::from([("t".to_string(), "clear".to_string())]), BTreeMap::new(), BTreeMap::new());
        let secret = parse(r#"{"items":[{"type":"input","id":"t","secret":true}]}"#).unwrap();
        settle(&secret.items, &mut kept, &mut secrets, &mut shown, true);
        assert!(kept.is_empty());
        secrets.insert("t".to_string(), "s3cret".to_string());
        let emptied = parse(r#"{"items":[{"type":"input","id":"t","secret":true,"value":""}]}"#).unwrap();
        settle(&emptied.items, &mut kept, &mut secrets, &mut shown, false);
        assert!(secrets.is_empty() && kept.is_empty());
        secrets.insert("t".to_string(), "s3cret".to_string());
        let plain = parse(r#"{"items":[{"type":"input","id":"t"}]}"#).unwrap();
        settle(&plain.items, &mut kept, &mut secrets, &mut shown, true);
        assert!(secrets.is_empty() && kept.is_empty());
    }

    #[test]
    fn secrets_go_with_a_click_or_a_submit_only() {
        for name in ["click", "submit"] {
            assert!(Event::new(name, "x").carries_secrets());
        }
        for name in ["open", "change", "select", "menu", "key", "drop", "pointer", "hover", "focus", "blur"] {
            assert!(!Event::new(name, "x").carries_secrets(), "{name}");
        }
    }

    #[test]
    fn a_typed_number_is_read() {
        assert_eq!(number_value("1,5", None, None), "1.5");
        assert_eq!(number_value("70000", Some(1.), Some(65535.)), "65535");
        assert_eq!(number_value(" -3 ", Some(0.), None), "0");
        for bad in ["", "abc", "inf", "NaN"] {
            assert_eq!(number_value(bad, Some(0.), Some(1.)), "");
        }
    }
}
