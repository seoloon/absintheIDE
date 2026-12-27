//! A plugin's view drawn with the app's own components and colors (`absinthe_plugin_ui` says what each element is).
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use absinthe_plugins::view::{LONG, Choice, Div as Boxed, Event, Item, Length, MenuEntry, Node, Shape, Span, Style, TreeItem};
use gpui_kit::assets::IconName;
use gpui_kit::base::text::TextView;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::diff::Diff;
use gpui_kit::component::input::{Editor, Input, NumberInput, Textarea};
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::combobox::Combobox;
use gpui_kit::component::date_picker::DatePicker;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::slider::Slider;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::panel::{hash, Field, PluginPanel};
use super::zoom::Zoom;
use crate::ui::dialog;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, rule_h, segment, segmented, Variant};

/// What is carried by a drag: the box's `drag` text.
#[derive(Clone)]
struct Carried(SharedString);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().rounded(px(6.)).border_1().border_color(theme.border).bg(theme.background).px_2().py_1().text_size(px(12.)).child(self.0.clone())
    }
}

/// Past [`LONG`] rows, a list, a table or a tree scrolls by itself and only builds the rows in sight.
pub(super) fn scrolls(rows: usize) -> bool {
    rows > LONG
}

/// A tree's row, its branches open above it.
pub(super) struct TreeRow {
    depth: usize,
    id: String,
    label: String,
    icon: Option<String>,
    open: bool,
    parent: bool,
}

pub(super) fn flatten(items: &[TreeItem]) -> Vec<TreeRow> {
    fn add(items: &[TreeItem], depth: usize, rows: &mut Vec<TreeRow>) {
        for t in items {
            rows.push(TreeRow { depth, id: t.id.clone(), label: t.label.clone(), icon: t.icon.clone(), open: t.open, parent: !t.children.is_empty() });
            if t.open {
                add(&t.children, depth + 1, rows);
            }
        }
    }
    let mut rows = Vec::new();
    add(items, 0, &mut rows);
    rows
}

/// The rows of every tree of a view, by where it is.
pub(super) fn shown_trees(items: &[Node]) -> HashMap<Vec<usize>, Vec<TreeRow>> {
    fn add(items: &[Node], path: &[usize], found: &mut HashMap<Vec<usize>, Vec<TreeRow>>) {
        for (i, n) in items.iter().enumerate() {
            let path = child(path, i);
            match n {
                Node::Tree { items, .. } => drop(found.insert(path, flatten(items))),
                n => add(n.items(), &path, found),
            }
        }
    }
    let mut found = HashMap::new();
    add(items, &[], &mut found);
    found
}

/// What keeps an element's state from one view to the next: its id, else where it is (the ranks from the root).
pub(super) fn element_key(path: &[usize], id: Option<&str>) -> SharedString {
    match id {
        Some(id) => format!("plugin#{id}").into(),
        None => format!("plugin@{}", path.iter().map(|i| format!("{i}.")).collect::<String>()).into(),
    }
}

/// The element of the view at `path`.
pub(super) fn found<'a>(items: &'a [Node], path: &[usize]) -> Option<&'a Node> {
    let (first, rest) = path.split_first()?;
    let node = items.get(*first)?;
    if rest.is_empty() {
        return Some(node);
    }
    found(node.items(), rest)
}

fn child(path: &[usize], i: usize) -> Vec<usize> {
    path.iter().copied().chain([i]).collect()
}

/// A button the plugin turned off: it does nothing, as a trigger too.
pub(super) fn disabled(n: &Node) -> bool {
    matches!(n, Node::Button { disabled: true, .. })
}

/// What a click on a piece of a rich text does.
enum Action {
    Click(String),
    Link(String),
}

/// A rich text in one string: the range of each piece that is not empty, and those a click answers to.
fn pieces(spans: &[Span]) -> (String, Vec<Range<usize>>, Vec<(Range<usize>, Action)>) {
    let (mut text, mut runs, mut clicks) = (String::new(), Vec::new(), Vec::new());
    for s in spans {
        let range = text.len()..text.len() + s.text.len();
        text.push_str(&s.text);
        if range.is_empty() {
            continue;
        }
        match (&s.click, &s.link) {
            (Some(item), _) => clicks.push((range.clone(), Action::Click(item.clone()))),
            (None, Some(url)) => clicks.push((range.clone(), Action::Link(url.clone()))),
            _ => {}
        }
        runs.push(range);
    }
    (text, runs, clicks)
}

/// A menu's entries as the app's menu takes them.
/// `row`: the list's row the menu is about; the event then has it as `item` and the entry's id as `key`.
fn menu_entries(list: &[MenuEntry], id: &str, row: Option<&str>, me: &WeakEntity<PluginPanel>) -> Vec<Entry> {
    list.iter()
        .map(|e| {
            if e.separator {
                return Entry::Separator;
            }
            if !e.entries.is_empty() {
                return Entry::submenu(e.label.clone(), None, menu_entries(&e.entries, id, row, me));
            }
            let (me, id, item) = (me.clone(), id.to_string(), e.id.clone());
            let row = row.map(str::to_string);
            let run = move |window: &mut Window, cx: &mut App| {
                let mut event = Event::new("menu", id.clone()).item(row.clone().unwrap_or_else(|| item.clone()));
                event.key = item.clone();
                drop(me.update(cx, |p, cx| p.send(event, window, cx)))
            };
            let mut entry = match e.checked {
                Some(on) => Entry::check(e.label.clone(), on, run),
                None => Entry::item(e.label.clone(), run),
            };
            if let Some(name) = e.icon.as_deref().filter(|n| crate::icons::tabler(n).is_some()) {
                entry = entry.svg(format!("tabler/{name}.svg"));
            }
            if e.danger {
                entry = entry.danger();
            }
            entry.disabled(e.disabled)
        })
        .collect()
}

/// A theme's color by name, or `#rrggbb` / `#rrggbbaa`.
fn color(name: &str, cx: &App) -> Option<Hsla> {
    let theme = cx.theme();
    Some(match name {
        "background" => theme.background,
        "surface" => crate::style::tokens(cx).surface_raised,
        "hover" => theme.list_hover,
        "border" => theme.border,
        "foreground" => theme.foreground,
        "muted" => theme.muted_foreground,
        "accent" => theme.primary,
        "on-accent" => theme.title_bar,
        "danger" => theme.danger,
        "success" => theme.success,
        "warning" => theme.warning,
        other => return crate::style::hex(other),
    })
}

fn length(l: &Length) -> Option<gpui_kit::Length> {
    Some(match l {
        Length::Px(v) => px(*v).into(),
        Length::Relative(s) if s == "full" => relative(1.).into(),
        Length::Relative(s) => relative(s.strip_suffix('%')?.trim().parse::<f32>().ok()? / 100.).into(),
    })
}

