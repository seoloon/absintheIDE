//! What the windows show of the plugins: permissions as the user reads them, the plugins' shortcuts,
//! a file's language for `when = "language:<id>"`, and the plugins' panels, drawn from the view their code answers
//! (`absinthe_plugins::view`) with the app's own components.
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use absinthe_i18n::tr;
use absinthe_plugins::contributions::Merged;
use absinthe_plugins::view::{self, Event, Item, Node, View};
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent, PanelInfo, PanelState};
use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::keymap;
use crate::shell::Project;
use crate::ui::menu::{self, Entry};
use crate::ui::{button, rule_h, Variant};

/// A permission as the user reads it before accepting (`permissionText`).
pub fn permission_text(permission: &str) -> String {
    let (kind, what) = permission.split_once(':').unwrap_or((permission, ""));
    match kind {
        "process" => tr!("permissionText.run_the_program_not_isolated", what = what),
        "network" => tr!("permissionText.contact_on_the_internet", what = what),
        "fs" if what == "project:write" => tr!("permissionText.modify_project_files").into(),
        "fs" => tr!("permissionText.read_project_files").into(),
        "documents" => tr!("permissionText.read_open_documents").into(),
        "secrets" => tr!("permissionText.keep_its_own_secrets_in").into(),
        _ => permission.into(),
    }
}

/// A file's language for `when = "language:<id>"` (`languageId`): the extension, except where the id differs from it.
pub fn language_id(path: &Path) -> String {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let id = match ext.as_str() {
        "rs" => "rust",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "md" => "markdown",
        "py" => "python",
        "rb" => "ruby",
        "sh" => "shellscript",
        "yml" => "yaml",
        _ => return plugin_lang(path).map_or(ext, |l| l.id.clone()),
    };
    id.into()
}

static SNIPPETS: std::sync::OnceLock<Vec<absinthe_plugins::contributions::Snippet>> = std::sync::OnceLock::new();
static LANGS: std::sync::OnceLock<Vec<PluginLang>> = std::sync::OnceLock::new();

/// A language a plugin declares, as the editor uses it.
pub struct PluginLang {
    pub id: String,
    pub name: String,
    pub extensions: Vec<String>,
    /// The editor's grammar for it (a built-in one, or the plugin's own named by `id`).
    pub mode: Option<&'static str>,
    pub comment: Option<&'static str>,
    /// (tab size, hard tabs).
    pub indent: Option<(usize, bool)>,
    /// The asset path of its file icon (`tabler/<name>.svg`, or `plugin-icons/<id>.svg`).
    pub icon: Option<&'static str>,
}

static ICON_SVGS: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();

/// The SVG of a plugin's own file icon (`plugin-icons/<id>.svg`).
pub fn plugin_icon_svg(id: &str) -> Option<&'static [u8]> {
    ICON_SVGS.get()?.get(id).map(|s| s.as_bytes())
}

/// The file icon the plugin of `ext` (an extension, lowercase) gives.
pub fn icon_of_ext(ext: &str) -> Option<&'static str> {
    LANGS.get()?.iter().find(|l| l.extensions.iter().any(|e| e == ext))?.icon
}

/// What the active plugins give the editor, read once at start: their snippets and languages. A grammar of their own is
/// handed to the highlighter before any file is colored.
pub fn set_coloring(snippets: Vec<absinthe_plugins::contributions::Snippet>, langs: Vec<absinthe_plugins::contributions::Lang>) {
    let _ = SNIPPETS.set(snippets);
    gpui_kit::component::highlighter::register_syntax("powershell", include_str!("../assets/powershell.sublime-syntax").into());
    // Leaked once: the editor names a grammar and a comment token by `&'static str`.
    let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
    let mut svgs = HashMap::new();
    let langs = langs
        .into_iter()
        .map(|l| {
            // A Tabler icon of the IDE by name, else the plugin's own SVG; neither: the plain file icon.
            let icon = match (l.icon.filter(|n| crate::icons::tabler(n).is_some()), l.icon_svg) {
                (Some(name), _) => Some(leak(format!("tabler/{name}.svg"))),
                (None, Some(svg)) => {
                    svgs.insert(l.id.clone(), svg);
                    Some(leak(format!("plugin-icons/{}.svg", l.id)))
                }
                _ => None,
            };
            let mode = match (l.grammar, l.highlight) {
                (Some(text), _) => {
                    gpui_kit::component::highlighter::register_syntax(&l.id, text);
                    Some(leak(l.id.clone()))
                }
                (None, h) => h.map(leak),
            };
            PluginLang { name: l.name.unwrap_or_else(|| l.id.clone()), extensions: l.extensions.iter().map(|e| e.trim_start_matches('.').to_lowercase()).collect(), mode, comment: l.comment.map(leak), indent: l.tab_size.map(|n| (n, l.hard_tabs)), icon, id: l.id }
        })
        .collect();
    let _ = ICON_SVGS.set(svgs);
    let _ = LANGS.set(langs);
}

