//! Short ways to write a view. Components are [`Node`]s; [`Div`] is built apart, then `.into()`.
use super::*;

pub fn div() -> Div {
    Div::default()
}

impl Div {
    pub fn id(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }
    pub fn child(mut self, child: impl Into<Node>) -> Self {
        self.items.push(child.into());
        self
    }
    pub fn children(mut self, children: impl IntoIterator<Item = Node>) -> Self {
        self.items.extend(children);
        self
    }
    pub fn hover(mut self, style: impl FnOnce(Style) -> Style) -> Self {
        self.hover = Some(style(Style::default()));
        self
    }
    pub fn on_click(mut self) -> Self {
        self.click = true;
        self
    }
    pub fn on_keys<'a>(mut self, keys: impl IntoIterator<Item = &'a str>) -> Self {
        self.keys = keys.into_iter().map(Into::into).collect();
        self
    }
    pub fn context_menu<'a>(mut self, entries: impl IntoIterator<Item = &'a str>) -> Self {
        self.menu = entries.into_iter().map(Into::into).collect();
        self
    }
    pub fn draggable(mut self, carried: impl Into<String>) -> Self {
        self.drag = Some(carried.into());
        self
    }
    pub fn on_drop(mut self) -> Self {
        self.drop = true;
        self
    }
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }
}

impl View {
    /// Buttons and menus of the panel's heading.
    pub fn header(mut self, items: impl IntoIterator<Item = Node>) -> Self {
        self.header = items.into_iter().collect();
        self
    }
}
impl Div {
    /// The right-click menu as entries (icons, separators).
    pub fn context(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.context = entries.into_iter().collect();
        self
    }
    pub fn on_hover(mut self) -> Self {
        self.on_hover = true;
        self
    }
    pub fn on_focus(mut self) -> Self {
        self.on_focus = true;
        self
    }
}

impl From<Div> for Node {
    fn from(d: Div) -> Node {
        Node::Div(Box::new(d))
    }
}