/// `style` on `el`; what it leaves out stays.
fn styled<E: Styled + FluentBuilder>(mut el: E, s: &Style, cx: &App) -> E {
    match s.direction.as_deref() {
        Some("row") => el = el.flex().flex_row(),
        Some("column") => el = el.flex().flex_col(),
        _ => {}
    }
    if let Some(columns) = s.columns {
        el = el.grid().grid_cols(columns.clamp(1, 24));
    }
    let refinement = el.style();
    if let Some(v) = s.grow {
        refinement.flex_grow = Some(v);
        refinement.flex_basis = Some(px(0.).into());
    }
    if let Some(v) = s.shrink {
        refinement.flex_shrink = Some(if v { 1. } else { 0. });
    }
    el = el
        .when(s.wrap == Some(true), |e| e.flex_wrap())
        .when_some(s.gap, |e, v| e.gap(px(v)))
        .when_some(s.padding, |e, v| e.p(px(v)))
        .when_some(s.padding_x, |e, v| e.px(px(v)))
        .when_some(s.padding_y, |e, v| e.py(px(v)))
        .when_some(s.margin, |e, v| e.m(px(v)))
        .when_some(s.margin_x, |e, v| e.mx(px(v)))
        .when_some(s.margin_y, |e, v| e.my(px(v)))
        .when_some(s.width.as_ref().and_then(length), |e, v| e.w(v))
        .when_some(s.height.as_ref().and_then(length), |e, v| e.h(v))
        .when_some(s.min_width.as_ref().and_then(length), |e, v| e.min_w(v))
        .when_some(s.min_height.as_ref().and_then(length), |e, v| e.min_h(v))
        .when_some(s.max_width.as_ref().and_then(length), |e, v| e.max_w(v))
        .when_some(s.max_height.as_ref().and_then(length), |e, v| e.max_h(v))
        .when_some(s.bg.as_deref().and_then(|c| color(c, cx)), |e, v| e.bg(v))
        .when_some(s.color.as_deref().and_then(|c| color(c, cx)), |e, v| e.text_color(v))
        .when_some(s.border_color.as_deref().and_then(|c| color(c, cx)), |e, v| e.border_color(v))
        .when_some(s.radius, |e, v| e.rounded(px(v)))
        .when_some(s.opacity, |e, v| e.opacity(v.clamp(0., 1.)))
        .when_some(s.font_size, |e, v| e.text_size(px(v.clamp(6., 96.))))
        .when_some(s.line_height, |e, v| e.line_height(px(v)))
        .when_some(s.weight, |e, v| e.font_weight(FontWeight(v.clamp(100., 900.))))
        .when(s.mono == Some(true), |e| e.font_family("JetBrains Mono"))
        .when(s.italic == Some(true), |e| e.italic())
        .when(s.underline == Some(true), |e| e.underline())
        .when(s.strikethrough == Some(true), |e| e.line_through())
        .when(s.truncate == Some(true), |e| e.truncate())
        .when(s.shadow == Some(true), |e| e.shadow_md())
        .when(s.position.as_deref() == Some("absolute"), |e| e.absolute())
        .when_some(s.top, |e, v| e.top(px(v)))
        .when_some(s.left, |e, v| e.left(px(v)))
        .when_some(s.right, |e, v| e.right(px(v)))
        .when_some(s.bottom, |e, v| e.bottom(px(v)));
    if let Some(width) = s.border {
        let width: AbsoluteLength = px(width.clamp(0., 32.)).into();
        let edges = &mut el.style().border_widths;
        (edges.top, edges.right, edges.bottom, edges.left) = (Some(width), Some(width), Some(width), Some(width));
    }
    match s.align.as_deref() {
        Some("start") => el.style().align_items = Some(AlignItems::FlexStart),
        Some("center") => el.style().align_items = Some(AlignItems::Center),
        Some("end") => el.style().align_items = Some(AlignItems::FlexEnd),
        Some("stretch") => el.style().align_items = Some(AlignItems::Stretch),
        Some("baseline") => el.style().align_items = Some(AlignItems::Baseline),
        _ => {}
    }
    match s.justify.as_deref() {
        Some("start") => el.style().justify_content = Some(JustifyContent::Start),
        Some("center") => el.style().justify_content = Some(JustifyContent::Center),
        Some("end") => el.style().justify_content = Some(JustifyContent::End),
        Some("between") => el.style().justify_content = Some(JustifyContent::SpaceBetween),
        Some("around") => el.style().justify_content = Some(JustifyContent::SpaceAround),
        _ => {}
    }
    match s.cursor.as_deref() {
        Some("pointer") => el.style().mouse_cursor = Some(CursorStyle::PointingHand),
        Some("text") => el.style().mouse_cursor = Some(CursorStyle::IBeam),
        Some("grab") => el.style().mouse_cursor = Some(CursorStyle::OpenHand),
        _ => {}
    }
    el
}

fn icon(name: &str, size: f32, color: Hsla) -> Option<Svg> {
    crate::icons::tabler(name).map(|_| svg().path(format!("tabler/{name}.svg")).size(px(size)).flex_shrink_0().text_color(color))
}

/// In the Tab order, outlined while the keyboard is on it; GPUI clicks it on Enter and Space. A press with the pointer
/// leaves the focus where it was.
pub(super) fn reachable(el: Stateful<Div>, outline: Hsla) -> Stateful<Div> {
    el.tab_index(0).focus_visible(move |s| s.border_1().border_color(outline)).on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
}

/// The box of an editor or a diff: `height` (300 px), or what is left with `fill`.
fn code_frame(height: Option<f32>, fill: bool, in_row: bool, cx: &App) -> Div {
    div()
        .map(|d| if fill { d.flex_1().min_h(px(200.)) } else { d.h(px(height.unwrap_or(300.))).flex_shrink_0() })
        .map(|d| if in_row { d.flex_1().min_w(px(220.)) } else { d.w_full() })
        .overflow_hidden()
        .rounded(px(7.))
        .border_1()
        .border_color(cx.theme().border)
}

/// A field with its message under it, announced by screen readers; without one, the field alone.
fn with_error(control: Div, error: Option<&str>, in_row: bool, fill: bool, key: &SharedString, cx: &App) -> AnyElement {
    let Some(error) = error else { return control.into_any_element() };
    v_flex()
        .gap_1()
        .map(|d| if in_row { d.flex_1().min_w(px(140.)) } else { d.w_full() })
        .when(fill, |d| d.flex_1())
        .child(control)
        .child(LiveRegion::new(ElementId::Name(format!("{key}:error").into()), error.to_string()).text_size(px(11.)).text_color(cx.theme().danger))
        .into_any_element()
}

fn cells(columns: usize, cells: &[String]) -> Vec<Div> {
    (0..columns).map(|i| div().flex_1().min_w_0().px_2().py_1().truncate().child(cells.get(i).cloned().unwrap_or_default())).collect()
}

