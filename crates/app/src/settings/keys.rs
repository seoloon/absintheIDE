//! « Raccourcis »: every shortcut by where it acts, a recorder per row, the conflicts in red
//! with the other command's name, « Rétablir » per row and for all, and the file (`keybindings.json`).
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
use crate::ui::{banner, button, Variant};

pub struct Keys {
    shell: Arc<Shell>,
    query: Entity<InputState>,
    /// The shortcut whose recorder waits for keys, with the hook that takes them before any binding.
    recording: Option<(&'static str, Subscription)>,
    /// A combination pressed that cannot be one, under its shortcut.
    refused: Option<(&'static str, String)>,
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
        Self { shell, query, recording: None, refused: None, _typing: typing }
    }

    /// The list narrowed to `query` (a result of the settings' search).
    pub fn filter(&mut self, query: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.query.update(cx, |q, cx| q.set_value(query, window, cx));
        cx.notify();
    }

    fn file(&self) -> std::path::PathBuf {
        file(&self.shell)
    }

    /// `id` set to `combo` in the file (`None`: its entry removed, `Some("")`: disabled), the others kept (plugins'
    /// included), then every binding made again.
    fn write(&mut self, id: &str, combo: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.refused = None;
        let file = self.file();
        let mut map: serde_json::Map<String, serde_json::Value> = std::fs::read(&file).ok().and_then(|b| crate::plugins::parse_keybindings(&b).ok()).unwrap_or_default();
        match combo {
            None => map.remove(id),
            Some(c) => map.insert(id.to_string(), c.into()),
        };
        let text = serde_json::to_string_pretty(&map).unwrap_or_default() + "\n";
        if let Err(e) = std::fs::write(&file, text) {
            dialog::fail(e, window, cx);
        }
        keymap::reload(self.shell.store.data_dir(), cx);
        cx.notify();
    }

    /// Waits for keys in the recorder of `id`: they are taken before any binding (Ctrl+K would open the palette).
    fn start(&mut self, id: &'static str, _: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let hook = cx.intercept_keystrokes(move |e, window, cx| {
            let k = &e.keystroke;
            if matches!(k.key.as_str(), "control" | "shift" | "alt" | "platform" | "function") {
                return;
            }
            cx.stop_propagation();
            let k = k.clone();
            this.update(cx, |this, cx| this.pressed(id, &k, window, cx)).ok();
        });
        self.refused = None;
        self.recording = Some((id, hook));
        cx.notify();
    }

    /// A combination pressed in the recorder (`recordCombo`): Échap alone gives up; else written unless refused.
    fn pressed(&mut self, id: &'static str, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        self.recording = None;
        let m = &k.modifiers;
        if k.key == "escape" && !m.control && !m.platform && !m.alt && !m.shift {
            cx.notify();
            return;
        }
        let mut text: Vec<String> = Vec::new();
        if m.control || (m.platform && !keymap::MAC) {
            text.push("Ctrl".into());
        }
        if m.platform && keymap::MAC {
            text.push("Cmd".into());
        }
        if m.shift {
            text.push(absinthe_i18n::tr!("keys.shift").to_string());
        }
        if m.alt {
            text.push("Alt".into());
        }
        text.push(k.key.clone());
        match crate::plugins::parse_combo(&text.join("+")) {
            Err(e) => {
                self.refused = Some((id, e));
                cx.notify();
            }
            // Its own default keys: no entry left in the file.
            Ok(c) if keymap::is_default(id, &c) => self.write(id, None, window, cx),
            Ok(c) => self.write(id, Some(c.text()), window, cx),
        }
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
                this.refused = None;
                if let Err(e) = std::fs::write(this.file(), "{}\n") {
                    dialog::fail(e, window, cx);
                }
                keymap::reload(this.shell.store.data_dir(), cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn file(shell: &Shell) -> std::path::PathBuf {
    shell.store.data_dir().join(KEYBINDINGS)
}

/// « Ouvrir keybindings.json » (here and in the palette): the file itself (`{}` when there is none yet), in the system's editor.
pub fn open_file(shell: &Shell, window: &mut Window, cx: &mut App) {
    let file = file(shell);
    if !file.exists()
        && let Err(e) = std::fs::write(&file, "{}\n") {
            dialog::fail(e, window, cx);
            return;
        }
    cx.open_with_system(&file);
}

/// `ShortcutRecorder` at rest: 8 px radius, 12 px inside, 12 px muted text (the text color on hover), 112 px at least.
fn recorder(id: &'static str, keys: String, recording: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let fg = theme.foreground;
    let primary = theme.primary;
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
        .when(recording, |s| s.border_color(primary).text_color(fg))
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
        let unreadable = keymap::user_unreadable();
        let none = unreadable || keymap::BINDINGS.iter().all(|b| !keymap::is_user(b.id));
        let errors = keymap::user_errors();
        let warning = (!errors.is_empty()).then(|| {
            let error = errors.join("\n");
            banner(if unreadable { absinthe_i18n::tr!("keybindingsPanel.fix_the_file_open_keybindings", error = error).to_string() } else { error }, cx).mb_4()
        });
        let bar = h_flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .pb_2()
            .child(field)
            .child(button("keys-reset-all", absinthe_i18n::tr!("keybindingsPanel.reset_all"), Variant::Ghost, true, cx).when(none, |b| b.opacity(0.5)).when(!none, |b| b.on_click(cx.listener(|this, _, window, cx| this.reset_all(window, cx)))))
            .child(button("keys-file", absinthe_i18n::tr!("keybindingsPanel.open_keybindings_json"), Variant::Secondary, true, cx).on_click(cx.listener(|this, _, window, cx| this.open_file(window, cx))));
        let conflicts = keymap::conflicts();
        let scopes = [("window", absinthe_i18n::tr!("keybindingsPanel.window")), ("editor", absinthe_i18n::tr!("keybindingsPanel.editor_and_fields")), ("terminal", "Terminal")];
        let sections = scopes.into_iter().filter_map(|(scope, title)| {
            let rows: Vec<_> = shown.iter().filter(|b| keymap::scope(b.id) == scope).collect();
            (!rows.is_empty()).then(|| {
                v_flex().child(section(title, false, cx).pt_4()).children(rows.into_iter().enumerate().map(|(n, b)| {
                    let id = b.id;
                    let keys = keymap::label(id);
                    let own = keymap::is_user(id) && !unreadable;
                    let recording = self.recording.as_ref().is_some_and(|(r, _)| *r == id);
                    let others: Vec<&String> = conflicts.iter().filter(|(c, _)| *c == id).map(|(_, t)| t).collect();
                    let refused = self.refused.as_ref().filter(|(r, _)| *r == id).map(|(_, m)| m.clone());
                    let danger = theme.danger;
                    let text = v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_0p5()
                        .child(div().text_size(px(13.)).line_height(px(20.)).child(keymap::title(id)))
                        .when(!others.is_empty(), |s| {
                            let (o, c) = (absinthe_i18n::tr!("quote.open"), absinthe_i18n::tr!("quote.close"));
                            let names = others.iter().map(|n| format!("{o}{n}{c}")).collect::<Vec<_>>().join(", ");
                            s.child(div().text_size(px(12.)).line_height(px(16.)).text_color(danger).child(format!("{} {names}", absinthe_i18n::tr!("keybindingsPanel.conflicts_with"))))
                        })
                        .children(refused.map(|m| div().text_size(px(12.)).line_height(px(16.)).text_color(danger).child(m)));
                    let shown = if recording {
                        absinthe_i18n::tr!("keybindingsPanel.press_the_keys").to_string()
                    } else if keys.is_empty() {
                        absinthe_i18n::tr!("keybindingsPanel.disabled").to_string()
                    } else {
                        keys.clone()
                    };
                    let rec = recorder(id, shown, recording, cx).when(!unreadable, |r| {
                        r.on_click(cx.listener(move |this, _, window, cx| this.start(id, window, cx)))
                            .when(recording, |r| r.on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                this.recording = None;
                                cx.notify();
                            })))
                    });
                    let row = h_flex()
                        .id(SharedString::from(format!("key-{id}")))
                        .items_center()
                        .gap_3()
                        .py_2()
                        .when(n > 0, |s| s.border_t_1().border_color(theme.border))
                        .child(text)
                        .when(own, |s| {
                            s.child(button(SharedString::from(format!("key-reset-{id}")), absinthe_i18n::tr!("keybindingsPanel.reset"), Variant::Ghost, true, cx).on_click(cx.listener(move |this, _, window, cx| this.write(id, None, window, cx))))
                        })
                        .child(rec);
                    let this = cx.weak_entity();
                    let has_keys = !keys.is_empty();
                    menu::context(row, move |_, _| {
                        let (a, b) = (this.clone(), this.clone());
                        vec![
                            Entry::item(absinthe_i18n::tr!("keybindingsPanel.reset"), move |window, cx| {
                                a.update(cx, |this, cx| this.write(id, None, window, cx)).ok();
                            })
                            .icon(IconName::RotateCcw)
                            .disabled(!own),
                            Entry::item(absinthe_i18n::tr!("keybindingsPanel.disable"), move |window, cx| {
                                b.update(cx, |this, cx| this.write(id, Some(String::new()), window, cx)).ok();
                            })
                            .icon(IconName::Ban)
                            .disabled(unreadable || !has_keys),
                        ]
                    })
                }))
            })
        });
        v_flex().children(warning).child(bar).children(sections)
    }
}
