//! A plugin's panel: its view, its components' states (kept per plugin and panel, `<data>/plugins/<id>/data/panel-<panel>.json`)
//! and the events on their way to the plugin, one at a time and in order. Drawn by `draw`.
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io::Cursor;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use absinthe_i18n::tr;
use absinthe_plugins::view::{self, Bound, Choice, Event, Node, Outcome, Resync, View};
use base64::Engine as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::diff::{DiffFile, DiffMode, DiffState};
use gpui_kit::component::input::{EditorState, InputEvent, InputState, NumberInputEvent, StepAction, TextareaState};
use gpui_kit::component::calendar::{Date, Matcher};
use gpui_kit::component::color_picker::{ColorPickerState};
use gpui_kit::component::combobox::{ComboboxEvent, ComboboxState};
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::IndexPath;
use gpui_kit::component::date_picker::{DateTime, DatePickerEvent, DatePickerState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;
use image::codecs::gif::GifDecoder;
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, ImageDecoder};

use super::draw::{shown_trees, TreeRow};
use crate::shell::Project;

pub(super) enum Field {
    Line(Entity<InputState>),
    /// Several lines; its height follows the space (`true`) or its `lines`.
    Lines(Entity<TextareaState>, bool),
    /// Typed hidden: its text is in `secrets`, never in `values`.
    Secret(Entity<InputState>),
    /// With the value the plugin last knew: typing is kept, `change` waits for the field to be validated.
    Number(Entity<InputState>, String),
    /// With the bounds and the format it was made with.
    Date(Entity<DatePickerState>, (Option<Bound>, Option<Bound>, String)),
    /// With the color the plugin knows.
    Color(Entity<ColorPickerState>, String),
    /// With its language.
    Code(Entity<EditorState>, String),
    /// The view made of a plugin's `diff`, or why there is none; with the hash of what it was made from.
    Diff(Result<Entity<DiffState>, SharedString>, u64),
    /// With the options it was made with.
    Combobox(Entity<ComboboxState<SearchableVec<Picked>>>, Vec<Choice>),
}

/// A choice as the searched list takes it: shown by its label, found by its id.
#[derive(Clone)]
pub(super) struct Picked(Choice);

impl SearchableListItem for Picked {
    type Value = String;

    fn title(&self) -> SharedString {
        self.0.label.clone().into()
    }

    fn value(&self) -> &String {
        &self.0.id
    }
}

/// `#rrggbb`; the alpha is dropped.
fn hex_of(color: Hsla) -> String {
    let c = Rgba::from(color);
    let byte = |v: f32| (v * 255.).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}

pub(super) struct SliderField {
    pub state: Entity<SliderState>,
    /// (min, max, step) it was made with.
    range: (f32, f32, f32),
}

pub struct PluginPanel {
    project: Project,
    /// The window's link to the plugins (`Project::plugin_window`).
    window_id: u64,
    pub plugin: String,
    pub panel: String,
    title: String,
    /// In the left column, under a heading of its own, like the IDE's panels.
    pub(super) left: bool,
    /// On screen: its group shows it.
    pub active: bool,
    /// The extension's name, on its dialogs.
    pub(super) name: String,
    /// The dialog or popover with the keyboard, and where it was.
    pub(super) floating: Option<(String, Option<FocusHandle>)>,
    pub(super) float_focus: FocusHandle,
    pub(super) view: View,
    /// Of the installed plugins, as last drawn: a secret does not outlive a change to them.
    generation: u64,
    /// Why the last answer could not be shown, or the call failed.
    error: Option<String>,
    pub(super) values: BTreeMap<String, String>,
    /// What the secret fields hold. Never written anywhere: `save_values` does not see it.
    secrets: BTreeMap<String, String>,
    pub(super) fields: HashMap<String, Field>,
    pub(super) sliders: HashMap<String, SliderField>,
    /// The focus of the boxes that take keys.
    pub(super) focuses: HashMap<String, FocusHandle>,
    /// The boxes whose focus is already listened to.
    watched: HashSet<String>,
    /// Which popovers and dialogs are open (`"true"`); never kept on disk.
    pub(super) shown: BTreeMap<String, String>,
    /// Where each canvas was last painted: what `pointer` events count from.
    pub(super) canvases: HashMap<String, Rc<Cell<Bounds<Pixels>>>>,
    /// Where each canvas with `zoom` is looked at.
    pub(super) zooms: HashMap<String, Rc<Cell<super::zoom::Zoom>>>,
    /// The drag under way on one of them.
    pub(super) drags: Rc<Cell<Option<(Point<Pixels>, f32)>>>,
    /// The view's pictures, decoded once, by the hash of their data.
    pub(super) images: HashMap<u64, (Arc<Image>, u64)>,
    /// Each tree's shown rows, made with the view.
    pub(super) trees: HashMap<Vec<usize>, Vec<TreeRow>>,
    /// Where each long list, table or tree is scrolled.
    pub(super) scrolls: HashMap<String, UniformListScrollHandle>,
    /// An event is with the plugin; the next ones wait their turn.
    busy: bool,
    /// What happens when an update does not fit the view.
    sync: Resync,
    queue: VecDeque<Event>,
    /// Whether the plugin declared this panel at the last frame: back after a « Désactiver », the panel asks again.
    declared: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for PluginPanel {}

pub(super) fn hash(data: &str) -> u64 {
    let mut h = DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

/// Forgets the popovers and dialogs the view no longer has.
fn prune_shown(items: &[Node], shown: &mut BTreeMap<String, String>) {
    let mut has = HashSet::new();
    view::walk(items, &mut |n| {
        if let Node::Popover { id, .. } | Node::Dialog { id, .. } = n {
            has.insert(id);
        }
    });
    shown.retain(|id, _| has.contains(id));
}

/// The ids of the elements on screen: what a closed popover or dialog holds is not.
fn drawn<'a>(items: &'a [Node], shown: &BTreeMap<String, String>) -> HashSet<&'a str> {
    let mut found = HashSet::new();
    for n in items {
        found.extend(n.ident());
        let closed = matches!(n, Node::Popover { id, .. } | Node::Dialog { id, .. } if shown.get(id).map(String::as_str) != Some("true"));
        if !closed {
            found.extend(drawn(n.items(), shown));
        }
    }
    found
}