/// The plugin language of a file, from its extension.
pub fn plugin_lang(path: &Path) -> Option<&'static PluginLang> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    LANGS.get()?.iter().find(|l| l.extensions.contains(&ext))
}

/// The plugins' snippets for a language id (`language_id`).
pub fn snippets_for(language: &str) -> impl Iterator<Item = &'static absinthe_plugins::contributions::Snippet> + '_ {
    SNIPPETS.get().into_iter().flatten().filter(move |s| s.language == language)
}

/// A snippet body ready to insert: its text, and its tab stops (byte ranges of the text) in the order Tab visits them,
/// `$0` (or the end of the text) last.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    pub stops: Vec<std::ops::Range<usize>>,
}

/// `$1`, `${1:default}`, `${1|a,b|}` and `$0` of a VS Code snippet body. A second `$1` (a mirror) is plain empty text.
// shortcut: no variables (`$TM_FILENAME`) and mirrors do not follow the first one; add them if a plugin asks.
pub fn snippet_expand(body: &str) -> Expansion {
    fn walk(body: &str, out: &mut String, stops: &mut Vec<(u32, std::ops::Range<usize>)>) {
        let mut it = body.chars().peekable();
        while let Some(c) = it.next() {
            if c != '$' {
                out.push(c);
                continue;
            }
            match it.peek().copied() {
                Some(d) if d.is_ascii_digit() => {
                    let mut n = 0u32;
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        n = n.saturating_mul(10).saturating_add(d.to_digit(10).unwrap_or(0));
                    }
                    stops.push((n, out.len()..out.len()));
                }
                Some('{') => {
                    it.next();
                    let (mut inner, mut depth) = (String::new(), 1);
                    for x in it.by_ref() {
                        depth += (x == '{') as i32 - (x == '}') as i32;
                        if depth == 0 {
                            break;
                        }
                        inner.push(x);
                    }
                    let digits: String = inner.chars().take_while(char::is_ascii_digit).collect();
                    let rest = &inner[digits.len()..];
                    let start = out.len();
                    if let Some(t) = rest.strip_prefix(':') {
                        walk(t, out, stops);
                    } else if let Some(t) = rest.strip_prefix('|') {
                        out.push_str(t.trim_end_matches('|').split(',').next().unwrap_or_default());
                    }
                    if let Ok(n) = digits.parse() {
                        stops.push((n, start..out.len()));
                    }
                }
                _ => out.push('$'),
            }
        }
    }
    let (mut text, mut found) = (String::new(), Vec::new());
    walk(body, &mut text, &mut found);
    // `$0` after every other; a number once (its first place).
    found.sort_by_key(|(n, _)| (*n == 0, *n));
    found.dedup_by_key(|(n, _)| *n);
    let final_stop = found.iter().any(|(n, _)| *n == 0);
    let mut stops: Vec<_> = found.into_iter().map(|(_, r)| r).collect();
    if !final_stop {
        stops.push(text.len()..text.len());
    }
    Expansion { text, stops }
}

/// A plugin's keys (`Combo`), as GPUI names the key.
#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    /// Cmd too off macOS, where it is a key of its own.
    ctrl: bool,
    cmd: bool,
    shift: bool,
    alt: bool,
    key: String,
}

/// Named keys: GPUI's name, the English and French names (written and shown), other accepted names (`NAMED`).
const NAMED: &[&[&str]] = &[
    &["space", "Space", "Espace", " "],
    &["enter", "Enter", "Entrée", "return"],
    &["tab", "Tab", "Tab"],
    &["escape", "Esc", "Échap", "echap"],
    &["backspace", "Backspace", "Retour arrière", "retour"],
    &["delete", "Del", "Suppr"],
    &["insert", "Ins", "Inser"],
    &["home", "Home", "Début", "debut"],
    &["end", "End", "Fin"],
    &["pageup", "Page Up", "Page préc.", "pgup"],
    &["pagedown", "Page Down", "Page suiv.", "pgdn"],
    &["up", "Up", "Haut", "arrowup"],
    &["down", "Down", "Bas", "arrowdown"],
    &["left", "Left", "Gauche", "arrowleft"],
    &["right", "Right", "Droite", "arrowright"],
];

