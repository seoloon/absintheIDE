//! « Raccourcis » (`KeybindingsPanel.tsx`): every shortcut by where it acts, a search, « Tout rétablir » and the file.
use std::sync::Arc;

use absinthe_core::settings::KEYBINDINGS;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::section;
use crate::keymap;
use crate::shell::Shell;
use crate::ui::dialog::{self, Answer, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, Variant};

pub struct Keys {
    shell: Arc<Shell>,
    query: Entity<InputState>,
    /// The ids `keybindings.json` sets (none when it is missing or unreadable).
    user: Vec<String>,
    _typing: Subscription,
}

impl Keys {
    pub fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(absinthe_i18n::tr!("keybindingsPanel.search_a_command_or_keys")));
        let typing = cx.subscribe(&query, |_, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                cx.notify();
            }
        });
        let mut this = Self { shell, query, user: Vec::new(), _typing: typing };
        this.read_user();
        this
    }

    fn file(&self) -> std::path::PathBuf {
        file(&self.shell)
    }

    fn read_user(&mut self) {
        let map: serde_json::Map<String, serde_json::Value> = std::fs::read(self.file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        self.user = map.keys().cloned().collect();
    }

    fn open_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        open_file(&self.shell, window, cx);
    }

    /// « Tout rétablir », after a confirmation: the file emptied.
    fn reset_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = dialog::confirm(
            Confirm {
                title: absinthe_i18n::tr!("keybindingsPanel.reset_all_shortcuts").into(),
                body: Some(absinthe_i18n::tr!("keybindingsPanel.the_default_combinations_replace_all").into()),
                confirm_label: absinthe_i18n::tr!("keybindingsPanel.reset_all").into(),
                ..Default::default()
            },
            window,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Ok(Answer::Yes) {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                match std::fs::write(this.file(), "{}\n") {
                    Ok(()) => this.user.clear(),
                    Err(e) => dialog::fail(e, window, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn file(shell: &Shell) -> std::path::PathBuf {
    // shortcut: the GPUI app keeps `keybindings.json` in its data folder (the Tauri app in `<config>`); move it with the config.
    shell.store.data_dir().join(KEYBINDINGS)
}

/// « Ouvrir keybindings.json » (here and in the palette): the file itself (`{}` when there is none yet), in the system's editor.
pub fn open_file(shell: &Shell, window: &mut Window, cx: &mut App) {
    let file = file(shell);
    if !file.exists() {
        if let Err(e) = std::fs::write(&file, "{}\n") {
            dialog::fail(e, window, cx);
            return;
        }
    }
    cx.open_with_system(&file);
}

/// `ShortcutRecorder` at rest: 8 px radius, 12 px inside, 12 px muted text (the text color on hover), 112 px at least.
fn recorder(id: &'static str, keys: String, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let fg = theme.foreground;
    div()
        .id(SharedString::from(format!("rec-{id}")))
        .flex_shrink_0()
        .min_w(px(112.))
        .flex()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .px_3()
        .py(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(theme.muted_foreground)
        .hover(move |s| s.text_color(fg))
        .child(keys)
}

impl Render for Keys {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let q = self.query.read(cx).value().trim().to_lowercase();
        let shown: Vec<&keymap::Binding> = keymap::BINDINGS.iter().filter(|b| q.is_empty() || keymap::title(b.id).to_lowercase().contains(&q) || keymap::label(b.id).to_lowercase().contains(&q)).collect();
        let focused = self.query.read(cx).focus_handle(cx).contains_focused(window, cx);
        let muted = theme.muted_foreground;
        let field = h_flex()
            .min_w(px(192.))
            .flex_1()
            .h_9()
            .rounded(px(8.))
            .border_1()
            .border_color(if focused { theme.primary } else { theme.border })
            .when(!focused, |s| s.hover(move |s| s.border_color(muted)))
            .bg(crate::style::tokens(cx).surface_raised)
            .px_3()
            .text_size(px(14.))
            .child(Input::new(&self.query).appearance(false).px_0());
        let none = self.user.is_empty();
        let bar = h_flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .pb_2()
            .child(field)
            .child(button("keys-reset-all", absinthe_i18n::tr!("keybindingsPanel.reset_all"), Variant::Ghost, true, cx).when(none, |b| b.opacity(0.5)).when(!none, |b| b.on_click(cx.listener(|this, _, window, cx| this.reset_all(window, cx)))))
            .child(button("keys-file", absinthe_i18n::tr!("keybindingsPanel.open_keybindings_json"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.open_file(window, cx))));
        let scopes = [("window", absinthe_i18n::tr!("keybindingsPanel.window")), ("editor", absinthe_i18n::tr!("keybindingsPanel.editor_and_fields")), ("terminal", "Terminal")];
        let sections = scopes.into_iter().filter_map(|(scope, title)| {
            let rows: Vec<_> = shown.iter().filter(|b| keymap::scope(b.id) == scope).collect();
            (!rows.is_empty()).then(|| {
                v_flex().child(section(title, false, cx).pt_4()).children(rows.into_iter().enumerate().map(|(n, b)| {
                    let id = b.id;
                    let keys = keymap::label(id);
                    // shortcut: recording a combination, « Rétablir » and « Désactiver » wait for the GPUI app to read `keybindings.json`
                    // (its bindings are the defaults); until then they are shown, inert.
                    let row = h_flex()
                        .id(SharedString::from(format!("key-{id}")))
                        .items_center()
                        .gap_3()
                        .py_2()
                        .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                        .child(div().flex_1().min_w_0().text_size(px(13.)).line_height(px(20.)).child(keymap::title(id)))
                        .child(recorder(id, if keys.is_empty() { absinthe_i18n::tr!("keybindingsPanel.disabled").into() } else { keys }, cx));
                    menu::context(row, move |_, _| {
                        vec![
                            Entry::item(absinthe_i18n::tr!("keybindingsPanel.reset"), |_, _| {}).icon(IconName::RotateCcw).disabled(true),
                            Entry::item(absinthe_i18n::tr!("keybindingsPanel.disable"), |_, _| {}).icon(IconName::Ban).disabled(true),
                        ]
                    })
                }))
            })
        });
        v_flex().child(bar).children(sections)
    }
}