/// A color is told once chosen: not while the palette is open (its sliders move), and only if it is another one.
fn color_to_tell(open: bool, now: &str, known: &str) -> bool {
    !open && now != known
}

/// The states an event takes to the plugin: the open popovers and dialogs, the components' own (which win over a
/// popover's of the same id), numbers within their bounds, and the secrets on a click or a submit only.
fn event_values(event: &Event, items: &[Node], shown: &BTreeMap<String, String>, kept: &BTreeMap<String, String>, secrets: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut values = shown.clone();
    values.extend(kept.clone());
    view::clamp_numbers(items, &mut values);
    if event.carries_secrets() {
        values.extend(secrets.clone());
    }
    values
}

/// One step up or down from what a number field holds (nothing counts as 0), within its bounds.
fn step_number(text: &str, step: f32, up: bool, min: Option<f64>, max: Option<f64>) -> String {
    let text = view::number_value(text, None, None);
    let by = step.to_string();
    let decimals = |s: &str| s.split_once('.').map_or(0, |(_, d)| d.len());
    let places = decimals(&text).max(decimals(&by)).min(17);
    // From the step's text: an `f32`'s 0.1 is not an `f64`'s.
    let by: f64 = by.parse().unwrap_or(1.);
    let from: f64 = text.parse().unwrap_or(0.);
    view::number_value(&format!("{:.places$}", if up { from + by } else { from - by }), min, max)
}

/// The bounds and the step of the number field `id`.
fn number_of(items: &[Node], id: &str) -> (Option<f64>, Option<f64>, f32) {
    let mut found = (None, None, 1.);
    let bound = |b: &Option<Bound>| match b {
        Some(Bound::Number(v)) => Some(*v),
        _ => None,
    };
    view::walk(items, &mut |n| {
        if let Node::Number { id: i, min, max, step, .. } = n
            && i == id
        {
            found = (bound(min), bound(max), step.unwrap_or(1.));
        }
    });
    found
}

/// The log `id` stays at its end as lines arrive, unless the user scrolled up.
fn follow_end(scrolls: &mut HashMap<String, UniformListScrollHandle>, id: &str, lines: usize, follow: bool) {
    let scroll = scrolls.entry(id.to_string()).or_default();
    let handle = scroll.0.borrow().base_handle.clone();
    if follow && lines > 0 && -handle.offset().y >= handle.max_offset().y - px(2.) {
        scroll.scroll_to_item(lines - 1, ScrollStrategy::Bottom);
    }
}

/// The pixels one view's pictures may decode to, all together: 8,192 × 4,096 (128 MB).
const MAX_PIXELS: u64 = 1 << 25;

/// A view's picture and the pixels it decodes to, read before it is drawn; `None` above `budget`: a few bytes can
/// claim gigabytes. An SVG may hold no picture or entity: they would read files or hide that claim.
pub(crate) fn picture(data: &str, format: &str, budget: u64) -> Option<(Image, u64)> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    let (format, pixels) = match format {
        "png" => (ImageFormat::Png, raster(&bytes, image::ImageFormat::Png)?),
        "jpeg" | "jpg" => (ImageFormat::Jpeg, raster(&bytes, image::ImageFormat::Jpeg)?),
        "gif" => (ImageFormat::Gif, frames(GifDecoder::new(Cursor::new(&bytes)).ok()?, budget)?),
        "webp" => {
            let decoder = WebPDecoder::new(Cursor::new(&bytes)).ok()?;
            let pixels = if decoder.has_animation() { frames(decoder, budget)? } else { raster(&bytes, image::ImageFormat::WebP)? };
            (ImageFormat::Webp, pixels)
        }
        "svg" => {
            let text = std::str::from_utf8(&bytes).ok()?.to_ascii_lowercase();
            if ["image", "<!doctype", "<!entity"].iter().any(|w| text.contains(w)) {
                return None;
            }
            let size = usvg::Tree::from_data(&bytes, &usvg::Options::default()).ok()?.size();
            // Drawn at twice its size.
            (ImageFormat::Svg, (size.width() as f64 * size.height() as f64 * 4.) as u64)
        }
        _ => return None,
    };
    (pixels <= budget).then(|| (Image::from_bytes(format, bytes), pixels))
}

/// From the header alone.
fn raster(bytes: &[u8], format: image::ImageFormat) -> Option<u64> {
    let (w, h) = image::ImageReader::with_format(Cursor::new(bytes), format).into_dimensions().ok()?;
    Some(w as u64 * h as u64)
}