pub fn heading(text: impl Into<String>) -> Node {
    Node::Heading { text: text.into() }
}
pub fn text(text: impl Into<String>) -> Node {
    Node::Text { text: text.into(), muted: false }
}
pub fn code(text: impl Into<String>) -> Node {
    Node::Code { text: text.into(), language: None }
}
pub fn markdown(text: impl Into<String>) -> Node {
    Node::Markdown { text: text.into() }
}
pub fn input(id: impl Into<String>) -> Node {
    Node::Input { id: id.into(), value: None, placeholder: None, lines: None, fill: false, change: false, secret: false, error: None }
}
pub fn button(id: impl Into<String>, label: impl Into<String>) -> Node {
    Node::Button { id: id.into(), label: label.into(), primary: false, danger: false, ghost: false, disabled: false, icon: None, tooltip: None }
}
pub fn checkbox(id: impl Into<String>, label: impl Into<String>) -> Node {
    Node::Checkbox { id: id.into(), label: label.into(), checked: None }
}
pub fn switch(id: impl Into<String>, label: impl Into<String>) -> Node {
    Node::Switch { id: id.into(), label: label.into(), checked: None }
}
pub fn choice(id: impl Into<String>, label: impl Into<String>) -> Choice {
    Choice { id: id.into(), label: label.into() }
}
pub fn radio(id: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Node {
    Node::Radio { id: id.into(), options: options.into_iter().collect(), selected: None }
}
pub fn select(id: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Node {
    Node::Select { id: id.into(), options: options.into_iter().collect(), selected: None, placeholder: None, error: None }
}
pub fn tabs(id: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Node {
    Node::Tabs { id: id.into(), options: options.into_iter().collect(), selected: None }
}
pub fn slider(id: impl Into<String>, min: f32, max: f32) -> Node {
    Node::Slider { id: id.into(), min, max, step: None, value: None }
}
pub fn item(id: impl Into<String>, label: impl Into<String>) -> Item {
    Item { id: id.into(), label: label.into(), ..Item::default() }
}
impl Item {
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
    pub fn menu<'a>(mut self, entries: impl IntoIterator<Item = &'a str>) -> Self {
        self.menu = entries.into_iter().map(Into::into).collect();
        self
    }
    /// The right-click menu as entries (icons, separators).
    pub fn context(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.context = entries.into_iter().collect();
        self
    }
}
pub fn list(id: impl Into<String>, items: impl IntoIterator<Item = Item>) -> Node {
    Node::List { id: id.into(), items: items.into_iter().collect(), selected: None, fill: false }
}
pub fn table<'a>(id: impl Into<String>, columns: impl IntoIterator<Item = &'a str>, rows: impl IntoIterator<Item = TableRow>) -> Node {
    Node::Table { id: id.into(), columns: columns.into_iter().map(Into::into).collect(), rows: rows.into_iter().collect(), selected: None, fill: false }
}
pub fn tree(id: impl Into<String>, items: impl IntoIterator<Item = TreeItem>) -> Node {
    Node::Tree { id: id.into(), items: items.into_iter().collect(), selected: None, fill: false }
}
pub fn log<'a>(id: impl Into<String>, lines: impl IntoIterator<Item = &'a str>) -> Node {
    Node::Log { id: id.into(), lines: lines.into_iter().map(Into::into).collect(), follow: true, fill: false }
}
pub fn progress(value: f32) -> Node {
    Node::Progress { value }
}
pub fn badge(text: impl Into<String>) -> Node {
    Node::Badge { text: text.into(), color: None }
}
pub fn icon(name: impl Into<String>) -> Node {
    Node::Icon { name: name.into(), size: None, color: None }
}
pub fn image(data: impl Into<String>, format: impl Into<String>) -> Node {
    Node::Image { data: data.into(), format: format.into(), width: None, height: None }
}
pub fn split(id: impl Into<String>, items: impl IntoIterator<Item = Node>) -> Node {
    Node::Split { id: id.into(), vertical: false, sizes: Vec::new(), items: items.into_iter().collect() }
}
pub fn canvas(id: impl Into<String>, width: f32, height: f32, shapes: impl IntoIterator<Item = Shape>) -> Node {
    Node::Canvas { id: id.into(), width, height, shapes: shapes.into_iter().collect(), pointer: false, zoom: false }
}
pub fn row(items: impl IntoIterator<Item = Node>) -> Node {
    Node::Row { items: items.into_iter().collect() }
}
pub fn column(items: impl IntoIterator<Item = Node>) -> Node {
    Node::Column { items: items.into_iter().collect() }
}
pub fn popover(id: impl Into<String>, trigger: Node, items: impl IntoIterator<Item = Node>) -> Node {
    Node::Popover { id: id.into(), trigger: Box::new(trigger), items: items.into_iter().collect(), open: None, change: false }
}
pub fn menu(id: impl Into<String>, trigger: Node, entries: impl IntoIterator<Item = MenuEntry>) -> Node {
    Node::Menu { id: id.into(), trigger: Box::new(trigger), entries: entries.into_iter().collect() }
}
pub fn entry(id: impl Into<String>, label: impl Into<String>) -> MenuEntry {
    MenuEntry { id: id.into(), label: label.into(), ..MenuEntry::default() }
}
pub fn separator_entry() -> MenuEntry {
    MenuEntry { separator: true, ..MenuEntry::default() }
}
impl MenuEntry {
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn disabled(mut self, is: bool) -> Self {
        self.disabled = is;
        self
    }
    pub fn checked(mut self, is: bool) -> Self {
        self.checked = Some(is);
        self
    }
    /// Its submenu.
    pub fn entries(mut self, entries: impl IntoIterator<Item = MenuEntry>) -> Self {
        self.entries = entries.into_iter().collect();
        self
    }
}
pub fn dialog(id: impl Into<String>, title: impl Into<String>, items: impl IntoIterator<Item = Node>) -> Node {
    Node::Dialog { id: id.into(), title: title.into(), items: items.into_iter().collect(), trigger: None, open: None, change: false }
}
pub fn collapsible(id: impl Into<String>, title: impl Into<String>, items: impl IntoIterator<Item = Node>) -> Node {
    Node::Collapsible { id: id.into(), title: title.into(), items: items.into_iter().collect(), open: None, change: false }
}
pub fn span(text: impl Into<String>) -> Span {
    Span { text: text.into(), ..Span::default() }
}
impl Span {
    pub fn color(mut self, c: impl Into<String>) -> Self {
        self.color = Some(c.into());
        self
    }
    pub fn bg(mut self, c: impl Into<String>) -> Self {
        self.bg = Some(c.into());
        self
    }
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }
    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
    pub fn click(mut self, item: impl Into<String>) -> Self {
        self.click = Some(item.into());
        self
    }
    pub fn link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }
}
pub fn rich(spans: impl IntoIterator<Item = Span>) -> Node {
    Node::Rich { id: None, spans: spans.into_iter().collect() }
}
pub fn virtual_list(id: impl Into<String>, row_height: f32, rows: impl IntoIterator<Item = Node>) -> Node {
    Node::Virtual { id: id.into(), row_height, rows: rows.into_iter().collect(), fill: false }
}
pub fn number(id: impl Into<String>) -> Node {
    Node::Number { id: id.into(), value: None, min: None, max: None, step: None, placeholder: None, error: None }
}
pub fn date(id: impl Into<String>) -> Node {
    Node::Date { id: id.into(), value: None, min: None, max: None, placeholder: None, error: None }
}
pub fn color(id: impl Into<String>) -> Node {
    Node::Color { id: id.into(), value: None, error: None }
}
pub fn combobox(id: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Node {
    Node::Combobox { id: id.into(), options: options.into_iter().collect(), selected: None, placeholder: None, error: None }
}
pub fn chart<L: Into<String>>(kind: ChartKind, labels: impl IntoIterator<Item = L>, series: impl IntoIterator<Item = Series>) -> Node {
    Node::Chart { kind, labels: labels.into_iter().map(Into::into).collect(), series: series.into_iter().collect(), height: None, description: None }
}
pub fn series(name: impl Into<String>, values: impl IntoIterator<Item = f64>) -> Series {
    Series { name: name.into(), values: values.into_iter().collect(), color: None }
}
impl Series {
    pub fn color(mut self, c: impl Into<String>) -> Self {
        self.color = Some(c.into());
        self
    }
}
pub fn editor(id: impl Into<String>) -> Node {
    Node::Editor { id: id.into(), value: None, language: None, read_only: false, change: false, height: None, fill: false }
}
pub fn diff(id: impl Into<String>, before: impl Into<String>, after: impl Into<String>) -> Node {
    Node::Diff { id: id.into(), before: Some(before.into()), after: Some(after.into()), patch: None, path: None, split: false, height: None, fill: false }
}
/// A [`diff`] given as a patch.
pub fn patch_diff(id: impl Into<String>, patch: impl Into<String>) -> Node {
    Node::Diff { id: id.into(), before: None, after: None, patch: Some(patch.into()), path: None, split: false, height: None, fill: false }
}
pub fn spacer() -> Node {
    Node::Spacer
}
pub fn separator() -> Node {
    Node::Separator
}

/// The options of one component. Each does nothing on a component that has no such option.
impl Node {
    pub fn muted(mut self) -> Self {
        if let Node::Text { muted, .. } = &mut self {
            *muted = true;
        }
        self
    }
    pub fn language(mut self, name: impl Into<String>) -> Self {
        if let Node::Code { language, .. } | Node::Editor { language, .. } = &mut self {
            *language = Some(name.into());
        }
        self
    }
    pub fn value(mut self, v: impl Into<String>) -> Self {
        if let Node::Input { value, .. } | Node::Number { value, .. } | Node::Date { value, .. } | Node::Color { value, .. } | Node::Editor { value, .. } = &mut self {
            *value = Some(v.into());
        }
        self
    }
    pub fn placeholder(mut self, text: impl Into<String>) -> Self {
        if let Node::Input { placeholder, .. } | Node::Select { placeholder, .. } | Node::Number { placeholder, .. } | Node::Date { placeholder, .. } | Node::Combobox { placeholder, .. } = &mut self {
            *placeholder = Some(text.into());
        }
        self
    }
    pub fn lines(mut self, n: u32) -> Self {
        if let Node::Input { lines, .. } = &mut self {
            *lines = Some(n);
        }
        self
    }
    pub fn fill(mut self) -> Self {
        if let Node::Input { fill, .. } | Node::List { fill, .. } | Node::Table { fill, .. } | Node::Tree { fill, .. } | Node::Log { fill, .. } | Node::Virtual { fill, .. } | Node::Editor { fill, .. } | Node::Diff { fill, .. } = &mut self {
            *fill = true;
        }
        self
    }
    pub fn open(mut self, is: bool) -> Self {
        if let Node::Popover { open, .. } | Node::Dialog { open, .. } | Node::Collapsible { open, .. } = &mut self {
            *open = Some(is);
        }
        self
    }
    /// The button that opens a dialog.
    pub fn with_trigger(mut self, button: Node) -> Self {
        if let Node::Dialog { trigger, .. } = &mut self {
            *trigger = Some(Box::new(button));
        }
        self
    }
    /// The id a rich text's events carry.
    pub fn id(mut self, name: impl Into<String>) -> Self {
        if let Node::Rich { id, .. } = &mut self {
            *id = Some(name.into());
        }
        self
    }
    pub fn on_change(mut self) -> Self {
        if let Node::Input { change, .. } | Node::Popover { change, .. } | Node::Dialog { change, .. } | Node::Collapsible { change, .. } | Node::Editor { change, .. } = &mut self {
            *change = true;
        }
        self
    }
    pub fn primary(mut self) -> Self {
        if let Node::Button { primary, .. } = &mut self {
            *primary = true;
        }
        self
    }
    pub fn danger(mut self) -> Self {
        if let Node::Button { danger, .. } = &mut self {
            *danger = true;
        }
        self
    }
    pub fn ghost(mut self) -> Self {
        if let Node::Button { ghost, .. } = &mut self {
            *ghost = true;
        }
        self
    }
    pub fn disabled(mut self, is: bool) -> Self {
        if let Node::Button { disabled, .. } = &mut self {
            *disabled = is;
        }
        self
    }
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        if let Node::Button { icon, .. } = &mut self {
            *icon = Some(name.into());
        }
        self
    }
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        if let Node::Button { tooltip, .. } = &mut self {
            *tooltip = Some(text.into());
        }
        self
    }
    pub fn checked(mut self, is: bool) -> Self {
        if let Node::Checkbox { checked, .. } | Node::Switch { checked, .. } = &mut self {
            *checked = Some(is);
        }
        self
    }
    pub fn selected(mut self, id: impl Into<String>) -> Self {
        if let Node::Radio { selected, .. } | Node::Select { selected, .. } | Node::Tabs { selected, .. } | Node::List { selected, .. } | Node::Table { selected, .. } | Node::Tree { selected, .. } | Node::Combobox { selected, .. } = &mut self {
            *selected = Some(id.into());
        }
        self
    }
    pub fn color(mut self, c: impl Into<String>) -> Self {
        if let Node::Badge { color, .. } | Node::Icon { color, .. } = &mut self {
            *color = Some(c.into());
        }
        self
    }
    pub fn vertical(mut self) -> Self {
        if let Node::Split { vertical, .. } = &mut self {
            *vertical = true;
        }
        self
    }
    pub fn sizes(mut self, px: impl IntoIterator<Item = f32>) -> Self {
        if let Node::Split { sizes, .. } = &mut self {
            *sizes = px.into_iter().collect();
        }
        self
    }
    /// A canvas that sends `pointer` events.
    pub fn pointer(mut self) -> Self {
        if let Node::Canvas { pointer, .. } = &mut self {
            *pointer = true;
        }
        self
    }
    /// A canvas the user zooms and moves (API 1.11).
    pub fn zoomable(mut self) -> Self {
        if let Node::Canvas { zoom, .. } = &mut self {
            *zoom = true;
        }
        self
    }
    /// A step of a slider or of a number.
    pub fn step(mut self, s: f32) -> Self {
        if let Node::Slider { step, .. } | Node::Number { step, .. } = &mut self {
            *step = Some(s);
        }
        self
    }
    /// Hides what is typed in an input, and keeps it off the disk.
    pub fn secret(mut self) -> Self {
        if let Node::Input { secret, .. } = &mut self {
            *secret = true;
        }
        self
    }
    /// The message under a field.
    pub fn error(mut self, text: impl Into<String>) -> Self {
        if let Node::Input { error, .. } | Node::Select { error, .. } | Node::Number { error, .. } | Node::Date { error, .. } | Node::Color { error, .. } | Node::Combobox { error, .. } = &mut self {
            *error = Some(text.into());
        }
        self
    }
    /// The lowest of a number or a date.
    pub fn min(mut self, bound: impl Into<Bound>) -> Self {
        if let Node::Number { min, .. } | Node::Date { min, .. } = &mut self {
            *min = Some(bound.into());
        }
        self
    }
    /// The highest of a number or a date.
    pub fn max(mut self, bound: impl Into<Bound>) -> Self {
        if let Node::Number { max, .. } | Node::Date { max, .. } = &mut self {
            *max = Some(bound.into());
        }
        self
    }
    /// Of a chart, an editor or a diff, in pixels.
    pub fn height(mut self, px: f32) -> Self {
        if let Node::Chart { height, .. } | Node::Editor { height, .. } | Node::Diff { height, .. } = &mut self {
            *height = Some(px);
        }
        self
    }
    /// What a chart shows, for screen readers.
    pub fn description(mut self, text: impl Into<String>) -> Self {
        if let Node::Chart { description, .. } = &mut self {
            *description = Some(text.into());
        }
        self
    }
    /// An editor whose text can only be selected and copied.
    pub fn read_only(mut self) -> Self {
        if let Node::Editor { read_only, .. } = &mut self {
            *read_only = true;
        }
        self
    }
    /// A diff side by side.
    pub fn split(mut self) -> Self {
        if let Node::Diff { split, .. } = &mut self {
            *split = true;
        }
        self
    }
    /// The file a diff compares: its name, and its language.
    pub fn path(mut self, name: impl Into<String>) -> Self {
        if let Node::Diff { path, .. } = &mut self {
            *path = Some(name.into());
        }
        self
    }
    /// A slider's value.
    pub fn at(mut self, v: f32) -> Self {
        if let Node::Slider { value, .. } = &mut self {
            *value = Some(v);
        }
        self
    }
}