/// A plugin's link may only lead to a web page: no file, share or application scheme.
fn web_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !url.chars().any(char::is_control)
}

/// Markdown from a plugin (`source`): it loads no image (that would reach the network or the disk without the
/// permission; pictures are `Node::Image`), and a link opens only after the user has seen where it goes.
pub(crate) fn markdown(id: impl Into<ElementId>, text: impl Into<SharedString>, source: &str) -> TextView {
    let source = source.to_string();
    TextView::markdown(id, text).image_source(|_| ImageSource::Custom(Arc::new(|_, _| None))).on_link_click(move |url, event, window, cx| {
        if !matches!(event, ClickEvent::Mouse(m) if m.up.button == MouseButton::Right) {
            open_link(url, &source, window, cx);
        }
    })
}

/// A web page a plugin (`source`) points to, once the user has seen its address.
pub(crate) fn open_link(url: &str, source: &str, window: &mut Window, cx: &mut App) {
    if !web_link(url) {
        return;
    }
    let asked = dialog::confirm(
        dialog::Confirm {
            title: absinthe_i18n::tr!("rs.app.plugins.open_link").to_string(),
            code: Some(url.to_string()),
            note: Some(source.to_string()),
            confirm_label: absinthe_i18n::tr!("rs.app.plugins.open").to_string(),
            primary: true,
            ..Default::default()
        },
        window,
        cx,
    );
    let url = url.to_string();
    cx.spawn(async move |cx| {
        if asked.await == Ok(dialog::Answer::Yes) {
            cx.update(|cx| cx.open_url(&url));
        }
    })
    .detach();
}

impl PluginPanel {
    /// The whole view: by default a scrolling column, which its `style` may change.
    pub(super) fn draw(&self, cx: &mut Context<Self>) -> AnyElement {
        let style = self.view.style.clone().unwrap_or_default();
        let nodes = self.nodes(&self.view.items, &[], false, cx);
        let root = v_flex().id("plugin-panel").flex_1().min_h_0().w_full().p_4().gap_3();
        let root = if style.overflow.as_deref() == Some("hidden") { root.overflow_hidden() } else { root.overflow_y_scroll() };
        styled(root, &style, cx).children(nodes).into_any_element()
    }

    pub(super) fn nodes(&self, items: &[Node], path: &[usize], in_row: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        items.iter().enumerate().map(|(i, n)| self.node(n, &child(path, i), in_row, cx)).collect()
    }