/// Every frame of an animation is kept: counted by decoding, never past `budget`.
fn frames<'a>(decoder: impl ImageDecoder + AnimationDecoder<'a>, budget: u64) -> Option<u64> {
    let (w, h) = decoder.dimensions();
    let each = w as u64 * h as u64;
    let room = budget.checked_div(each)?;
    if room == 0 {
        return None;
    }
    let count = decoder.into_frames().take(room as usize + 1).count() as u64;
    Some(each * count)
}

impl PluginPanel {
    pub fn new(project: Project, window_id: u64, plugin: String, panel: String, title: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let generation = project.shell().plugins_generation();
        let name = project.shell().plugin_store().list().into_iter().find(|i| i.manifest.id == plugin).map_or_else(|| plugin.clone(), |i| i.manifest.name);
        let left = project.shell().plugins_merged(Some(&project.root)).panels.iter().any(|p| p.plugin == plugin && p.item.id == panel && p.item.left());
        let mut this = Self {
            left,
            active: false,
            name,
            floating: None,
            float_focus: cx.focus_handle(),
            project,
            window_id,
            plugin,
            panel,
            title,
            view: View::default(),
            error: None,
            values: BTreeMap::new(),
            secrets: BTreeMap::new(),
            fields: HashMap::new(),
            sliders: HashMap::new(),
            generation,
            focuses: HashMap::new(),
            watched: HashSet::new(),
            shown: BTreeMap::new(),
            canvases: HashMap::new(),
            zooms: HashMap::new(),
            drags: Default::default(),
            images: HashMap::new(),
            trees: HashMap::new(),
            scrolls: HashMap::new(),
            busy: false,
            sync: Resync::default(),
            queue: VecDeque::new(),
            declared: true,
            focus: cx.focus_handle(),
            _subs: Vec::new(),
        };
        this.values = std::fs::read(this.values_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        this.send(Event::new("open", ""), window, cx);
        this
    }

    fn data(&self) -> PathBuf {
        self.project.shell().plugin_store().root().join(&self.plugin).join("data")
    }

    fn values_file(&self) -> PathBuf {
        self.data().join(format!("panel-{}.json", self.panel))
    }

    fn save_values(&self) {
        let _ = std::fs::create_dir_all(self.data());
        // The text typed is the user's: a failure to keep it loses nothing of this run.
        let _ = std::fs::write(self.values_file(), serde_json::to_vec(&self.values).unwrap_or_default());
    }

    /// Keeps a component's new state.
    pub(super) fn keep(&mut self, id: &str, value: String) {
        // A secret field's text never comes here; this holds it if something else tries.
        if view::secret_ids(&self.view.items).contains(id) {
            return;
        }
        if self.values.get(id) != Some(&value) {
            self.values.insert(id.to_string(), value);
            self.save_values();
        }
    }

    /// The user chose `value` in component `id`: kept, and told to the plugin.
    pub(super) fn choose(&mut self, id: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        self.keep(id, value.clone());
        self.send(Event::new("change", id).item(value), window, cx);
        cx.notify();
    }

    /// The user opened or closed a popover or a dialog (`floating`), or a collapsible; `change`: the plugin asked to know.
    pub(super) fn toggle(&mut self, id: &str, open: bool, floating: bool, change: bool, window: &mut Window, cx: &mut Context<Self>) {
        if floating {
            self.shown.insert(id.to_string(), open.to_string());
        } else {
            self.keep(id, open.to_string());
        }
        if change {
            let event = Event::new("change", id).item(open.to_string());
            self.send(if floating && !open { event.closing() } else { event }, window, cx);
        }
        cx.notify();
    }

    /// `event` to the plugin's code, after those before it.
    pub(super) fn send(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        if event.name == "open" {
            self.sync.asked();
        }
        view::enqueue(&mut self.queue, event);
        self.next(window, cx);
    }

    /// The oldest waiting event; its answer, a view, replaces this one.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(event) = self.queue.pop_front() else { return };
        self.busy = true;
        let opening = event.name == "open";
        let context = view::context(&self.project.root, absinthe_i18n::language(), cx.theme().mode.is_dark());
        // A click or Enter does not leave the number fields: what they show is what goes.
        if event.by_user() {
            self.settle_numbers(window, cx);
        }
        let values = event_values(&event, &self.view.items, &self.shown, &self.values, &self.secrets);
        let gesture = event.gesture();
        // The file the user is on, for `active-document` and `selection`.
        let editor = cx.try_global::<crate::workbench::group::LastFile>().and_then(|l| l.0.get(&window.window_handle())?.upgrade());
        let (file, selection) = editor.map(|e| (Some(e.read(cx).path().to_path_buf()), e.read(cx).selection(cx))).unwrap_or_default();
        let asking = self.project.plugin_panel_message(self.window_id, self.plugin.clone(), self.panel.clone(), event.json(&values, &context), event.by_user(), file, selection);
        cx.spawn_in(window, async move |this, cx| {
            let answer = asking.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match answer {
                    Some(Ok(Some(view))) => this.show(&view, opening, gesture, window, cx),
                    Some(Ok(None)) | None => {
                        if opening {
                            this.sync.answered();
                        }
                    }
                    Some(Err(e)) => {
                        if opening {
                            this.sync.answered();
                        }
                        this.error = Some(e);
                    }
                }
                this.next(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A view or a partial update from the plugin (its answer, or `post-to-panel`); a refused one leaves the panel as it
    /// was and is written to the plugin's journal. `opening`: the answer to `open`; `gesture`: the answer to something
    /// the user did, which may open a popover or a dialog.
    pub fn show(&mut self, json: &str, opening: bool, gesture: bool, window: &mut Window, cx: &mut Context<Self>) {
        let log = |this: &Self, e: &str| absinthe_plugins::host::append_log(&this.data(), &format!("{} : {e}", this.panel));
        let view::Received { view, brought, whole: _ } = match self.sync.take(&mut self.view, json, opening) {
            Outcome::Show(received) => *received,
            Outcome::Appended => {
                view::walk(&self.view.items, &mut |n| {
                    if let Node::Log { id, lines, follow, .. } = n {
                        follow_end(&mut self.scrolls, id, lines.len(), *follow);
                    }
                });
                return cx.notify();
            }
            Outcome::Ask(e) => {
                log(self, &e);
                return self.send(Event::new("open", ""), window, cx);
            }
            Outcome::Drop => return,
            Outcome::Error { shown, logged } => {
                log(self, &logged);
                self.error = Some(shown);
                return cx.notify();
            }
        };
        let before = self.values.clone();
        let gave = view::settle(&brought, &mut self.values, &mut self.secrets, &mut self.shown, gesture);
        view::keep_newer(&self.queue, &before, &mut self.values);
        if self.values != before {
            self.save_values();
        }
        // A secret goes with its field.
        let secret = view::secret_ids(&view.items);
        self.secrets.retain(|id, _| secret.contains(id.as_str()));
        // A picker goes with its element: left open, it would hold its popover or dialog open.
        let mut here = HashSet::new();
        view::walk(&view.items, &mut |n| here.extend(n.ident()));
        self.fields.retain(|id, f| match f {
            Field::Secret(_) => secret.contains(id.as_str()),
            Field::Date(..) | Field::Color(..) | Field::Combobox(..) | Field::Code(..) | Field::Diff(..) => here.contains(id.as_str()),
            Field::Line(_) | Field::Lines(..) | Field::Number(..) => true,
        });
        let mut images = HashMap::new();
        let mut budget = MAX_PIXELS;
        view::walk(&view.items, &mut |node| match node {
            Node::Input { id, placeholder, lines, fill, secret, .. } => self.input(id, placeholder.as_deref().unwrap_or_default(), lines.unwrap_or(1), *fill, *secret, window, cx),
            Node::Number { id, placeholder, .. } => self.number(id, placeholder.as_deref().unwrap_or_default(), gave.contains(id), window, cx),
            Node::Date { id, min, max, .. } => self.date(id, (min.clone(), max.clone()), window, cx),
            Node::Color { id, .. } => self.color(id, window, cx),
            Node::Combobox { id, options, .. } => self.combobox(id, options, window, cx),
            Node::Editor { id, language, .. } => self.editor(id, language.as_deref().unwrap_or("text"), window, cx),
            Node::Diff { id, before, after, patch, path, split, .. } => self.diff(id, (before.as_deref(), after.as_deref(), patch.as_deref()), path.as_deref().unwrap_or("file"), *split, cx),
            Node::Slider { id, min, max, step, .. } => self.slider(id, (*min, *max, step.unwrap_or(1.)), window, cx),
            Node::Div(d) if !d.keys.is_empty() || d.on_focus => {
                if let Some(id) = &d.id {
                    let focus = self.focuses.entry(id.clone()).or_insert_with(|| cx.focus_handle()).clone();
                    if d.on_focus && self.watched.insert(id.clone()) {
                        let (within, without) = (id.clone(), id.clone());
                        self._subs.push(cx.on_focus_in(&focus, window, move |this, window, cx| this.send(Event::new("focus", within.clone()), window, cx)));
                        self._subs.push(cx.on_focus_out(&focus, window, move |this, _, window, cx| this.send(Event::new("blur", without.clone()), window, cx)));
                    }
                }
            }
            Node::Canvas { id, .. } => {
                self.canvases.entry(id.clone()).or_default();
                self.zooms.entry(id.clone()).or_default();
            }
            // Where its button is: a press there is not « outside ».
            Node::Popover { id, .. } => {
                self.canvases.entry(format!("popover:{id}")).or_default();
            }
            Node::Image { data, format, .. } => {
                let key = hash(data);
                let known = self.images.get(&key).cloned();
                if let Some((image, pixels)) = known.filter(|(_, pixels)| *pixels <= budget).or_else(|| picture(data, format, budget).map(|(i, p)| (Arc::new(i), p))) {
                    // The same picture twice is decoded once.
                    if images.insert(key, (image, pixels)).is_none() {
                        budget -= pixels;
                    }
                }
            }
            Node::List { id, .. } | Node::Table { id, .. } | Node::Virtual { id, .. } => {
                self.scrolls.entry(id.clone()).or_default();
            }
            Node::Log { id, lines, follow, .. } => follow_end(&mut self.scrolls, id, lines.len(), *follow),
            Node::Tree { id, .. } => {
                self.scrolls.entry(id.clone()).or_default();
            }
            _ => {}
        });
        prune_shown(&view.items, &mut self.shown);
        (self.images, self.trees) = (images, shown_trees(&view.items));
        (self.view, self.error) = (view, None);
        cx.notify();
    }

    /// The field of input `id`, with the kept text.
    #[allow(clippy::too_many_arguments)]
    fn input(&mut self, id: &str, placeholder: &str, lines: u32, fill: bool, secret: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = if secret { &self.secrets } else { &self.values }.get(id).cloned().unwrap_or_default();
        let several = fill || lines > 1;
        match self.fields.get(id) {
            // The same kind of field as before: only its text may change.
            Some(Field::Line(s)) if !several && !secret => {
                let s = s.clone();
                if s.read(cx).value().as_ref() != text {
                    s.update(cx, |s, cx| s.set_value(text, window, cx));
                }
                return;
            }
            Some(Field::Secret(s)) if secret => {
                let s = s.clone();
                if s.read(cx).value().as_ref() != text {
                    s.update(cx, |s, cx| s.set_value(text, window, cx));
                }
                return;
            }
            Some(Field::Lines(s, was)) if several && *was == fill => {
                let s = s.clone();
                if s.read(cx).value().as_ref() != text {
                    s.update(cx, |s, cx| s.set_value(text, window, cx));
                }
                return;
            }
            _ => {}
        }
        let id = id.to_string();
        let (placeholder, rows) = (placeholder.to_string(), lines.clamp(1, 60) as usize);
        let field = if secret {
            let state = cx.new(|cx| InputState::new(window, cx).masked(true).placeholder(placeholder));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            let name = id.clone();
            self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let value = s.read(cx).value().to_string();
                    this.secrets.insert(name.clone(), value);
                }
                InputEvent::PressEnter { .. } => this.send(Event::new("submit", name.clone()), window, cx),
                _ => {}
            }));
            Field::Secret(state)
        } else if several {
            let state = cx.new(|cx| {
                let state = TextareaState::new(window, cx).placeholder(placeholder);
                if fill { state } else { state.auto_grow(rows, rows) }
            });
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            let name = id.clone();
            self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    let value = s.read(cx).value().to_string();
                    this.typed(&name, value, window, cx);
                }
            }));
            Field::Lines(state, fill)
        } else {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            let name = id.clone();
            self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let value = s.read(cx).value().to_string();
                    this.typed(&name, value, window, cx);
                }
                InputEvent::PressEnter { .. } => this.send(Event::new("submit", name.clone()), window, cx),
                _ => {}
            }));
            Field::Line(state)
        };
        self.fields.insert(id, field);
    }

    fn typed(&mut self, id: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        // A text set by the view is not the user's typing.
        if self.values.get(id).map_or(value.is_empty(), |kept| *kept == value) {
            return;
        }
        self.keep(id, value);
        let mut follows = false;
        view::walk(&self.view.items, &mut |n| follows |= matches!(n, Node::Input { id: i, change: true, .. } | Node::Editor { id: i, change: true, .. } if i == id));
        if follows {
            self.send(Event::new("change", id), window, cx);
        }
    }

    /// The editor `id`, with the kept text.
    fn editor(&mut self, id: &str, language: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.values.get(id).cloned().unwrap_or_default();
        if let Some(Field::Code(state, was)) = self.fields.get(id)
            && was == language
        {
            let state = state.clone();
            if state.read(cx).value().as_ref() != text {
                state.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            return;
        }
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(language.to_string())
                .soft_wrap(false)
                .folding(false)
                .indent_guides(false)
                .active_line_only_when_focused(true)
                .scroll_beyond_last_line(Some(0))
                .searchable(true)
                .byte_limit(view::MAX_CODE)
        });
        state.update(cx, |s, cx| s.set_value(text, window, cx));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| {
            if matches!(ev, InputEvent::Change) {
                let value = s.read(cx).value().to_string();
                this.typed(&name, value, window, cx);
            }
        }));
        self.fields.insert(id.to_string(), Field::Code(state, language.to_string()));
    }

    /// The comparison `id`, made again only when what it compares changes.
    fn diff(&mut self, id: &str, (before, after, patch): (Option<&str>, Option<&str>, Option<&str>), path: &str, split: bool, cx: &mut Context<Self>) {
        let mut h = DefaultHasher::new();
        (before, after, patch, path, split).hash(&mut h);
        let key = h.finish();
        if matches!(self.fields.get(id), Some(Field::Diff(_, was)) if *was == key) {
            return;
        }
        let patch = patch.map_or_else(|| super::code::patch_of(before.unwrap_or_default(), after.unwrap_or_default(), path), str::to_string);
        let made = match DiffFile::parse(&patch) {
            _ if patch.trim().is_empty() => Err(tr!("pluginPanel.no_difference").into()),
            Ok(files) => Ok(cx.new(|cx| DiffState::new(files, cx).with_mode(if split { DiffMode::Split } else { DiffMode::Unified }))),
            Err(e) => Err(tr!("pluginPanel.unreadable_patch", e = e).into()),
        };
        self.fields.insert(id.to_string(), Field::Diff(made, key));
    }

    /// The field of number `id`, with the kept text.
    fn number(&mut self, id: &str, placeholder: &str, gave: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.values.get(id).cloned().unwrap_or_default();
        if let Some(Field::Number(s, known)) = self.fields.get_mut(id) {
            let s = s.clone();
            // What the user typed and has not validated is still news to the plugin.
            if gave {
                *known = text.clone();
            }
            if s.read(cx).value().as_ref() != text {
                s.update(cx, |s, cx| s.set_value(text, window, cx));
            }
            return;
        }
        let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_string()));
        state.update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let typed = s.read(cx).value().to_string();
                this.keep(&name, typed);
            }
            InputEvent::Blur | InputEvent::PressEnter { .. } => {
                let (min, max, _) = number_of(&this.view.items, &name);
                let value = view::number_value(s.read(cx).value().as_ref(), min, max);
                this.commit_number(&name, value, window, cx);
            }
            _ => {}
        }));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &NumberInputEvent, window, cx| {
            let NumberInputEvent::Step(action) = ev;
            let (min, max, step) = number_of(&this.view.items, &name);
            let value = step_number(s.read(cx).value().as_ref(), step, *action == StepAction::Increment, min, max);
            this.commit_number(&name, value, window, cx);
        }));
        self.fields.insert(id.to_string(), Field::Number(state, text));
    }

    /// The number is validated: shown as the plugin gets it, and told if it changed.
    fn commit_number(&mut self, id: &str, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Field::Number(state, known)) = self.fields.get_mut(id) else { return };
        let (state, changed) = (state.clone(), *known != value);
        *known = value.clone();
        state.update(cx, |s, cx| {
            if s.value().as_ref() != value {
                s.set_value(value.clone(), window, cx);
            }
        });
        if changed {
            self.choose(id, value, window, cx);
        } else {
            self.keep(id, value);
        }
    }

    /// Every number field within its bounds, shown so.
    fn settle_numbers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.values.clone();
        view::clamp_numbers(&self.view.items, &mut self.values);
        if self.values == before {
            return;
        }
        self.save_values();
        for (id, field) in &mut self.fields {
            if let Field::Number(state, known) = field
                && let Some(value) = self.values.get(id)
                && before.get(id) != Some(value)
            {
                *known = value.clone();
                state.update(cx, |s, cx| s.set_value(value.clone(), window, cx));
            }
        }
    }

    /// The picker of date `id`, with the kept day.
    fn date(&mut self, id: &str, bounds: (Option<Bound>, Option<Bound>), window: &mut Window, cx: &mut Context<Self>) {
        // The picker's own `jiff` (1.x, not the app's): the type comes from where the day goes.
        let day = |s: &str| s.parse().ok();
        let chosen = Date::Single(self.values.get(id).and_then(|v| day(v)));
        let with = (bounds.0, bounds.1, tr!("rs.app.plugins.date_format").to_string());
        if let Some(Field::Date(state, was)) = self.fields.get(id)
            && *was == with
        {
            state.clone().update(cx, |s, cx| {
                if s.date() != chosen {
                    s.set_date(chosen, window, cx);
                }
            });
            return;
        }
        let bound = |b: &Option<Bound>| match b {
            Some(Bound::Date(d)) => day(d),
            _ => None,
        };
        let (min, max) = (bound(&with.0), bound(&with.1));
        // The week starts as the language has it: a Monday or a Sunday, of the picker's own type.
        let first = day(if absinthe_i18n::language() == "fr" { "2024-01-01" } else { "2023-12-31" }).unwrap().weekday();
        let state = cx.new(|cx| DatePickerState::new(window, cx).first_day_of_week(first).date_format(with.2.clone()).disabled_matcher(Matcher::custom(move |d| min.is_some_and(|m| *d < m) || max.is_some_and(|m| *d > m))));
        state.update(cx, |s, cx| s.set_date(chosen, window, cx));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, _, ev: &DatePickerEvent, window, cx| {
            let DatePickerEvent::Change(at) = ev;
            let value = match at {
                DateTime::Single(Some(at)) => at.date().to_string(),
                _ => String::new(),
            };
            this.choose(&name, value, window, cx);
        }));
        self.fields.insert(id.to_string(), Field::Date(state, with));
    }

    /// The picker of color `id`, with the kept one.
    fn color(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.values.get(id).and_then(|v| crate::style::hex(v));
        let set = |state: &Entity<ColorPickerState>, window: &mut Window, cx: &mut Context<Self>| {
            state.update(cx, |s, cx| match chosen {
                Some(c) if s.value().map(hex_of) != Some(hex_of(c)) => s.set_value(c, window, cx),
                None if s.value().is_some() => s.clear_value(window, cx),
                _ => {}
            });
        };
        let kept = chosen.map(hex_of).unwrap_or_default();
        if let Some(Field::Color(state, known)) = self.fields.get_mut(id) {
            let state = state.clone();
            // Not under the user's hand.
            if !state.read(cx).is_open() {
                *known = kept;
                set(&state, window, cx);
            }
            return;
        }
        let state = cx.new(|cx| ColorPickerState::new(window, cx));
        set(&state, window, cx);
        let name = id.to_string();
        // Not on `ColorPickerEvent::Change`: it also comes at each move of a slider.
        self._subs.push(cx.observe_in(&state, window, move |this, s, window, cx| {
            let picker = s.read(cx);
            let (open, now) = (picker.is_open(), picker.value().map(hex_of).unwrap_or_default());
            let Some(Field::Color(_, known)) = this.fields.get_mut(&name) else { return };
            if color_to_tell(open, &now, known) {
                *known = now.clone();
                this.choose(&name, now, window, cx);
            }
        }));
        self.fields.insert(id.to_string(), Field::Color(state, kept));
    }

    /// The searched list `id`, with the kept choice.
    fn combobox(&mut self, id: &str, options: &[Choice], window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.values.get(id).filter(|v| options.iter().any(|o| o.id == **v)).cloned();
        if let Some(Field::Combobox(state, was)) = self.fields.get(id)
            && was == options
        {
            state.clone().update(cx, |s, cx| {
                if s.selected_value() != chosen {
                    s.set_selected_values(chosen.as_slice(), window, cx);
                }
            });
            return;
        }
        let at = chosen.and_then(|v| options.iter().position(|o| o.id == v));
        let items = SearchableVec::new(options.iter().cloned().map(Picked).collect::<Vec<_>>());
        let state = cx.new(|cx| ComboboxState::new(items, at.map(IndexPath::new).into_iter().collect(), window, cx).searchable(true));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, _, ev: &ComboboxEvent<SearchableVec<Picked>>, window, cx| {
            // `Confirm` also comes when the list is only closed.
            if let ComboboxEvent::Change(values) = ev {
                this.choose(&name, values.first().cloned().unwrap_or_default(), window, cx);
            }
        }));
        self.fields.insert(id.to_string(), Field::Combobox(state, options.to_vec()));
    }

    /// Whether a calendar, a palette or a searched list is open: a press in it is not « outside » what holds it.
    pub(super) fn widget_open(&self, cx: &App) -> bool {
        let drawn = drawn(&self.view.items, &self.shown);
        self.fields.iter().filter(|(id, _)| drawn.contains(id.as_str())).any(|(_, f)| match f {
            Field::Date(s, _) => s.read(cx).is_open(),
            Field::Color(s, _) => s.read(cx).is_open(),
            Field::Combobox(s, _) => s.read(cx).is_open(),
            Field::Line(_) | Field::Lines(..) | Field::Secret(_) | Field::Number(..) | Field::Code(..) | Field::Diff(..) => false,
        })
    }

    fn slider(&mut self, id: &str, range: (f32, f32, f32), window: &mut Window, cx: &mut Context<Self>) {
        let (min, max, step) = range;
        let value = self.values.get(id).and_then(|v| v.parse::<f32>().ok()).unwrap_or(min).clamp(min, max);
        if let Some(slider) = self.sliders.get(id).filter(|s| s.range == range) {
            let state = slider.state.clone();
            state.update(cx, |s, cx| {
                if s.value().end() != value {
                    s.set_value(value, window, cx);
                }
            });
            return;
        }
        let state = cx.new(|_| SliderState::new().min(min).max(max).step(step).default_value(value));
        let name = id.to_string();
        self._subs.push(cx.subscribe_in(&state, window, move |this, _, ev: &SliderEvent, window, cx| match ev {
            SliderEvent::Change(v) => {
                this.keep(&name, v.end().to_string());
                cx.notify();
            }
            SliderEvent::Release(v) => {
                let v = v.end().to_string();
                this.choose(&name, v, window, cx);
            }
        }));
        self.sliders.insert(id.to_string(), SliderField { state, range });
    }
}