/// `"Ctrl+Maj+K"` → its keys, or why it cannot be one (`parseCombo`).
// shortcut: no physical key (`[Code]`) ; add it if a plugin needs a key that takes AltGr.
pub fn parse_combo(text: &str) -> Result<Combo, String> {
    let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
    let main = parts.pop().unwrap_or_default();
    let mut c = Combo { ctrl: false, cmd: false, shift: false, alt: false, key: String::new() };
    for p in parts {
        match p.to_lowercase().as_str() {
            "ctrl" | "control" | "ctl" => c.ctrl = true,
            // Ctrl and Cmd are two keys on macOS only: elsewhere Cmd is Ctrl.
            "cmd" | "command" | "mod" | "meta" | "⌘" if keymap::MAC => c.cmd = true,
            "cmd" | "command" | "mod" | "meta" | "⌘" => c.ctrl = true,
            "maj" | "shift" => c.shift = true,
            "alt" | "option" | "opt" => c.alt = true,
            _ => return Err(tr!("keybindings.unknown_modifier_key", text = text, p = p)),
        }
    }
    let lower = main.to_lowercase();
    let f = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=24).contains(n));
    if f.is_some() {
        c.key = lower;
    } else if let Some(n) = NAMED.iter().find(|n| n.iter().any(|x| x.to_lowercase() == lower)) {
        c.key = n[0].into();
    } else if main.chars().count() == 1 {
        c.key = lower;
    } else {
        return Err(if main.is_empty() { tr!("keybindings.the_key_is_missing", text = text) } else { tr!("keybindings.unknown_key", text = text, main = main) });
    }
    if c.ctrl && c.alt && !keymap::MAC {
        return Err(tr!("keybindings.refused", text = text, ALTGR = tr!("keybindings.ctrl_alt_is_altgr_on")));
    }
    // Alone (or with Maj), a key that types, moves the cursor or closes a dialog would be taken from every field.
    if !c.ctrl && !c.cmd && !c.alt && f.is_none() {
        return Err(tr!("keybindings.alone_or_with_shift_this", text = text));
    }
    Ok(c)
}

impl Combo {
    /// Ctrl and a character alone: a shell's own key.
    pub fn is_shell_key(&self) -> bool {
        self.ctrl && !self.shift && !self.alt && self.key.chars().count() == 1
    }

    /// The key's own name (« K », « Entrée »).
    fn key_name(&self) -> String {
        match self.key.as_str() {
            "enter" => tr!("keymap.enter").to_string(),
            "space" => tr!("keymap.space").to_string(),
            k => NAMED.iter().find(|n| n[0] == k).map_or_else(|| k.to_uppercase(), |n| n[if absinthe_i18n::language() == "fr" { 2 } else { 1 }].to_string()),
        }
    }

    /// As `keymap::label` writes the built-in ones.
    pub fn label(&self) -> String {
        keymap::written(keymap::MAC, [self.ctrl, self.cmd, self.shift, self.alt], self.key_name())
    }

    /// As `keybindings.json` writes them (`formatCombo`): words on every system.
    pub fn text(&self) -> String {
        let words = [(self.ctrl, "Ctrl"), (self.shift, tr!("keys.shift")), (self.alt, "Alt"), (self.cmd, "Cmd")];
        words.into_iter().filter(|(on, _)| *on).map(|(_, w)| w.to_string()).chain([self.key_name()]).collect::<Vec<_>>().join("+")
    }

    /// GPUI's name of these keys (« ctrl-shift-k »).
    pub fn keystroke(&self) -> String {
        format!("{}{}", keymap::prefix([self.ctrl, self.cmd, self.shift, self.alt]), self.key)
    }

    pub fn matches(&self, k: &Keystroke) -> bool {
        let m = &k.modifiers;
        let mods = if keymap::MAC { m.control == self.ctrl && m.platform == self.cmd } else { (m.control || m.platform) == self.ctrl };
        mods && m.shift == self.shift && m.alt == self.alt && k.key.eq_ignore_ascii_case(&self.key)
    }
}

