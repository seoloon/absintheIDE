//! A plugin's panel: its view, its components' states (kept per plugin and panel, `<data>/plugins/<id>/data/panel-<panel>.json`)
//! and the events on their way to the plugin, one at a time and in order. Drawn by `draw`.
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use absinthe_i18n::tr;
use absinthe_plugins::view::{self, Event, Node, View};
use base64::Engine as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::component::slider::{SliderEvent, SliderState};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::shell::Project;

pub(super) enum Field {
    Line(Entity<InputState>),
    /// Several lines; its height follows the space (`true`) or its `lines`.
    Lines(Entity<TextareaState>, bool),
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
    pub(super) view: View,
    /// Why the last answer could not be shown, or the call failed.
    error: Option<String>,
    pub(super) values: BTreeMap<String, String>,
    pub(super) fields: HashMap<String, Field>,
    pub(super) sliders: HashMap<String, SliderField>,
    /// The focus of the boxes that take keys.
    pub(super) focuses: HashMap<String, FocusHandle>,
    /// Where each canvas was last painted: what `pointer` events count from.
    pub(super) canvases: HashMap<String, Rc<Cell<Bounds<Pixels>>>>,
    /// The view's pictures, decoded once, by the hash of their data.
    pub(super) images: HashMap<u64, Arc<Image>>,
    /// An event is with the plugin; the next ones wait their turn.
    busy: bool,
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

fn picture(data: &str, format: &str) -> Option<Image> {
    let format = match format {
        "png" => ImageFormat::Png,
        "jpeg" | "jpg" => ImageFormat::Jpeg,
        "gif" => ImageFormat::Gif,
        "webp" => ImageFormat::Webp,
        "svg" => ImageFormat::Svg,
        _ => return None,
    };
    Some(Image::from_bytes(format, base64::engine::general_purpose::STANDARD.decode(data).ok()?))
}

impl PluginPanel {
    pub fn new(project: Project, window_id: u64, plugin: String, panel: String, title: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            project,
            window_id,
            plugin,
            panel,
            title,
            view: View::default(),
            error: None,
            values: BTreeMap::new(),
            fields: HashMap::new(),
            sliders: HashMap::new(),
            focuses: HashMap::new(),
            canvases: HashMap::new(),
            images: HashMap::new(),
            busy: false,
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

    /// `event` to the plugin's code, after those before it.
    pub(super) fn send(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match self.queue.back_mut() {
            Some(last) if last.superseded_by(&event) => *last = event,
            _ => self.queue.push_back(event),
        }
        self.next(window, cx);
    }

    /// The oldest waiting event; its answer, a view, replaces this one.
    fn next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(event) = self.queue.pop_front() else { return };
        self.busy = true;
        let context = view::context(&self.project.root, absinthe_i18n::language(), cx.theme().mode.is_dark());
        let asking = self.project.plugin_panel_message(self.window_id, self.plugin.clone(), self.panel.clone(), event.json(&self.values, &context));
        cx.spawn_in(window, async move |this, cx| {
            let answer = asking.await;
            this.update_in(cx, |this, window, cx| {
                this.busy = false;
                match answer {
                    Some(Ok(Some(view))) => this.show(&view, window, cx),
                    Some(Ok(None)) | None => {}
                    Some(Err(e)) => this.error = Some(e),
                }
                this.next(window, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A view from the plugin (its answer, or `post-to-panel`); an invalid one leaves the panel as it was and is written to
    /// the plugin's journal.
    pub fn show(&mut self, json: &str, window: &mut Window, cx: &mut Context<Self>) {
        let view = match view::parse(json) {
            Ok(v) => v,
            Err(e) => {
                absinthe_plugins::host::append_log(&self.data(), &format!("{} : {e}", self.panel));
                self.error = Some(e);
                return cx.notify();
            }
        };
        let before = self.values.clone();
        view::settle(&view, &mut self.values);
        if self.values != before {
            self.save_values();
        }
        let mut images = HashMap::new();
        view::walk(&view.items, &mut |node| match node {
            Node::Input { id, placeholder, lines, fill, .. } => self.input(id, placeholder.as_deref().unwrap_or_default(), lines.unwrap_or(1), *fill, window, cx),
            Node::Slider { id, min, max, step, .. } => self.slider(id, (*min, *max, step.unwrap_or(1.)), window, cx),
            Node::Div(d) if !d.keys.is_empty() => {
                if let Some(id) = &d.id {
                    self.focuses.entry(id.clone()).or_insert_with(|| cx.focus_handle());
                }
            }
            Node::Canvas { id, .. } => {
                self.canvases.entry(id.clone()).or_default();
            }
            Node::Image { data, format, .. } => {
                let key = hash(data);
                if let Some(image) = self.images.get(&key).cloned().or_else(|| picture(data, format).map(Arc::new)) {
                    images.insert(key, image);
                }
            }
            _ => {}
        });
        self.images = images;
        (self.view, self.error) = (view, None);
        cx.notify();
    }

    /// The field of input `id`, with the kept text.
    fn input(&mut self, id: &str, placeholder: &str, lines: u32, fill: bool, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.values.get(id).cloned().unwrap_or_default();
        let several = fill || lines > 1;
        match self.fields.get(id) {
            // The same kind of field as before: only its text may change.
            Some(Field::Line(s)) if !several => {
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
        let field = if several {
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
        view::walk(&self.view.items, &mut |n| follows |= matches!(n, Node::Input { id: i, change: true, .. } if i == id));
        if follows {
            self.send(Event::new("change", id), window, cx);
        }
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

    fn dump(&self, _: &App) -> PanelState {
        PanelState { panel_name: "plugin".into(), children: Vec::new(), info: PanelInfo::Panel(serde_json::json!({ "plugin": self.plugin, "panel": self.panel, "title": self.title })) }
    }
}

impl Panel for PluginPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.title.clone()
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
        let content = if declared { Some(self.draw(cx)) } else { None };
        gpui_kit::component::v_flex()
            .size_full()
            .track_focus(&self.focus)
            .bg(theme.background)
            .text_size(px(13.))
            .children((!declared).then(|| div().p_4().text_size(px(12.)).text_color(theme.muted_foreground).child(format!("{} {} {}", tr!("pluginPanel.the_panel_of"), self.plugin, tr!("pluginPanel.is_not_available_plugin_disabled")))))
            .children(self.error.clone().filter(|_| declared).map(|e| div().px_4().pt_2().text_size(px(12.)).text_color(theme.danger).child(e)))
            .children(content)
    }
}