impl Focusable for PluginPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for PluginPanel {
    fn panel_name(&self) -> &'static str {
        "plugin"
    }

    fn set_active(&mut self, active: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !active {
            self.close_floating(window, cx);
        }
        self.active = active;
        cx.notify();
    }

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "plugin".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "plugin": self.plugin, "panel": self.panel, "title": self.title })) }
    }
}

impl Panel for PluginPanel {
    fn title(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let merged = self.project.shell().plugins_merged(Some(&self.project.root));
        let icon = merged.panels.iter().find(|p| p.plugin == self.plugin && p.item.id == self.panel).and_then(|p| p.item.icon.as_ref()).and_then(|icon| match icon.ends_with(".svg") {
            true => merged.panel_icons.get(&format!("{}/{}", self.plugin, self.panel)).map(|svg| SharedString::from(crate::plugins::panel_icon(svg))),
            false => crate::icons::tabler(icon).map(|_| format!("tabler/{icon}.svg").into()),
        });
        let muted = cx.theme().muted_foreground;
        gpui_kit::component::h_flex().gap_2().min_w_0().children(icon.map(|path| svg().path(path).size(px(14.)).flex_shrink_0().text_color(muted))).child(div().truncate().child(self.title.clone()))
    }

    fn title_bar(&self, _: &App) -> bool {
        !self.left
    }
}