    /// `n`, at `path` from the root; `in_row`: side by side with others.
    pub(super) fn node(&self, n: &Node, path: &[usize], in_row: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let key = element_key(path, None);
        match n {
            Node::Div(d) => self.boxed(d, path, cx),
            Node::Heading { text } => div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text.clone()).into_any_element(),
            Node::Text { text, muted } => div().when(*muted, |s| s.text_color(theme.muted_foreground)).child(text.clone()).into_any_element(),
            Node::Code { text, language: None } => div()
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(crate::style::tokens(cx).surface_raised)
                .p_2()
                .font_family("JetBrains Mono")
                .text_size(px(12.))
                .line_height(px(18.))
                .child(text.clone())
                .into_any_element(),
            Node::Code { text, language: Some(language) } => {
                // A fence longer than any the text holds.
                let fence = "`".repeat(text.split(|c| c != '`').map(str::len).max().unwrap_or(0).max(2) + 1);
                let language: String = language.chars().filter(|c| c.is_alphanumeric() || "-+#".contains(*c)).collect();
                markdown(ElementId::Name(key), format!("{fence}{language}\n{text}\n{fence}"), &self.plugin).text_size(px(12.)).into_any_element()
            }
            Node::Markdown { text } => markdown(ElementId::Name(key), text.clone(), &self.plugin).selectable(true).text_size(px(13.)).into_any_element(),
            Node::Input { id, fill, error, .. } => {
                let error = error.as_deref().filter(|e| !e.is_empty());
                let frame = div().rounded(px(8.)).border_1().border_color(if error.is_some() { theme.danger } else { theme.border }).bg(theme.background).px_2().text_size(px(13.));
                // In a row it takes what the others leave; with a message, `with_error`'s column does.
                let frame = if in_row && error.is_none() { frame.flex_1().min_w(px(140.)) } else { frame.w_full() };
                let control = match self.fields.get(id) {
                    Some(Field::Line(s)) => frame.h(px(30.)).flex().items_center().child(Input::new(s).appearance(false).px_0()),
                    Some(Field::Secret(s)) => frame.h(px(30.)).flex().items_center().child(Input::new(s).appearance(false).px_0().mask_toggle()),
                    Some(Field::Lines(s, _)) if *fill => frame.flex_1().min_h(px(80.)).py(px(6.)).child(Textarea::new(s).appearance(false).small().h(relative(1.))),
                    Some(Field::Lines(s, _)) => frame.py(px(6.)).child(Textarea::new(s).appearance(false).small()),
                    _ => frame,
                };
                with_error(control, error, in_row, *fill, &key, cx)
            }
            Node::Button { id, .. } => {
                let (b, id) = (self.pressable(n, key, cx), id.clone());
                b.when(!disabled(n), |b| b.on_click(cx.listener(move |this, _, window, cx| this.send(Event::new("click", id.clone()), window, cx)))).into_any_element()
            }
            Node::Checkbox { id, label, .. } => {
                let (id, on) = (id.clone(), self.values.get(id).is_some_and(|v| v == "true"));
                Checkbox::new(ElementId::Name(key)).label(label.clone()).checked(on).on_click(cx.listener(move |this, checked: &bool, window, cx| this.choose(&id, checked.to_string(), window, cx))).into_any_element()
            }
            Node::Switch { id, label, .. } => {
                let (id, on) = (id.clone(), self.values.get(id).is_some_and(|v| v == "true"));
                Switch::new(ElementId::Name(key)).label(label.clone()).checked(on).on_click(cx.listener(move |this, checked: &bool, window, cx| this.choose(&id, checked.to_string(), window, cx))).into_any_element()
            }
            Node::Radio { id, options, .. } => v_flex()
                .gap_1()
                .children(options.iter().enumerate().map(|(i, o)| {
                    let (id, value) = (id.clone(), o.id.clone());
                    Radio::new(ElementId::NamedInteger(key.clone(), i as u64))
                        .label(o.label.clone())
                        .checked(self.values.get(&id) == Some(&o.id))
                        .on_click(cx.listener(move |this, _, window, cx| this.choose(&id, value.clone(), window, cx)))
                }))
                .into_any_element(),
            Node::Select { id, options, placeholder, error, .. } => {
                let error = error.as_deref().filter(|e| !e.is_empty());
                let control = self.select(id, options, placeholder.as_deref().unwrap_or_default(), ElementId::Name(key.clone()), error.is_some(), cx);
                match error {
                    Some(_) => with_error(div().child(control), error, in_row, false, &key, cx),
                    None => control,
                }
            }
            Node::Number { id, placeholder, error, .. } => {
                let control = match self.fields.get(id) {
                    Some(Field::Number(s, _)) => Some(NumberInput::new(s).appearance(false).placeholder(placeholder.clone().unwrap_or_default())),
                    _ => None,
                };
                self.framed(control, error.as_deref(), in_row, &key, cx)
            }
            Node::Date { id, placeholder, error, .. } => {
                let control = match self.fields.get(id) {
                    Some(Field::Date(s, _)) => Some(DatePicker::new(s).appearance(false).cleanable(true).placeholder(placeholder.clone().unwrap_or_default())),
                    _ => None,
                };
                self.framed(control, error.as_deref(), in_row, &key, cx)
            }
            Node::Color { id, error, .. } => {
                let control = match self.fields.get(id) {
                    Some(Field::Color(s, _)) => Some(h_flex().px_1().gap_2().child(ColorPicker::new(s)).children(self.values.get(id).map(|v| div().font_family("JetBrains Mono").text_size(px(12.)).child(v.clone())))),
                    _ => None,
                };
                self.framed(control, error.as_deref(), in_row, &key, cx)
            }
            Node::Combobox { id, placeholder, error, .. } => {
                let control = match self.fields.get(id) {
                    Some(Field::Combobox(s, _)) => Some(Combobox::new(s).appearance(false).placeholder(placeholder.clone().unwrap_or_default())),
                    _ => None,
                };
                self.framed(control, error.as_deref(), in_row, &key, cx)
            }
            Node::Tabs { id, options, .. } => {
                // The first one until another is chosen.
                let chosen = self.values.get(id).filter(|v| options.iter().any(|o| o.id == **v)).or_else(|| options.first().map(|o| &o.id));
                segmented(cx)
                    .children(options.iter().enumerate().map(|(i, o)| {
                        let (id, value) = (id.clone(), o.id.clone());
                        reachable(segment(ElementId::NamedInteger(key.clone(), i as u64), o.label.clone(), chosen == Some(&o.id), cx), cx.theme().ring).on_click(cx.listener(move |this, _, window, cx| this.choose(&id, value.clone(), window, cx)))
                    }))
                    .into_any_element()
            }
            Node::Slider { id, .. } => div().when(in_row, |d| d.flex_1().min_w(px(120.))).when(!in_row, |d| d.w_full()).py_1().children(self.sliders.get(id).map(|s| Slider::new(&s.state))).into_any_element(),
            Node::List { id, items, fill, .. } => {
                if scrolls(items.len()) {
                    self.long(id, path, items.len(), *fill, cx).into_any_element()
                } else {
                    v_flex().w_full().children((0..items.len()).map(|i| self.row(n, path, i, false, cx))).into_any_element()
                }
            }
            Node::Table { id, columns, rows, fill, .. } => {
                let frame = v_flex().w_full().rounded(px(6.)).border_1().border_color(theme.border).text_size(px(12.));
                let head = h_flex().w_full().flex_shrink_0().bg(crate::style::tokens(cx).surface_raised).font_weight(FontWeight::SEMIBOLD).children(cells(columns.len(), columns));
                if scrolls(rows.len()) {
                    frame.map(|d| if *fill { d.flex_1().min_h(px(200.)) } else { d.flex_shrink_0() }).child(head).child(self.long(id, path, rows.len(), *fill, cx)).into_any_element()
                } else {
                    frame.child(head).children((0..rows.len()).map(|i| self.row(n, path, i, false, cx))).into_any_element()
                }
            }
            Node::Tree { id, fill, .. } => {
                let count = self.trees.get(path).map_or(0, Vec::len);
                if scrolls(count) {
                    self.long(id, path, count, *fill, cx).into_any_element()
                } else {
                    v_flex().w_full().children((0..count).map(|i| self.row(n, path, i, false, cx))).into_any_element()
                }
            }
            // Always its own rows: a console starts empty and fills.
            Node::Log { id, lines, fill, .. } => div()
                .w_full()
                .map(|d| if *fill { d.flex_1().min_h(px(200.)).flex().flex_col() } else { d.flex_shrink_0() })
                .rounded(px(6.))
                .border_1()
                .border_color(theme.border)
                .bg(crate::style::tokens(cx).surface_raised)
                .px_2()
                .font_family("JetBrains Mono")
                .text_size(px(12.))
                .line_height(px(18.))
                .child(self.long(id, path, lines.len(), *fill, cx))
                .into_any_element(),
            Node::Progress { value } => Progress::new(ElementId::Name(key)).value(value.clamp(0., 100.)).into_any_element(),
            Node::Badge { text, color: c } => {
                let tint = c.as_deref().and_then(|c| color(c, cx)).unwrap_or(theme.primary);
                div().flex_shrink_0().rounded(px(8.)).bg(tint.opacity(0.15)).text_color(tint).px_2().text_size(px(11.)).line_height(px(18.)).child(text.clone()).into_any_element()
            }
            Node::Icon { name, size, color: c } => {
                let tint = c.as_deref().and_then(|c| color(c, cx)).unwrap_or(theme.foreground);
                icon(name, size.unwrap_or(16.).clamp(8., 256.), tint).map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            Node::Image { data, width, height, .. } => match self.images.get(&hash(data)) {
                Some((image, _)) => img(image.clone()).max_w_full().when_some(*width, |i, v| i.w(px(v))).when_some(*height, |i, v| i.h(px(v))).into_any_element(),
                None => div().into_any_element(),
            },
            Node::Split { id, vertical, sizes, items } => {
                let name = SharedString::from(format!("plugin-split-{id}"));
                let group = if *vertical { v_resizable(name) } else { h_resizable(name) };
                let panels: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(i, n)| {
                        let inner = v_flex().id(ElementId::NamedInteger(key.clone(), i as u64)).size_full().overflow_y_scroll().p_2().gap_2().child(self.node(n, &child(path, i), false, cx));
                        let panel = resizable_panel().child(inner);
                        match sizes.get(i) {
                            Some(v) if *v > 0. => panel.size(px(*v)),
                            _ => panel,
                        }
                    })
                    .collect();
                div().w_full().flex_1().min_h(px(200.)).child(group.children(panels)).into_any_element()
            }
            Node::Canvas { id, width, height, shapes, pointer, zoom } => self.canvas(id, size(px(*width), px(*height)), shapes, (*pointer, *zoom), cx),
            Node::Row { items } => h_flex().w_full().flex_wrap().items_center().gap(px(6.)).children(self.nodes(items, path, true, cx)).into_any_element(),
            Node::Column { items } => v_flex().when(in_row, |d| d.flex_1().min_w_0()).gap_2().children(self.nodes(items, path, false, cx)).into_any_element(),
            Node::Chart { kind, labels, series, height, description } => super::chart::chart(*kind, labels, series, *height, description.as_deref(), key, |name| color(name, cx), cx)
                .when(in_row, |d| d.flex_1().min_w(px(220.)))
                .into_any_element(),
            Node::Editor { id, read_only, height, fill, .. } => {
                let editor = match self.fields.get(id) {
                    Some(Field::Code(state, _)) => Some(Editor::new(state).appearance(false).readonly(*read_only).size_full().text_size(px(12.5)).line_height(px(21.))),
                    _ => None,
                };
                code_frame(*height, *fill, in_row, cx).children(editor).into_any_element()
            }
            Node::Diff { id, height, fill, .. } => {
                let inside = match self.fields.get(id) {
                    Some(Field::Diff(Ok(state), _)) => Diff::new(state).size_full().into_any_element(),
                    Some(Field::Diff(Err(why), _)) => div().p_3().text_size(px(12.)).text_color(cx.theme().muted_foreground).child(why.clone()).into_any_element(),
                    _ => div().into_any_element(),
                };
                code_frame(*height, *fill, in_row, cx).child(inside).into_any_element()
            }
            Node::Spacer => div().flex_1().into_any_element(),
            Node::Collapsible { id, title, items, change, .. } => self.collapsible(id, title, items, *change, path, cx),
            Node::Rich { id, spans } => self.rich(id.as_deref(), spans, path, cx),
            Node::Menu { id, trigger, entries } => {
                let (me, id, entries) = (cx.entity().downgrade(), id.clone(), entries.clone());
                let button = self.pressable(trigger, key, cx);
                if disabled(trigger) {
                    return button.into_any_element();
                }
                menu::dropdown(button, false, move |_, _| menu_entries(&entries, &id, None, &me)).into_any_element()
            }
            Node::Popover { .. } => self.popover(n, path, key, cx),
            // The dialog itself is drawn over the window (`float`); here only its button, when it has one.
            Node::Dialog { id, trigger, change, .. } => match trigger {
                Some(trigger) => {
                    let (id, change) = (id.clone(), *change);
                    div().flex().flex_shrink_0().child(self.pressable(trigger, key, cx).when(!disabled(trigger), |b| b.on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.toggle(&id, true, true, change, window, cx);
                    }))))
                    .into_any_element()
                }
                None => div().into_any_element(),
            },
            // Always its own rows, whatever their number: each may be anything.
            Node::Virtual { id, rows, fill, .. } => self.long(id, path, rows.len(), *fill, cx).into_any_element(),
            Node::Separator => rule_h(0., cx).w_full().into_any_element(),
        }
    }

    /// The look of a button, without what a click does: the triggers of menus, popovers and dialogs take it too.
    pub(super) fn pressable(&self, n: &Node, key: SharedString, cx: &mut Context<Self>) -> Stateful<Div> {
        let Node::Button { label, primary, danger, ghost, icon: name, tooltip, .. } = n else { return div().id(ElementId::Name(key)) };
        let theme = cx.theme();
        let (variant, tint) = if *primary {
            (Variant::Primary, theme.title_bar)
        } else if *danger {
            (Variant::Destructive, theme.danger)
        } else if *ghost {
            (Variant::Ghost, theme.muted_foreground)
        } else {
            (Variant::Secondary, theme.foreground)
        };
        // The ring's color does not show on the accent.
        let outline = if *primary { theme.foreground } else { theme.ring };
        button(ElementId::Name(key), "", variant, true, cx)
            .when(disabled(n), |b| b.opacity(0.5))
            .when(!disabled(n), |b| reachable(b, outline))
            .when_some(name.as_deref().and_then(|n| icon(n, 15., tint)), |b, i| b.child(i))
            .when(!label.is_empty(), |b| b.child(label.clone()))
            .when(label.is_empty(), |b| b.px_2())
            .when_some(tooltip.clone(), |b, t| b.tooltip(move |window, cx| Tooltip::new(t.clone()).build(window, cx)))
    }

    fn collapsible(&self, id: &str, title: &str, items: &[Node], change: bool, path: &[usize], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let open = self.values.get(id).is_some_and(|v| v == "true");
        let (id, hover) = (id.to_string(), theme.list_hover);
        let header = h_flex()
            .id(ElementId::Name(element_key(path, None)))
            .w_full()
            .h(px(26.))
            .items_center()
            .gap_1()
            .rounded(px(6.))
            .hover(move |s| s.bg(hover))
            .font_weight(FontWeight::SEMIBOLD)
            .children(icon(if open { "chevron-down" } else { "chevron-right" }, 14., theme.muted_foreground))
            .child(div().min_w_0().truncate().child(title.to_string()))
            .on_click(cx.listener(move |this, _, window, cx| this.toggle(&id, !open, false, change, window, cx)));
        let header = reachable(header, theme.ring);
        let body = open.then(|| v_flex().w_full().pl(px(18.)).gap_2().children(self.nodes(items, path, false, cx)));
        v_flex().w_full().flex_shrink_0().gap_1().child(header).children(body).into_any_element()
    }

    fn rich(&self, id: Option<&str>, spans: &[Span], path: &[usize], cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (text, runs, clicks) = pieces(spans);
        let shown = spans.iter().filter(|s| !s.text.is_empty());
        let highlights: Vec<_> = runs
            .iter()
            .cloned()
            .zip(shown.clone())
            .map(|(range, s)| {
                let tint = s.color.as_deref().and_then(|c| color(c, cx)).or_else(|| s.link.is_some().then_some(theme.primary));
                let style = HighlightStyle {
                    color: tint,
                    background_color: s.bg.as_deref().and_then(|c| color(c, cx)),
                    font_weight: s.bold.then_some(FontWeight::BOLD),
                    font_style: s.italic.then_some(FontStyle::Italic),
                    underline: (s.underline || s.link.is_some()).then(|| UnderlineStyle { thickness: px(1.), ..Default::default() }),
                    strikethrough: s.strikethrough.then(|| StrikethroughStyle { thickness: px(1.), ..Default::default() }),
                    ..Default::default()
                };
                (range, style)
            })
            .collect();
        let mono: Vec<_> = runs.iter().cloned().zip(shown).filter(|(_, s)| s.mono).map(|(range, _)| (range, SharedString::from("JetBrains Mono"))).collect();
        let styled = StyledText::new(text).with_highlights(highlights).with_font_family_overrides(mono);
        let (ranges, actions): (Vec<_>, Vec<_>) = clicks.into_iter().unzip();
        let (me, id, source) = (cx.entity().downgrade(), id.unwrap_or_default().to_string(), self.plugin.clone());
        let text = InteractiveText::new(ElementId::Name(element_key(path, None)), styled).on_click(ranges, move |i, window, cx| match actions.get(i) {
            Some(Action::Click(item)) => drop(me.update(cx, |p, cx| p.send(Event::new("click", id.clone()).item(item.clone()), window, cx))),
            Some(Action::Link(url)) => open_link(url, &source, window, cx),
            None => {}
        });
        div().min_w_0().child(text).into_any_element()
    }

    /// A free box: its style, then what it answers to.
    fn boxed(&self, d: &Boxed, path: &[usize], cx: &mut Context<Self>) -> AnyElement {
        let in_row = d.style.direction.as_deref() == Some("row");
        let children = self.nodes(&d.items, path, in_row, cx);
        // A scrolled box keeps its place by its id; the others may share one (a « delete » per line).
        let scrolled = d.style.overflow.as_deref() == Some("scroll");
        let base = div().id(ElementId::Name(element_key(path, d.id.as_deref().filter(|_| scrolled)))).flex().flex_col();
        let mut el = styled(base, &d.style, cx);
        el = match d.style.overflow.as_deref() {
            Some("scroll") => el.overflow_scroll(),
            Some("hidden") => el.overflow_hidden(),
            _ => el,
        };
        if let Some(hover) = d.hover.clone() {
            let bg = hover.bg.as_deref().and_then(|c| color(c, cx));
            let fg = hover.color.as_deref().and_then(|c| color(c, cx));
            let border = hover.border_color.as_deref().and_then(|c| color(c, cx));
            el = el.hover(move |mut s| {
                if let Some(c) = bg {
                    s = s.bg(c);
                }
                if let Some(c) = fg {
                    s = s.text_color(c);
                }
                if let Some(c) = border {
                    s = s.border_color(c);
                }
                if let Some(v) = hover.opacity {
                    s = s.opacity(v);
                }
                if hover.underline == Some(true) {
                    s = s.underline();
                }
                s
            });
        }
        if let Some(text) = d.tooltip.clone() {
            // In the left column, beside the panel as the IDE's own: clear of the row's menu.
            el = match self.left {
                true => crate::ui::Tipped::tip(el, crate::ui::Side::Right, text, None::<&str>),
                false => el.tooltip(move |window, cx| Tooltip::new(text.clone()).build(window, cx)),
            };
        }
        if let Some(carried) = d.drag.clone() {
            el = el.on_drag(Carried(carried.into()), |carried, _, _, cx| cx.new(|_| carried.clone()));
        }
        let Some(id) = d.id.clone() else { return el.children(children).into_any_element() };
        if d.click {
            let id = id.clone();
            el = reachable(el, cx.theme().ring).cursor_pointer().on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.send(Event::new("click", id.clone()), window, cx);
            }));
        }
        if d.drop {
            let id = id.clone();
            let over = cx.theme().list_hover;
            el = el.drag_over::<Carried>(move |s, _, _, _| s.bg(over)).on_drop(cx.listener(move |this, carried: &Carried, window, cx| {
                cx.stop_propagation();
                this.send(Event::new("drop", id.clone()).item(carried.0.to_string()), window, cx);
            }));
        }
        if d.on_hover {
            let id = id.clone();
            el = el.on_hover(cx.listener(move |this, over: &bool, window, cx| this.send(Event::new("hover", id.clone()).item(if *over { "enter" } else { "leave" }), window, cx)));
        }
        if let Some(focus) = self.focuses.get(&id).filter(|_| !d.keys.is_empty() || d.on_focus) {
            let keys: Vec<(Keystroke, String)> = d.keys.iter().filter_map(|k| Some((Keystroke::parse_with_os(k, if crate::keymap::MAC { OperatingSystem::Mac } else { OperatingSystem::Windows }).ok()?, k.clone()))).collect();
            let id = id.clone();
            // `track_focus` takes the focus on a press, unless a field inside took it first.
            el = el
                .track_focus(focus)
                .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                    let pressed = &ev.keystroke;
                    let Some((_, name)) = keys.iter().find(|(k, _)| k.key == pressed.key && k.modifiers == pressed.modifiers) else { return };
                    cx.stop_propagation();
                    let mut event = Event::new("key", id.clone());
                    event.key = name.clone();
                    this.send(event, window, cx);
                }));
        }
        if !d.menu.is_empty() {
            let (id, labels) = (id.clone(), d.menu.clone());
            el = el.on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                Self::entries(&id, "", &labels, e.position, window, cx);
            }));
        }
        if !d.context.is_empty() {
            let (id, context) = (id.clone(), d.context.clone());
            el = el.on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                menu::show(menu_entries(&context, &id, None, &cx.entity().downgrade()), e.position, false, window, cx);
            }));
        }
        el.children(children).into_any_element()
    }

    /// The right-click menu of `item` of element `id`: each entry sends `menu`.
    fn entries(id: &str, item: &str, labels: &[String], at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let entries = labels
            .iter()
            .take(30)
            .enumerate()
            .map(|(index, label)| {
                let (me, id, item) = (me.clone(), id.to_string(), item.to_string());
                Entry::item(label.clone(), move |window, cx| {
                    let mut event = Event::new("menu", id.clone()).item(item.clone());
                    event.index = Some(index);
                    drop(me.update(cx, |p, cx| p.send(event, window, cx)))
                })
                .icon(IconName::Package)
            })
            .collect();
        menu::show(entries, at, false, window, cx);
    }

    /// An item of a list, a table or a tree chosen.
    fn pick(&mut self, id: &str, item: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(id, item.to_string());
        self.send(Event::new("select", id).item(item), window, cx);
        cx.notify();
    }

    /// A one-line field in the app's frame, with its message.
    fn framed(&self, control: Option<impl IntoElement>, error: Option<&str>, in_row: bool, key: &SharedString, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let error = error.filter(|e| !e.is_empty());
        let frame = div().h(px(30.)).flex().items_center().rounded(px(8.)).border_1().border_color(if error.is_some() { theme.danger } else { theme.border }).bg(theme.background).text_size(px(13.));
        let frame = if in_row && error.is_none() { frame.flex_1().min_w(px(140.)) } else { frame.w_full() };
        with_error(frame.children(control), error, in_row, false, key, cx)
    }

    fn select(&self, id: &str, options: &[Choice], placeholder: &str, key: ElementId, wrong: bool, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.values.get(id).and_then(|v| options.iter().find(|o| o.id == *v));
        let label = chosen.map_or_else(|| placeholder.to_string(), |o| o.label.clone());
        let trigger = button(key, "", Variant::Secondary, true, cx).child(label).children(icon("chevron-down", 14., cx.theme().muted_foreground))
            .when(wrong, |b| b.border_color(cx.theme().danger));
        let (me, id, options, chosen) = (cx.entity().downgrade(), id.to_string(), options.to_vec(), chosen.map(|o| o.id.clone()));
        menu::dropdown(trigger, false, move |_, _| {
            options
                .iter()
                .map(|o| {
                    let (me, id, value) = (me.clone(), id.clone(), o.id.clone());
                    Entry::check(o.label.clone(), chosen.as_ref() == Some(&o.id), move |window, cx| drop(me.update(cx, |p, cx| p.choose(&id, value.clone(), window, cx))))
                })
                .collect()
        })
        .into_any_element()
    }

    /// The `count` rows of the element at `path`, those in sight built.
    fn long(&self, id: &str, path: &[usize], count: usize, fill: bool, cx: &mut Context<Self>) -> UniformList {
        let (me, path) = (cx.entity().downgrade(), path.to_vec());
        let list = uniform_list(ElementId::Name(element_key(&path, Some(id))), count, move |range, _, cx| {
            me.update(cx, |this, cx| {
                let Some(node) = found(&this.view.items, &path) else { return Vec::new() };
                range.map(|i| this.row(node, &path, i, true, cx)).collect()
            })
            .unwrap_or_default()
        })
        .w_full();
        let list = match self.scrolls.get(id) {
            Some(scroll) => list.track_scroll(scroll),
            None => list,
        };
        // The column scrolls: without `flex_shrink_0` it would squeeze the rows away instead.
        // `fill` in a box the plugin made huge would build every row.
        if fill { list.flex_1().min_h(px(200.)).max_h(px(2000.)) } else { list.h(px(400.)).flex_shrink_0() }
    }

    /// Row `i` of a list, a table or a tree; `fixed`: every row of the same height.
    fn row(&self, node: &Node, path: &[usize], i: usize, fixed: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (hover, chosen) = (theme.list_hover, crate::style::tokens(cx).accent_muted);
        let none = || div().into_any_element();
        match node {
            Node::List { id, items, .. } => items.get(i).map_or_else(none, |item| self.list_item(id, item, i, fixed, cx)),
            Node::Table { id, columns, rows, .. } => rows.get(i).map_or_else(none, |r| {
                let (table, row) = (id.clone(), r.id.clone());
                h_flex()
                    .id(ElementId::NamedInteger(element_key(&[], Some(id)), i as u64))
                    .w_full()
                    .when(fixed, |s| s.h(px(28.)))
                    .border_t_1()
                    .border_color(theme.border)
                    .hover(move |s| s.bg(hover))
                    .when(self.values.get(id) == Some(&r.id), |s| s.bg(chosen))
                    .children(cells(columns.len(), &r.cells))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(&table, &row, window, cx)))
                    .into_any_element()
            }),
            Node::Tree { id, .. } => self.trees.get(path).and_then(|rows| rows.get(i)).map_or_else(none, |t| {
                let (tree, item) = (id.clone(), t.id.clone());
                let chevron = t.parent.then_some(if t.open { "chevron-down" } else { "chevron-right" });
                h_flex()
                    .id(ElementId::NamedInteger(element_key(&[], Some(id)), i as u64))
                    .w_full()
                    .h(px(24.))
                    .items_center()
                    .gap_1()
                    .rounded(px(6.))
                    .pl(px(6. + 14. * t.depth as f32))
                    .hover(move |s| s.bg(hover))
                    .when(self.values.get(id) == Some(&t.id), |s| s.bg(chosen))
                    .child(div().w(px(14.)).flex_shrink_0().children(chevron.and_then(|c| icon(c, 14., theme.muted_foreground))))
                    .children(t.icon.as_deref().and_then(|n| icon(n, 14., theme.muted_foreground)))
                    .child(div().min_w_0().truncate().child(t.label.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| this.pick(&tree, &item, window, cx)))
                    .into_any_element()
            }),
            Node::Virtual { rows, row_height, .. } => rows.get(i).map_or_else(none, |r| v_flex().w_full().h(px(*row_height)).overflow_hidden().child(self.node(r, &child(path, i), false, cx)).into_any_element()),
            // shortcut: a line too long is cut; no sideways scrolling.
            Node::Log { lines, .. } => div().h(px(18.)).w_full().whitespace_nowrap().overflow_hidden().child(lines.get(i).cloned().unwrap_or_default()).into_any_element(),
            _ => none(),
        }
    }

    fn list_item(&self, list: &str, item: &Item, i: usize, fixed: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (select_list, select_item) = (list.to_string(), item.id.clone());
        let (menu_list, menu_item, labels) = (list.to_string(), item.id.clone(), item.menu.clone());
        let on = self.values.get(list) == Some(&item.id);
        let (context, context_list, context_item) = (item.context.clone(), list.to_string(), item.id.clone());
        let (hover, chosen) = (theme.list_hover, crate::style::tokens(cx).accent_muted);
        h_flex()
            .id(ElementId::NamedInteger(element_key(&[], Some(list)), i as u64))
            .w_full()
            .min_h(px(26.))
            .when(fixed, |s| s.h(px(26.)))
            .items_center()
            .gap_2()
            .rounded(px(6.))
            .px_2()
            .hover(move |s| s.bg(hover))
            .when(on, |s| s.bg(chosen))
            .children(item.icon.as_deref().and_then(|n| icon(n, 14., theme.muted_foreground)))
            .child(div().min_w_0().truncate().child(item.label.clone()))
            .children(item.detail.clone().map(|d| div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(d)))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(&select_list, &select_item, window, cx)))
            .when(!labels.is_empty(), |s| {
                s.on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    Self::entries(&menu_list, &menu_item, &labels, e.position, window, cx);
                }))
            })
            .when(!context.is_empty(), |s| {
                s.on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    menu::show(menu_entries(&context, &context_list, Some(&context_item), &cx.entity().downgrade()), e.position, false, window, cx);
                }))
            })
            .into_any_element()
    }

    /// The shapes painted, the texts laid over them.
    fn canvas(&self, id: &str, extent: Size<Pixels>, shapes: &[Shape], (pointer, zoom): (bool, bool), cx: &mut Context<Self>) -> AnyElement {
        let bounds: Rc<Cell<Bounds<Pixels>>> = self.canvases.get(id).cloned().unwrap_or_default();
        let view: Option<Rc<Cell<Zoom>>> = self.zooms.get(id).filter(|_| zoom).cloned();
        let at = view.as_ref().map_or_else(Zoom::default, |v| v.get());
        let k = at.scale();
        let painted: Vec<(Shape, Hsla)> = shapes
            .iter()
            .filter_map(|s| {
                let (Shape::Rect { color: c, .. } | Shape::Circle { color: c, .. } | Shape::Path { color: c, .. } | Shape::Text { color: c, .. }) = s;
                Some((s.clone(), color(c, cx)?))
            })
            .collect();
        let texts: Vec<Div> = painted
            .iter()
            .filter_map(|(s, c)| match s {
                Shape::Text { x, y, text, size, .. } => Some(div().absolute().left(px(at.x + x * k)).top(px(at.y + y * k)).whitespace_nowrap().text_color(*c).text_size(px(size.unwrap_or(12.).clamp(6., 96.) * k)).child(text.clone())),
                _ => None,
            })
            .collect();
        let seen = bounds.clone();
        let fitting = view.clone();
        let drawing = gpui_kit::canvas(
            move |b, window, _| {
                seen.set(b);
                // Its texts are placed before the size is known: fitted here, drawn again.
                let Some(view) = &fitting else { return };
                let drawn = (f32::from(extent.width), f32::from(extent.height));
                if view.get().fitted != drawn {
                    view.set(Zoom::fit(drawn, (f32::from(b.size.width), f32::from(b.size.height))));
                    window.request_animation_frame();
                }
            },
            move |b, _, window, _| {
                let p = |x: f32, y: f32| b.origin + point(px(at.x + x * k), px(at.y + y * k));
                let length = |v: f32| px(v * k);
                for (shape, tint) in &painted {
                    match shape {
                        Shape::Rect { x, y, w, h, radius, .. } => window.paint_quad(fill(Bounds::new(p(*x, *y), size(length(*w), length(*h))), *tint).corner_radii(length(*radius))),
                        Shape::Circle { x, y, r, .. } => window.paint_quad(fill(Bounds::new(p(x - r, y - r), size(length(2. * r), length(2. * r))), *tint).corner_radii(length(*r))),
                        Shape::Path { points, width, closed, .. } => {
                            let Some(((x, y), rest)) = points.split_first() else { continue };
                            let mut path = if *closed { PathBuilder::fill() } else { PathBuilder::stroke(length(width.unwrap_or(1.))) };
                            path.move_to(p(*x, *y));
                            rest.iter().for_each(|(x, y)| path.line_to(p(*x, *y)));
                            if let Ok(path) = path.build() {
                                window.paint_path(path, *tint);
                            }
                        }
                        Shape::Text { .. } => {}
                    }
                }
            },
        )
        .size_full();
        let mut frame = div().id(SharedString::from(format!("plugin-canvas-{id}"))).relative().overflow_hidden().child(drawing).children(texts);
        frame = if zoom { frame.w_full().flex_1().min_h(px(300.)) } else { frame.flex_shrink_0().w(extent.width).h(extent.height) };
        if let Some(view) = view {
            // Where the drag was last seen, and how far it went: a press that barely moved is a click.
            let drag: Rc<Cell<Option<(Point<Pixels>, f32)>>> = self.drags.clone();
            let (wheeled, wheel_bounds) = (view.clone(), bounds.clone());
            let (pressed, moved, released) = (drag.clone(), drag.clone(), drag);
            let (panned, clicked, click_bounds, name) = (view.clone(), view, bounds, id.to_string());
            frame = frame
                .cursor_grab()
                .on_scroll(cx.listener(move |_, e: &ScrollEvent, _, cx| {
                    let from = e.position - wheel_bounds.get().origin;
                    let turned = f32::from(e.delta.pixel_delta(px(16.)).y);
                    wheeled.set(wheeled.get().wheel(turned, (f32::from(from.x), f32::from(from.y))));
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, _| pressed.set(Some((e.position, 0.))))
                .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                    let Some((last, far)) = moved.get().filter(|_| e.pressed_button == Some(MouseButton::Left)) else { return };
                    let step = e.position - last;
                    let (x, y) = (f32::from(step.x), f32::from(step.y));
                    moved.set(Some((e.position, far + x.abs() + y.abs())));
                    panned.set(panned.get().pan(x, y));
                    cx.notify();
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(move |this, e: &MouseUpEvent, window, cx| {
                    let click = released.take().is_some_and(|(_, far)| far < 4.);
                    if click && pointer {
                        let from = e.position - click_bounds.get().origin;
                        let mut event = Event::new("pointer", name.clone()).item("up");
                        event.at = Some(clicked.get().drawing((f32::from(from.x), f32::from(from.y))));
                        this.send(event, window, cx);
                    }
                }));
        } else if pointer {
            let send = |name: &'static str| {
                let (id, bounds) = (id.to_string(), bounds.clone());
                move |this: &mut Self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>| {
                    let from = position - bounds.get().origin;
                    let mut event = Event::new("pointer", id.clone()).item(name);
                    event.at = Some((f32::from(from.x), f32::from(from.y)));
                    this.send(event, window, cx);
                }
            };
            let (down, moved, up) = (send("down"), send("move"), send("up"));
            frame = frame
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, e: &MouseDownEvent, window, cx| down(this, e.position, window, cx)))
                .on_mouse_move(cx.listener(move |this, e: &MouseMoveEvent, window, cx| {
                    if e.pressed_button == Some(MouseButton::Left) {
                        moved(this, e.position, window, cx);
                    }
                }))
                .on_mouse_up(MouseButton::Left, cx.listener(move |this, e: &MouseUpEvent, window, cx| up(this, e.position, window, cx)));
        }
        frame.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use absinthe_plugins::view::TreeItem;

    #[test]
    fn long_lists_scroll_by_themselves() {
        assert!(!super::scrolls(200) && super::scrolls(201));
    }

    #[test]
    fn runs_cover_the_text() {
        use absinthe_plugins::view::Span;
        let span = |text: &str| Span { text: text.into(), ..Span::default() };
        let (text, runs, clicks) = super::pieces(&[Span { click: Some("x".into()), ..span("ab") }, span(""), span("cd")]);
        assert_eq!((text.as_str(), runs), ("abcd", vec![0..2, 2..4]));
        assert!(matches!(&clicks[..], [(r, super::Action::Click(x))] if *r == (0..2) && x == "x"));
    }

    #[test]
    fn a_closed_branch_is_not_listed() {
        let leaf = |id: &str, open, children| TreeItem { id: id.into(), open, children, ..Default::default() };
        let tree = [leaf("a", true, vec![leaf("b", false, vec![leaf("c", false, vec![])])])];
        let rows: Vec<_> = super::flatten(&tree).into_iter().map(|r| (r.depth, r.id, r.parent)).collect();
        assert_eq!(rows, [(0, "a".to_string(), true), (1, "b".to_string(), true)]);
    }

    #[test]
    fn an_element_keeps_its_key() {
        assert_eq!(super::element_key(&[0, 1], Some("q")), super::element_key(&[5], Some("q")));
        assert_ne!(super::element_key(&[0, 1], None), super::element_key(&[1, 0], None));
        assert_ne!(super::element_key(&[1], Some("2")), super::element_key(&[2], None));
    }

    #[test]
    fn only_web_links_open() {
        assert!(super::web_link("https://example.com/a") && super::web_link("HTTP://example.com"));
        for url in ["file:///etc/passwd", r"\\host\share", "vscode://x", "javascript:alert(1)", "https://a\nb", "example.com"] {
            assert!(!super::web_link(url), "{url}");
        }
    }
}
