//! Plugin panels. A plugin builds a [`View`] and returns its JSON; the IDE draws it with its own GPUI and sends an
//! [`Event`] back for what the user does. Two ways, mixed freely: ready-made components ([`button`], [`table`],
//! [`markdown`]…) and free layout ([`div`], styled like a GPUI element, and [`canvas`]).
//!
//! ```
//! use absinthe_plugin_ui::*;
//! let view = view([div().flex_row().gap(8.).child(input("name").placeholder("Name")).child(button("add", "Add").primary()).into()]);
//! assert!(view.to_json().contains(r#""type":"button""#));
//! ```
//!
//! A component's state (an input's text, a checkbox, a selection…) is kept by the IDE when the view leaves it out, and
//! replaced when the view gives it.

mod style;
pub use style::{Length, Style, Styled};

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_true(b: &bool) -> bool {
    *b
}

fn yes() -> bool {
    true
}

/// A panel's content. `style` styles the panel itself (default: a column, 16 px of padding, 12 px apart, scrolling).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct View {
    pub items: Vec<Node>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<Style>,
    /// Buttons and menus of the panel's heading, 4 at most.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub header: Vec<Node>,
    /// What partial updates ([`Patch`]) name as their base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<u64>,
}

impl View {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

pub fn view(items: impl IntoIterator<Item = Node>) -> View {
    View { items: items.into_iter().collect(), style: None, header: Vec::new(), rev: None }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Node {
    /// Boxed: it is much larger than the other elements.
    Div(Box<Div>),
    Heading { text: String },
    Text { text: String, #[serde(default, skip_serializing_if = "is_false")] muted: bool },
    /// A monospaced block, colored when `language` is given.
    Code { text: String, #[serde(default, skip_serializing_if = "Option::is_none")] language: Option<String> },
    Markdown { text: String },
    /// `lines` above 1 or `fill`: several lines (Enter makes a new line instead of `submit`). `fill` takes the height
    /// left. `change`: a `change` event follows the typing.
    Input {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lines: Option<u32>,
        #[serde(default, skip_serializing_if = "is_false")]
        fill: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        change: bool,
        /// Typed hidden, never written by the IDE, sent with `click` and `submit` only. One line, no `value` but `""`
        /// (which empties it), no `change`, an `id` of its own.
        #[serde(default, skip_serializing_if = "is_false")]
        secret: bool,
        /// Shown under the field, which turns red.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// An `icon` (a Tabler icon's name) without a `label` makes an icon button.
    Button {
        id: String,
        #[serde(default)]
        label: String,
        #[serde(default, skip_serializing_if = "is_false")]
        primary: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        danger: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        ghost: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        disabled: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tooltip: Option<String>,
    },
    Checkbox { id: String, #[serde(default)] label: String, #[serde(default, skip_serializing_if = "Option::is_none")] checked: Option<bool> },
    Switch { id: String, #[serde(default)] label: String, #[serde(default, skip_serializing_if = "Option::is_none")] checked: Option<bool> },
    Radio { id: String, options: Vec<Choice>, #[serde(default, skip_serializing_if = "Option::is_none")] selected: Option<String> },
    /// A drop-down list.
    Select {
        id: String,
        options: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// The tab bar only: the plugin draws what the chosen tab shows.
    Tabs { id: String, options: Vec<Choice>, #[serde(default, skip_serializing_if = "Option::is_none")] selected: Option<String> },
    Slider {
        id: String,
        min: f32,
        max: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<f32>,
    },
    /// `fill`, here and on tables and trees: past 200 rows they scroll by themselves, over the height left instead of 400 px.
    List { id: String, items: Vec<Item>, #[serde(default, skip_serializing_if = "Option::is_none")] selected: Option<String>, #[serde(default, skip_serializing_if = "is_false")] fill: bool },
    Table { id: String, columns: Vec<String>, rows: Vec<TableRow>, #[serde(default, skip_serializing_if = "Option::is_none")] selected: Option<String>, #[serde(default, skip_serializing_if = "is_false")] fill: bool },
    /// A click sends `select`; the plugin answers with the item's `open` changed to unfold or fold it.
    Tree { id: String, items: Vec<TreeItem>, #[serde(default, skip_serializing_if = "Option::is_none")] selected: Option<String>, #[serde(default, skip_serializing_if = "is_false")] fill: bool },
    /// From 0 to 100.
    Progress { value: f32 },
    /// Lines in a fixed font, only those in sight built. `follow` (the default): it stays at the end as lines arrive,
    /// until the user scrolls up. `fill`: the height left instead of 400 px. The last 10,000 lines are kept.
    Log {
        id: String,
        #[serde(default)]
        lines: Vec<String>,
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        follow: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        fill: bool,
    },
    Badge { text: String, #[serde(default, skip_serializing_if = "Option::is_none")] color: Option<String> },
    /// A Tabler icon of the IDE, by name.
    Icon {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color: Option<String>,
    },
    /// A picture the plugin carries: `data` in base64, `format` `png`, `jpeg`, `gif`, `webp` or `svg`.
    Image {
        data: String,
        format: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
    },
    /// Its children side by side, with handles the user drags; `vertical`: one above the other. `sizes`: the first
    /// size of each in pixels, when given.
    Split {
        id: String,
        #[serde(default, skip_serializing_if = "is_false")]
        vertical: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sizes: Vec<f32>,
        items: Vec<Node>,
    },
    /// Free drawing, from its top left corner. `pointer`: `pointer` events tell where the user presses, drags and releases.
    /// `zoom` (1.11): it fills the space left, the wheel zooms about the cursor and a drag moves the drawing, which
    /// starts fitted; `width` and `height` are the drawing's own, and `pointer` then only sends `up` for a click.
    Canvas { id: String, width: f32, height: f32, shapes: Vec<Shape>, #[serde(default, skip_serializing_if = "is_false")] pointer: bool, #[serde(default, skip_serializing_if = "is_false")] zoom: bool },
    Row { items: Vec<Node> },
    Column { items: Vec<Node> },
    /// Content floating under `trigger`, a button: its click opens and closes it, without a `click` event. `open`, here
    /// and on dialogs, only opens in the answer to something the user did. `change`: a `change` event when the user
    /// opens or closes it (also on dialogs and collapsibles).
    Popover {
        id: String,
        trigger: Box<Node>,
        items: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<bool>,
        #[serde(default, skip_serializing_if = "is_false")]
        change: bool,
    },
    /// A drop-down menu under `trigger`, a button. A choice sends `menu`, with the entry's id in `item`.
    Menu { id: String, trigger: Box<Node>, entries: Vec<MenuEntry> },
    /// A window over the IDE, under the extension's name. The user can always close it.
    Dialog {
        id: String,
        title: String,
        items: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        trigger: Option<Box<Node>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<bool>,
        #[serde(default, skip_serializing_if = "is_false")]
        change: bool,
    },
    /// A header that folds and unfolds `items`; folded unless `open`.
    Collapsible {
        id: String,
        title: String,
        items: Vec<Node>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        open: Option<bool>,
        #[serde(default, skip_serializing_if = "is_false")]
        change: bool,
    },
    /// One wrapped paragraph of pieces styled apart. A clicked one sends `click`, with its `click` in `item`.
    Rich {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        spans: Vec<Span>,
    },
    /// Rows of any content, all `row_height` px high, only those in sight built. 400 px high, or what is left with `fill`.
    Virtual {
        id: String,
        row_height: f32,
        rows: Vec<Node>,
        #[serde(default, skip_serializing_if = "is_false")]
        fill: bool,
    },
    /// A number, as text with a `.`; kept within `min` and `max` once typed. Sends `change`, as the three below.
    Number {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<Bound>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Bound>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A day, `YYYY-MM-DD`, chosen in a calendar.
    Date {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<Bound>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Bound>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A color, `#rrggbb`.
    Color {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// A drop-down list that is searched by typing.
    Combobox {
        id: String,
        options: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    /// Data drawn by the IDE, as wide as what holds it, with a tooltip under the pointer. Every series has one value per
    /// label. `Line` and `Area` take up to 5 series; `Bar`, `Pie` and `Donut` one.
    Chart {
        kind: ChartKind,
        labels: Vec<String>,
        series: Vec<Series>,
        /// In pixels, 80 to 600; 200 when left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
        /// What it shows, for screen readers; the series' names when left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
    },
    /// Code with highlighting, line numbers and search. Its text is kept and sent like an input's, 256 KiB at most;
    /// `change`: a `change` event follows the typing. 300 px high, or what is left with `fill`.
    Editor {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        language: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        read_only: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        change: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
        #[serde(default, skip_serializing_if = "is_false")]
        fill: bool,
    },
    /// Two texts compared, read only: `before` and `after`, or a `patch` as `git diff` writes it. `path` names the file
    /// and gives its language; `split`: side by side.
    Diff {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        patch: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        path: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        split: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<f32>,
        #[serde(default, skip_serializing_if = "is_false")]
        fill: bool,
    },
    /// Takes the space left in a row or a column.
    Spacer,
    Separator,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChartKind {
    Line,
    Area,
    Bar,
    Pie,
    Donut,
}

/// The values of a [`Node::Chart`] under one name. `color`: a theme's or `#rrggbb`; one of its own when left out.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Series {
    pub name: String,
    pub values: Vec<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// A free box.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Div {
    /// Needed by everything below that sends an event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// What changes under the pointer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hover: Option<Style>,
    /// Sends `click`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub click: bool,
    /// The keys it takes when focused (`enter`, `ctrl-s`, `shift-up`…; `secondary-` is Cmd on macOS): sends `key`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// Right-click menu: sends `menu`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<String>,
    /// The right-click menu as entries; `menu` events give the entry's id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<MenuEntry>,
    /// What it carries when dragged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drag: Option<String>,
    /// Takes what is dragged: sends `drop`, with the carried text in `item`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Sends `hover`, `item` `enter` or `leave`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on_hover: bool,
    /// Can take the focus: sends `focus` and `blur`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub on_focus: bool,
    #[serde(default)]
    pub items: Vec<Node>,
}

/// The `min` or `max` of a number (a number) or of a date (`YYYY-MM-DD`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Bound {
    Number(f64),
    Date(String),
}

impl From<f64> for Bound {
    fn from(v: f64) -> Self {
        Bound::Number(v)
    }
}

impl From<&str> for Bound {
    fn from(v: &str) -> Self {
        Bound::Date(v.into())
    }
}

/// Where the IDE keeps an element's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// Across restarts.
    Disk,
    /// While the panel is there.
    Memory,
    /// In memory, apart from the other states, and sent only when the user clicks or submits.
    Secret,
}

impl Node {
    /// The `id` it carries, whatever the element.
    pub fn ident(&self) -> Option<&str> {
        match self {
            Node::Div(d) => d.id.as_deref(),
            Node::Rich { id, .. } => id.as_deref(),
            Node::Input { id, .. }
            | Node::Button { id, .. }
            | Node::Checkbox { id, .. }
            | Node::Switch { id, .. }
            | Node::Radio { id, .. }
            | Node::Select { id, .. }
            | Node::Tabs { id, .. }
            | Node::Slider { id, .. }
            | Node::List { id, .. }
            | Node::Table { id, .. }
            | Node::Tree { id, .. }
            | Node::Log { id, .. }
            | Node::Split { id, .. }
            | Node::Canvas { id, .. }
            | Node::Popover { id, .. }
            | Node::Menu { id, .. }
            | Node::Dialog { id, .. }
            | Node::Collapsible { id, .. }
            | Node::Virtual { id, .. }
            | Node::Number { id, .. }
            | Node::Date { id, .. }
            | Node::Color { id, .. }
            | Node::Editor { id, .. }
            | Node::Diff { id, .. }
            | Node::Combobox { id, .. } => Some(id),
            Node::Heading { .. }
            | Node::Text { .. }
            | Node::Code { .. }
            | Node::Markdown { .. }
            | Node::Progress { .. }
            | Node::Badge { .. }
            | Node::Icon { .. }
            | Node::Image { .. }
            | Node::Row { .. }
            | Node::Column { .. }
            | Node::Chart { .. }
            | Node::Spacer
            | Node::Separator => None,
        }
    }

    /// Its state's `id` and place. Every element is named: a new one does not compile until it has its place.
    pub fn keeps(&self) -> Option<(&str, Keep)> {
        match self {
            Node::Popover { id, .. } | Node::Dialog { id, .. } => Some((id, Keep::Memory)),
            Node::Input { id, secret: true, .. } => Some((id, Keep::Secret)),
            Node::Input { id, secret: false, .. }
            | Node::Checkbox { id, .. }
            | Node::Switch { id, .. }
            | Node::Radio { id, .. }
            | Node::Select { id, .. }
            | Node::Tabs { id, .. }
            | Node::Slider { id, .. }
            | Node::List { id, .. }
            | Node::Table { id, .. }
            | Node::Tree { id, .. }
            | Node::Collapsible { id, .. }
            | Node::Number { id, .. }
            | Node::Date { id, .. }
            | Node::Color { id, .. }
            | Node::Editor { id, .. }
            | Node::Combobox { id, .. } => Some((id, Keep::Disk)),
            Node::Div(_)
            | Node::Heading { .. }
            | Node::Text { .. }
            | Node::Code { .. }
            | Node::Markdown { .. }
            | Node::Button { .. }
            | Node::Log { .. }
            | Node::Progress { .. }
            | Node::Badge { .. }
            | Node::Icon { .. }
            | Node::Image { .. }
            | Node::Split { .. }
            | Node::Canvas { .. }
            | Node::Row { .. }
            | Node::Column { .. }
            | Node::Menu { .. }
            | Node::Rich { .. }
            | Node::Virtual { .. }
            | Node::Diff { .. }
            | Node::Chart { .. }
            | Node::Spacer
            | Node::Separator => None,
        }
    }

    /// The elements it holds, in the order a patch's `at` counts them: `rows` of a virtual list. A `trigger` is a button,
    /// part of its element, not one of these.
    pub fn items(&self) -> &[Node] {
        match self {
            Node::Div(d) => &d.items,
            Node::Row { items } | Node::Column { items } | Node::Split { items, .. } | Node::Popover { items, .. } | Node::Dialog { items, .. } | Node::Collapsible { items, .. } => items,
            Node::Virtual { rows, .. } => rows,
            _ => &[],
        }
    }

    pub fn items_mut(&mut self) -> Option<&mut Vec<Node>> {
        Some(match self {
            Node::Div(d) => &mut d.items,
            Node::Row { items } | Node::Column { items } | Node::Split { items, .. } | Node::Popover { items, .. } | Node::Dialog { items, .. } | Node::Collapsible { items, .. } => items,
            Node::Virtual { rows, .. } => rows,
            _ => return None,
        })
    }
}

/// An entry of a [`Node::Menu`]: a choice (`id`, `label`), a `separator`, or a submenu (`entries`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct MenuEntry {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub danger: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub separator: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<MenuEntry>,
}

/// A piece of a [`Node::Rich`]. `link`: a web address, shown to the user before it opens.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Span {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub bold: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub italic: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub underline: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub strikethrough: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mono: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub click: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Its right-click menu's labels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub menu: Vec<String>,
    /// Its right-click menu as entries, with icons and separators; `menu` events give the entry's id.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub context: Vec<MenuEntry>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct TableRow {
    pub id: String,
    pub cells: Vec<String>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct TreeItem {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub open: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<TreeItem>,
}

/// A shape of a [`Node::Canvas`]. Colors are a theme's (`accent`, `foreground`…) or `#rrggbb`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "shape", rename_all = "lowercase", deny_unknown_fields)]
pub enum Shape {
    Rect { x: f32, y: f32, w: f32, h: f32, color: String, #[serde(default)] radius: f32 },
    Circle { x: f32, y: f32, r: f32, color: String },
    /// A line through `points`; `closed` fills the shape they make.
    Path { points: Vec<(f32, f32)>, color: String, #[serde(default)] width: Option<f32>, #[serde(default)] closed: bool },
    Text { x: f32, y: f32, text: String, color: String, #[serde(default)] size: Option<f32> },
}

/// What the user did, as `on-panel-message` receives it.
#[derive(Deserialize, Debug, Clone, Default)]
pub struct Event {
    /// `open`, `click`, `change`, `submit`, `select`, `menu`, `key`, `drop`, `pointer`, `hover`, `focus`, `blur`.
    pub event: String,
    /// The element's id.
    #[serde(default)]
    pub id: String,
    /// The chosen item, row, option or menu entry; a drop's carried text; a pointer's `down`, `move` or `up`; a
    /// hover's `enter` or `leave`; `true` or `false` when a popover, dialog or collapsible is opened or closed.
    #[serde(default)]
    pub item: String,
    /// The chosen entry of a menu.
    #[serde(default)]
    pub index: usize,
    #[serde(default)]
    pub key: String,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    /// The state of every component, by id.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    #[serde(default)]
    pub context: Context,
}

/// Where the panel is shown.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct Context {
    /// The IDE's language (`en`, `fr`).
    pub locale: String,
    pub dark: bool,
    /// The project's folder name, and a key that tells it from another of the same name.
    pub project: String,
    pub project_key: String,
}

impl Event {
    pub fn parse(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    /// The state of component `id`, empty when it has none.
    pub fn value(&self, id: &str) -> &str {
        self.values.get(id).map_or("", String::as_str)
    }

    pub fn is(&self, event: &str, id: &str) -> bool {
        self.event == event && self.id == id
    }
}

mod build;
pub use build::*;
mod patch;
pub use patch::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_elements_are_read_back() {
        let built = view([
            popover("p", button("pb", "More"), [text("a")]).on_change(),
            menu("m", button("mb", "File"), [entry("new", "New").icon("plus"), separator_entry(), entry("more", "More").entries([entry("x", "X").checked(true)])]),
            dialog("d", "Delete?", [text("sure")]).with_trigger(button("db", "Delete").danger()).open(true),
            collapsible("c", "Network", [input("host")]),
            rich([span("3 errors").color("danger").click("errors"), span("main.rs").mono()]).id("r"),
            virtual_list("v", 28., [row([text("1")])]).fill(),
            div().id("h").on_hover().on_focus().into(),
        ]);
        assert_eq!(serde_json::from_str::<View>(&built.to_json()).unwrap(), built);
    }

    #[test]
    fn the_fields_are_read_back() {
        let built = view([
            input("token").secret().error("Refused"),
            number("port").min(1.).max(65535.).step(1.).value("80"),
            date("since").min("2026-01-01").value("2026-12-25"),
            color("accent").value("#ff8800"),
            combobox("branch", [choice("main", "main")]).selected("main").placeholder("Branch"),
        ]);
        assert_eq!(serde_json::from_str::<View>(&built.to_json()).unwrap(), built);
    }

    #[test]
    fn a_chart_is_read_back() {
        let built = view([chart(ChartKind::Line, ["a", "b"], [series("Built", [1., -2.5]).color("danger")]).height(120.).description("Builds")]);
        let json = built.to_json();
        assert!(json.contains(r#""kind":"line""#));
        assert_eq!(serde_json::from_str::<View>(&json).unwrap(), built);
        assert!(built.items[0].keeps().is_none() && built.items[0].ident().is_none());
    }

    #[test]
    fn code_elements_are_read_back() {
        let built = view([
            editor("e").value("fn main() {}").language("rust").read_only().on_change().height(120.),
            diff("d", "a\n", "b\n").path("main.rs").split().fill(),
            patch_diff("p", "--- a\n+++ b\n"),
        ]);
        assert_eq!(serde_json::from_str::<View>(&built.to_json()).unwrap(), built);
        assert!(matches!(built.items[0].keeps(), Some(("e", Keep::Disk))));
        assert!(built.items[1].keeps().is_none() && built.items[1].ident() == Some("d"));
        assert_eq!(given(&built.items[0]), Some(("e", "fn main() {}".to_string())));
    }

    #[test]
    fn each_state_has_its_place() {
        assert!(matches!(input("a").keeps(), Some(("a", Keep::Disk))));
        assert!(matches!(input("a").secret().keeps(), Some(("a", Keep::Secret))));
        assert!(matches!(dialog("d", "t", []).keeps(), Some(("d", Keep::Memory))));
        assert!(button("b", "").keeps().is_none() && button("b", "").ident() == Some("b"));
    }

    #[test]
    fn what_is_built_is_read_back() {
        let built = view([
            div().id("card").flex_col().p(8.).bg("surface").hover(|s| s.bg("hover")).on_click().child(text("a").muted()).into(),
            input("note").fill().on_change(),
            button("go", "").icon("plus").tooltip("Add"),
            list("l", [item("1", "One").menu(["Delete"])]).selected("1"),
            split("s", [column([spacer()]), row([separator()])]),
        ]);
        let read: View = serde_json::from_str(&built.to_json()).unwrap();
        assert_eq!(read, built);
        let event = Event::parse(r#"{"event":"select","id":"l","item":"1","values":{"note":"x"}}"#).unwrap();
        assert!(event.is("select", "l") && event.item == "1" && event.value("note") == "x" && event.value("none").is_empty());
    }
}
mod compose;
pub use compose::*;