impl PluginPanel {
    /// A left panel's heading (it drags the panel), with the view's buttons and menus.
    fn heading(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let actions: Vec<AnyElement> = self.view.header.iter().enumerate().map(|(i, n)| self.node(n, &[usize::MAX, i], true, cx)).collect();
        let heading = gpui_kit::component::h_flex()
            .id("plugin-heading")
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_2()
            .pl(px(14.))
            .pr(px(10.))
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(theme.muted_foreground)
            .child(div().flex_1().min_w_0().truncate().child(self.title.to_uppercase()))
            .children(actions);
        gpui_kit::component::dock::header_drag(heading, cx.entity_id(), cx)
    }
}

impl Render for PluginPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        // The panel of a plugin turned off or removed says so.
        let declared = self.project.shell().plugins_merged(Some(&self.project.root)).panels.iter().any(|p| p.plugin == self.plugin && p.item.id == self.panel);
        if declared && !self.declared {
            self.error = None;
            self.send(Event::new("open", ""), window, cx);
        }
        self.declared = declared;
        if !declared {
            self.shown.clear();
        }
        // Not only when seen disabled: a tab in the background misses an extension turned off then on again.
        let generation = self.project.shell().plugins_generation();
        if !declared || generation != self.generation {
            self.generation = generation;
            self.secrets.clear();
            for field in self.fields.values() {
                if let Field::Secret(state) = field {
                    state.update(cx, |s, cx| s.set_value("", window, cx));
                }
            }
        }
        self.focus_floating(window, cx);
        // What one frame costs (building, layout, paint), asked for with `ABSINTHE_PANEL_TIMING`: painted last, so after all.
        let timing = std::env::var_os("ABSINTHE_PANEL_TIMING").map(|_| {
            let (start, panel) = (std::time::Instant::now(), self.panel.clone());
            gpui_kit::canvas(|_, _, _| (), move |_, _, _, _| tracing::info!("panel {panel}: frame {:?}", start.elapsed())).absolute().size_0()
        });
        let heading = self.left.then(|| self.heading(cx).into_any_element());
        let content = if declared { Some(self.draw(cx)) } else { None };
        let dialog = if declared { self.dialog(window, cx) } else { None };
        gpui_kit::component::v_flex()
            .size_full()
            .track_focus(&self.focus)
            .bg(theme.background)
            .text_size(px(13.))
            .children(heading)
            .children((!declared).then(|| div().p_4().text_size(px(12.)).text_color(theme.muted_foreground).child(format!("{} {} {}", tr!("pluginPanel.the_panel_of"), self.plugin, tr!("pluginPanel.is_not_available_plugin_disabled")))))
            .children(self.error.clone().filter(|_| declared).map(|e| div().px_4().pt_2().text_size(px(12.)).text_color(theme.danger).child(e)))
            // The view is the plugin's: whatever it positions or shifts stays inside the panel.
            .children(content.map(|c| gpui_kit::component::v_flex().relative().flex_1().min_h_0().overflow_hidden().child(c)))
            .children(dialog)
            .children(timing)
    }
}