/// One usable shortcut of a plugin.
pub struct Binding {
    pub plugin: String,
    pub command: String,
    pub combo: Combo,
}

/// The plugins' shortcuts that can be used (`pluginBindings`): a built-in one always wins, then the first plugin; the
/// user's `keybindings.json` (`"plugin.<command>"`) moves or disables one.
// shortcut: the editor's own keys are not checked, as in `keymap.rs`.
pub fn bindings(merged: &Merged, user: &serde_json::Map<String, serde_json::Value>) -> (Vec<Binding>, Vec<String>) {
    let builtin: Vec<(String, String)> = crate::keymap::BINDINGS.iter().map(|b| (crate::keymap::label(b.id), crate::keymap::title(b.id))).collect();
    let (mut out, mut problems) = (Vec::<Binding>::new(), Vec::new());
    for k in &merged.keybindings {
        let item = &k.item;
        let own = user.get(&format!("plugin.{}", item.command));
        if own.and_then(|o| o.as_str()) == Some("") {
            continue;
        }
        let combo = match parse_combo(own.and_then(|o| o.as_str()).unwrap_or(&item.key)) {
            Ok(c) => c,
            Err(e) => {
                problems.push(format!("{} : {e}", item.command));
                continue;
            }
        };
        let label = combo.label();
        let taken = builtin.iter().find(|(l, _)| *l == label).map(|(_, t)| t.clone()).or_else(|| out.iter().find(|b| b.combo == combo).map(|b| b.command.clone()));
        match taken {
            Some(taken) => problems.push(tr!("contributions.is_already_taken_by", command = item.command.as_str(), key = item.key.as_str(), taken = taken)),
            None => out.push(Binding { plugin: k.plugin.clone(), command: item.command.clone(), combo }),
        }
    }
    (out, problems)
}

/// The user's `keybindings.json` (none when missing or unreadable).
pub fn user_keybindings(data: &Path) -> serde_json::Map<String, serde_json::Value> {
    std::fs::read(data.join(absinthe_core::settings::KEYBINDINGS)).ok().and_then(|b| parse_keybindings(&b).ok()).unwrap_or_default()
}

/// `keybindings.json`'s text as JSON; a BOM, which Windows editors may write, is let through.
pub fn parse_keybindings(bytes: &[u8]) -> serde_json::Result<serde_json::Map<String, serde_json::Value>> {
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
}

// ---- Panels ----------------------------------------------------------------------------------------

enum Field {
    Line(Entity<InputState>),
    Lines(Entity<TextareaState>),
}

impl Field {
    fn value(&self, cx: &App) -> String {
        match self {
            Field::Line(s) => s.read(cx).value().to_string(),
            Field::Lines(s) => s.read(cx).value().to_string(),
        }
    }
}

