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
    View { items: items.into_iter().collect(), style: None, rev: None }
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
    Canvas { id: String, width: f32, height: f32, shapes: Vec<Shape>, #[serde(default, skip_serializing_if = "is_false")] pointer: bool },
    Row { items: Vec<Node> },
    Column { items: Vec<Node> },
    /// Takes the space left in a row or a column.
    Spacer,
    Separator,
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
    /// What it carries when dragged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drag: Option<String>,
    /// Takes what is dragged: sends `drop`, with the carried text in `item`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub drop: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    #[serde(default)]
    pub items: Vec<Node>,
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
    /// `open`, `click`, `change`, `submit`, `select`, `menu`, `key`, `drop`, `pointer`.
    pub event: String,
    /// The element's id.
    #[serde(default)]
    pub id: String,
    /// The chosen item, row or option; a drop's carried text; a pointer's `down`, `move` or `up`.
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