#[cfg(test)]
mod tests {
    use super::{picture, MAX_PIXELS};
    use base64::Engine as _;
    use std::io::Cursor;

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn a_number_steps_without_float_noise() {
        let step = |text, by, up| super::step_number(text, by, up, Some(0.), Some(10.));
        assert_eq!(step("0.2", 0.1, true), "0.3");
        assert_eq!(step("1,5", 1., false), "0.5");
        assert_eq!(step("10", 1., true), "10");
        assert_eq!(step("", 1., true), "1");
        assert_eq!(step("", 1., false), "0");
        // A plugin may give any number of decimals: the precision asked of `format!` is bounded.
        let long = format!("1.{}", "0".repeat(70_000));
        assert_eq!(step(long.as_str(), 1., true).parse(), Ok(2.0_f64));
    }

    #[test]
    fn a_secret_goes_with_a_click_only() {
        use super::view::Event;
        let view = super::view::parse(r#"{"items":[{"type":"input","id":"t","secret":true},{"type":"number","id":"n","max":10}]}"#).unwrap();
        let kept = [("n".to_string(), "99".to_string())].into();
        let secrets = [("t".to_string(), "s3cret".to_string())].into();
        let of = |name| super::event_values(&Event::new(name, "x"), &view.items, &Default::default(), &kept, &secrets);
        assert_eq!(of("click").get("t").map(String::as_str), Some("s3cret"));
        assert_eq!(of("click")["n"], "10");
        assert!(!of("change").contains_key("t"));
    }

    #[test]
    fn a_picker_in_a_closed_dialog_is_not_drawn() {
        let view = super::view::parse(r#"{"items":[{"type":"date","id":"a"},{"type":"dialog","id":"d","title":"D","items":[{"type":"color","id":"c"}]}]}"#).unwrap();
        let of = |open: &str| {
            let mut ids: Vec<String> = super::drawn(&view.items, &[("d".to_string(), open.to_string())].into()).into_iter().map(String::from).collect();
            ids.sort();
            ids
        };
        assert_eq!(of("false"), ["a", "d"]);
        assert_eq!(of("true"), ["a", "c", "d"]);
    }

    #[test]
    fn a_color_is_told_once_its_palette_closes() {
        let tell = |open, now: &str, known: &str| super::color_to_tell(open, now, known);
        assert!(!tell(true, "#112233", ""), "a drag in the sliders");
        assert!(tell(false, "#112233", ""));
        assert!(!tell(false, "#112233", "#112233"), "the alpha alone moved");
    }

    #[test]
    fn only_known_floating_states_are_kept() {
        let view = super::view::parse(r#"{"items":[{"type":"collapsible","id":"c","title":"C","items":[{"type":"popover","id":"p","trigger":{"type":"button","id":"b"},"items":[]}]}]}"#).unwrap();
        let mut shown = ["p", "c", "gone"].map(|id| (id.to_string(), "true".to_string())).into();
        super::prune_shown(&view.items, &mut shown);
        assert_eq!(shown.keys().collect::<Vec<_>>(), ["p"]);
    }

    #[test]
    fn pictures_are_bounded_before_decoding() {
        let svg = |side: u32, inside: &str| b64(format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}">{inside}</svg>"#).as_bytes());
        assert_eq!(picture(&svg(10, ""), "svg", MAX_PIXELS).map(|p| p.1), Some(400));
        assert!(picture(&svg(100_000, ""), "svg", MAX_PIXELS).is_none());
        assert!(picture(&svg(10, r#"<image href="C:/secret.png"/>"#), "svg", MAX_PIXELS).is_none());

        let mut png = Vec::new();
        image::DynamicImage::new_rgba8(20, 10).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(picture(&b64(&png), "png", 200).map(|p| p.1), Some(200));
        assert!(picture(&b64(&png), "png", 199).is_none());

        let mut gif = Vec::new();
        image::codecs::gif::GifEncoder::new(&mut gif).encode_frames((0..3).map(|_| image::Frame::new(image::RgbaImage::new(10, 10)))).unwrap();
        assert_eq!(picture(&b64(&gif), "gif", 300).map(|p| p.1), Some(300));
        assert!(picture(&b64(&gif), "gif", 299).is_none());
    }
}