/// A plugin's panel: its view, the inputs' text kept per plugin and panel (`<data>/plugins/<id>/data/panel-<panel>.json`).
pub struct PluginPanel {
    project: Project,
    /// The window's link to the plugins (`Project::plugin_window`).
    window_id: u64,
    pub plugin: String,
    pub panel: String,
    title: String,
    view: View,
    /// Why the last answer could not be shown, or the call failed.
    error: Option<String>,
    values: BTreeMap<String, String>,
    fields: HashMap<String, Field>,
    /// Whether the plugin declared this panel at the last frame: back after a « Désactiver », the panel asks again.
    declared: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl EventEmitter<PanelEvent> for PluginPanel {}


impl PluginPanel {
    pub fn new(project: Project, window_id: u64, plugin: String, panel: String, title: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self { project, window_id, plugin, panel, title, view: View::default(), error: None, values: BTreeMap::new(), fields: HashMap::new(), declared: true, focus: cx.focus_handle(), _subs: Vec::new() };
        this.values = std::fs::read(this.values_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        this.send(Event::Open, window, cx);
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

    /// `event` to the plugin's code; its answer, a view, replaces this one.
    fn send(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let asking = self.project.plugin_panel_message(self.window_id, self.plugin.clone(), self.panel.clone(), event.json(&self.values));
        cx.spawn_in(window, async move |this, cx| {
            let answer = asking.await;
            this.update_in(cx, |this, window, cx| {
                match answer {
                    Some(Ok(Some(view))) => this.show(&view, window, cx),
                    Some(Ok(None)) | None => {}
                    Some(Err(e)) => this.error = Some(e),
                }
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
        view.settle(&mut self.values);
        if self.values != before {
            self.save_values();
        }
        for node in view.inputs() {
            let Node::Input { id, placeholder, lines, .. } = node else { continue };
            let text = self.values.get(id).cloned().unwrap_or_default();
            match self.fields.get(id) {
                Some(f) if f.value(cx) == text => {}
                Some(Field::Line(s)) => s.update(cx, |s, cx| s.set_value(text, window, cx)),
                Some(Field::Lines(s)) => s.update(cx, |s, cx| s.set_value(text, window, cx)),
                None => {
                    let field = self.field(id.clone(), placeholder.clone().unwrap_or_default(), lines.unwrap_or(1), text, window, cx);
                    self.fields.insert(id.clone(), field);
                }
            }
        }
        (self.view, self.error) = (view, None);
        cx.notify();
    }

    fn field(&mut self, id: String, placeholder: String, lines: u32, text: String, window: &mut Window, cx: &mut Context<Self>) -> Field {
        let changed = |this: &mut Self, id: &str, value: String| {
            if this.values.get(id) != Some(&value) {
                this.values.insert(id.to_string(), value);
                this.save_values();
            }
        };
        if lines > 1 {
            let rows = lines.min(30) as usize;
            let state = cx.new(|cx| TextareaState::new(window, cx).auto_grow(rows, rows).placeholder(placeholder));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            self._subs.push(cx.subscribe(&state, move |this, s, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    let value = s.read(cx).value().to_string();
                    changed(this, &id, value);
                }
            }));
            Field::Lines(state)
        } else {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            state.update(cx, |s, cx| s.set_value(text, window, cx));
            self._subs.push(cx.subscribe_in(&state, window, move |this, s, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let value = s.read(cx).value().to_string();
                    changed(this, &id, value);
                }
                InputEvent::PressEnter { .. } => this.send(Event::Submit(&id), window, cx),
                _ => {}
            }));
            Field::Line(state)
        }
    }

    fn node(&self, n: &Node, at: &mut usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        *at += 1;
        let key = *at;
        match n {
            Node::Heading { text } => div().text_size(px(14.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text.clone()).into_any_element(),
            Node::Text { text, muted } => div().text_size(px(13.)).line_height(px(20.)).when(*muted, |s| s.text_color(theme.muted_foreground)).child(text.clone()).into_any_element(),
            Node::Code { text } => div()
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
            Node::Input { id, .. } => {
                let frame = div().w_full().rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).px_2().text_size(px(13.));
                match self.fields.get(id) {
                    Some(Field::Line(s)) => frame.h(px(30.)).flex().items_center().child(Input::new(s).appearance(false).px_0()).into_any_element(),
                    Some(Field::Lines(s)) => frame.py(px(6.)).child(Textarea::new(s).appearance(false).small()).into_any_element(),
                    None => frame.into_any_element(),
                }
            }
            Node::Button { id, label, primary } => {
                let id = id.clone();
                button(("plugin-button", key), label.clone(), if *primary { Variant::Primary } else { Variant::Secondary }, true, cx)
                    .on_click(cx.listener(move |this, _, window, cx| this.send(Event::Click(&id), window, cx)))
                    .into_any_element()
            }
            Node::List { id, items } => v_flex().children(items.iter().enumerate().map(|(i, item)| self.list_item(id, item, key * 10_000 + i, cx))).into_any_element(),
            Node::Row { items } => h_flex().flex_wrap().items_center().gap(px(6.)).children(items.iter().map(|n| self.node(n, at, cx))).into_any_element(),
            Node::Separator => rule_h(0., cx).w_full().into_any_element(),
        }
    }

    fn list_item(&self, list: &str, item: &Item, key: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let (select_list, select_item) = (list.to_string(), item.id.clone());
        let (menu_list, menu_item, labels) = (list.to_string(), item.id.clone(), item.menu.clone());
        h_flex()
            .id(("plugin-item", key))
            .min_h(px(26.))
            .items_center()
            .gap_2()
            .rounded(px(6.))
            .px_2()
            .text_size(px(13.))
            .hover(|s| s.bg(theme.list_hover))
            .child(div().flex_shrink_0().child(item.label.clone()))
            .children(item.detail.clone().map(|d| div().min_w_0().truncate().text_size(px(12.)).text_color(theme.muted_foreground).child(d)))
            .on_click(cx.listener(move |this, _, window, cx| this.send(Event::Select { list: &select_list, item: &select_item }, window, cx)))
            .when(!labels.is_empty(), |s| {
                s.on_mouse_down(MouseButton::Right, cx.listener(move |_, e: &MouseDownEvent, window, cx| {
                    let me = cx.entity().downgrade();
                    let entries = labels
                        .iter()
                        .take(30)
                        .enumerate()
                        .map(|(index, label)| {
                            let (me, list, item) = (me.clone(), menu_list.clone(), menu_item.clone());
                            Entry::item(label.clone(), move |window, cx| drop(me.update(cx, |p, cx| p.send(Event::Menu { list: &list, item: &item, index }, window, cx)))).icon(gpui_kit::assets::IconName::Package)
                        })
                        .collect();
                    menu::show(entries, e.position, false, window, cx);
                    cx.stop_propagation();
                }))
            })
            .into_any_element()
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
            self.send(Event::Open, window, cx);
        }
        self.declared = declared;
        let mut at = 0;
        let nodes: Vec<AnyElement> = if declared { self.view.items.iter().map(|n| self.node(n, &mut at, cx)).collect() } else { Vec::new() };
        v_flex()
            .id("plugin-panel")
            .size_full()
            .track_focus(&self.focus)
            .overflow_y_scroll()
            .bg(theme.background)
            .p_4()
            .gap_3()
            .text_size(px(13.))
            .when(!declared, |s| s.child(div().text_size(px(12.)).text_color(theme.muted_foreground).child(format!("{} {} {}", tr!("pluginPanel.the_panel_of"), self.plugin, tr!("pluginPanel.is_not_available_plugin_disabled")))))
            .children(self.error.clone().filter(|_| declared).map(|e| div().text_size(px(12.)).text_color(theme.danger).child(e)))
            .children(nodes)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn snippet_expand_gives_text_and_stops() {
        let e = super::snippet_expand("for ${1:i} in ${2|a,b|} {\n\t$0\n} $$");
        assert_eq!(e.text, "for i in a {\n\t\n} $$");
        assert_eq!(e.stops, vec![4..5, 9..10, 14..14]);
        assert_eq!(super::snippet_expand("end").stops, vec![3..3]);
    }

    use super::{bindings, language_id, parse_combo};
    use absinthe_plugins::contributions::{Merged, Owned};
    use absinthe_plugins::manifest::Keybinding;
    use std::path::Path;

    fn merged(keys: &[(&str, &str)]) -> Merged {
        let keybindings = keys.iter().map(|(command, key)| Owned { plugin: "a.b".into(), item: Keybinding { command: command.to_string(), key: key.to_string() } }).collect();
        Merged { keybindings, ..Default::default() }
    }

    #[test]
    fn a_plugin_key_needs_ctrl_or_alt_unless_it_is_a_function_key() {
        assert!(parse_combo("Ctrl+Maj+K").is_ok());
        assert!(parse_combo("F8").is_ok());
        assert!(parse_combo("Maj+K").is_err());
        assert!(parse_combo("Ctrl+Alt+K").is_err());
        assert!(parse_combo("Hyper+K").is_err());
        assert!(parse_combo("Ctrl+").is_err());
    }

    #[test]
    fn the_user_moves_or_disables_a_plugin_key_and_the_first_plugin_keeps_it() {
        let m = merged(&[("a.b.one", "F8"), ("a.b.two", "F8"), ("a.b.three", "F4")]);
        let user = serde_json::json!({ "plugin.a.b.three": "" }).as_object().unwrap().clone();
        let (found, problems) = bindings(&m, &user);
        assert_eq!(found.iter().map(|b| b.command.as_str()).collect::<Vec<_>>(), ["a.b.one"]);
        assert_eq!(problems.len(), 1);
        let user = serde_json::json!({ "plugin.a.b.two": "Ctrl+Maj+F3" }).as_object().unwrap().clone();
        assert_eq!(bindings(&m, &user).0.len(), 3);
    }

    #[test]
    fn a_file_language_is_its_id() {
        assert_eq!(language_id(Path::new("src/main.rs")), "rust");
        assert_eq!(language_id(Path::new("a.lua")), "lua");
    }
}
