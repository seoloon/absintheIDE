//! The shell's suggestions (conception phase 3 §7): asked for only while it waits for input, the keys theirs only while
//! they show.
use std::sync::Arc;
use std::time::{Duration, Instant};

use absinthe_core::terminal::shell::ShellState;
use absinthe_project::complete::{Kind, Suggestion};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{line_to_cursor, TerminalPanel};
use crate::term_complete::{self, Known};

/// From the key that opens or refreshes the suggestions, before they are asked for (and once its echo is drawn).
const DEBOUNCE: Duration = Duration::from_millis(30);
/// The list's height at most.
const MENU_HEIGHT: f32 = 232.;
/// How long the project's names (scripts, branches…) are good for before they are read again.
const KNOWN_FOR: Duration = Duration::from_secs(5);

/// The suggestions shown.
pub(super) struct Menu {
    items: Vec<Suggestion>,
    word: String,
    selected: usize,
    /// Opened with its shortcut (fuzzy matches kept), else by typing (only what extends the word).
    manual: bool,
}

/// A key that opens or refreshes the suggestions: they are asked for once its echo is drawn and `DEBOUNCE` has passed.
struct Awaited {
    echoed: bool,
    waited: bool,
    /// The suggestion to accept then, any other key drops it: never typed later.
    accept: Option<Accept>,
}

/// Tab or Enter pressed while a key was on its way.
struct Accept {
    label: String,
    /// Enter: the line runs when the suggestion is gone.
    enter: bool,
}

#[derive(Default)]
pub(super) struct Suggest {
    /// The line up to the end of the shell's prompt, while it waits for input: what follows it is typed.
    pub prompt: Option<String>,
    menu: Option<Menu>,
    scroll: ScrollHandle,
    awaited: Option<Awaited>,
    known: Arc<Known>,
    known_at: Option<Instant>,
    waiting: Option<Task<()>>,
    asking: Option<Task<()>>,
}

impl TerminalPanel {
    /// « Suggestions » is on (« Réglages › Général »).
    pub(super) fn suggests(&self) -> bool {
        self.project.shell().store.load_settings().terminal_suggestions
    }

    /// At its prompt: the core says so, and no line was run since its last one (a prompt may never say that a command
    /// started, whose keys must not be taken).
    pub(super) fn waits_for_input(&self) -> bool {
        self.suggest.prompt.is_some() && self.terminals.shell_state(self.id) == Ok(ShellState::Input)
    }

    /// The input typed so far; `None` when it cannot be read (a continuation line).
    fn typed(&self) -> Option<String> {
        line_to_cursor(&self.term).strip_prefix(self.suggest.prompt.as_deref()?).map(String::from)
    }

    pub(super) fn close_menu(&mut self, cx: &mut Context<Self>) {
        (self.suggest.awaited, self.suggest.asking) = (None, None);
        if self.suggest.menu.take().is_some() {
            cx.notify();
        }
    }

    /// `data` is about to go to the shell: the suggestions follow it, or close.
    pub(super) fn follow_typing(&mut self, data: &str, cx: &mut Context<Self>) {
        if data.contains('\r') {
            // Enter runs the line: no suggestion, no key taken, until the shell's next prompt.
            self.suggest.prompt = None;
            self.close_menu(cx);
        } else if data.starts_with('\x1b') || (data.len() == 1 && data < " ") {
            // Cursor keys, Ctrl+C…
            self.close_menu(cx);
        } else if self.suggest.menu.is_some() || self.suggest.awaited.is_some() || self.suggest.asking.is_some() || (matches!(data, " " | "-") && self.waits_for_input()) {
            self.suggest.awaited = Some(Awaited { echoed: false, waited: false, accept: None });
            self.suggest.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DEBOUNCE).await;
                this.update(cx, |this, cx| {
                    if let Some(a) = &mut this.suggest.awaited {
                        a.waited = true;
                        this.ask_if_due(cx);
                    }
                })
                .ok();
            }));
        }
    }

    /// The shell's output was drawn.
    pub(super) fn output_drawn(&mut self, cx: &mut Context<Self>) {
        if self.suggest.prompt.is_some() && self.suggest.known_at.is_none() {
            self.read_names(cx);
        }
        if let Some(a) = &mut self.suggest.awaited {
            a.echoed = true;
            self.ask_if_due(cx);
        }
    }

    fn ask_if_due(&mut self, cx: &mut Context<Self>) {
        if let Some(a) = self.suggest.awaited.take_if(|a| a.echoed && a.waited) {
            self.ask(self.suggest.menu.as_ref().is_some_and(|m| m.manual), a.accept, cx);
        }
    }

    /// The project's scripts, targets and Git's names, read again in the background once they are old.
    fn read_names(&mut self, cx: &mut Context<Self>) {
        if self.suggest.known_at.is_some_and(|at| at.elapsed() < KNOWN_FOR) {
            return;
        }
        self.suggest.known_at = Some(Instant::now());
        let (profile, git) = (self.project.detect(), self.project.git_names());
        cx.spawn(async move |this, cx| {
            let (profile, git) = futures::join!(profile, git);
            this.update(cx, |this, _| this.suggest.known = Arc::new(Known { profile, git })).ok();
        })
        .detach();
    }

    pub(super) fn show_suggestions(&mut self, cx: &mut Context<Self>) {
        self.ask(true, None, cx);
    }

    /// Suggestions for the input typed so far; `accept` is taken at once when it is still among them.
    fn ask(&mut self, manual: bool, accept: Option<Accept>, cx: &mut Context<Self>) {
        let place = self.terminals.shell_place(self.id).ok();
        let (Some(line), Some((shell, cwd)), true) = (self.typed(), place, self.waits_for_input() && self.suggests()) else { return self.close_menu(cx) };
        let project = self.project.clone();
        if line.trim_start().starts_with("docker") {
            // Runs on the shell's runtime whether or not its result is awaited.
            let _ = project.shell().spawn(term_complete::follow_docker());
        }
        self.read_names(cx);
        let (known, history) = (self.suggest.known.clone(), self.terminals.history(project.workspace));
        let (fs, root) = (project.shell().fs.clone(), project.root.clone());
        let asked = project.shell().spawn(async move { term_complete::suggestions(fs.as_ref(), shell, &line, &root, &cwd, &known, &history).await });
        self.suggest.asking = Some(cx.spawn(async move |this, cx| {
            let mut found = asked.await.unwrap_or_default();
            if !manual {
                term_complete::keep_extending(&mut found.items, &found.text);
            }
            this.update(cx, |this, cx| {
                this.suggest.asking = None;
                if !this.waits_for_input() {
                    return this.close_menu(cx);
                }
                let selected = match &accept {
                    Some(a) => found.items.iter().position(|s| s.label == a.label),
                    None => (!found.items.is_empty()).then_some(0),
                };
                let Some(selected) = selected else {
                    this.close_menu(cx);
                    if accept.is_some_and(|a| a.enter) {
                        this.send("\r", cx);
                    }
                    return;
                };
                this.suggest.menu = Some(Menu { items: found.items, word: found.word, selected, manual });
                this.suggest.scroll.scroll_to_item(selected);
                if accept.is_some() {
                    this.accept(selected, cx);
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// A key while the suggestions show; whether they took it.
    pub(super) fn menu_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(m) = &mut self.suggest.menu else { return false };
        match key {
            "up" | "down" => {
                let step = if key == "up" { m.items.len() - 1 } else { 1 };
                m.selected = (m.selected + step) % m.items.len();
                self.suggest.scroll.scroll_to_item(m.selected);
                cx.notify();
            }
            "escape" => self.close_menu(cx),
            "tab" | "enter" => {
                let (at, chosen) = (m.selected, &m.items[m.selected]);
                if let Some(a) = &mut self.suggest.awaited {
                    // A key is on its way: once the suggestions follow it.
                    a.accept = Some(Accept { label: chosen.label.clone(), enter: key == "enter" });
                } else if key == "enter" && chosen.insert == m.word {
                    // Already typed: the line runs.
                    return false;
                } else {
                    self.accept(at, cx);
                }
            }
            _ => return false,
        }
        true
    }

    fn accept(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(m) = self.suggest.menu.take() else { return };
        self.close_menu(cx);
        if let Some(text) = m.items.get(at).and_then(|s| term_complete::accept_text(&m.word, &s.insert)) {
            // Refused when a command started meanwhile: nothing is typed into it.
            let _ = self.terminals.write_if_input(self.id, text.as_bytes());
        }
        cx.notify();
    }

    /// The list, as the editor's completion: an icon per kind, the label, the detail on the right. Above the word being
    /// typed, below when there is more room there, in the panel's box (the grid and its padding).
    pub(super) fn suggestion_list(&self, cx: &mut Context<Self>) -> Option<Div> {
        let m = self.suggest.menu.as_ref()?;
        let (theme, t) = (cx.theme(), crate::style::tokens(cx));
        let cursor = self.term.grid().cursor.point;
        let before = cursor.column.0 as f32 - m.word.chars().count() as f32;
        let width = self.grid.size.width + px(22.);
        let left = (px(5.) + self.cell.w * before).min(width - px(230.)).max(px(0.));
        let y = px(8.) + self.cell.h * cursor.line.0 as f32;
        let (above, below) = (y - px(2.), self.grid.size.height + px(14.) - y - self.cell.h);
        let up = above > px(MENU_HEIGHT) || above > below;
        let rows = m.items.iter().enumerate().map(|(i, s)| {
            let icon = match s.kind {
                Kind::Subcommand => Icon::new(IconName::SquareChevronRight),
                Kind::Option => Icon::new(IconName::Flag),
                Kind::Argument => Icon::new(IconName::Variable),
                Kind::Script => Icon::new(IconName::Play),
                Kind::Path if s.label.ends_with('/') => Icon::new(IconName::Folder),
                Kind::Path => Icon::new(IconName::File),
                Kind::Branch => Icon::new(IconName::GitBranch),
                // Not in the bundled set.
                Kind::History => Icon::empty().path("brand/history.svg"),
            };
            h_flex()
                .id(("suggestion", i))
                .h(px(22.))
                .flex_shrink_0()
                .gap_2()
                .px_2()
                .rounded(px(6.))
                .cursor_pointer()
                .when(i == m.selected, |row| row.bg(t.accent_muted))
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if let Some(m) = this.suggest.menu.as_mut().filter(|m| m.selected != i) {
                        m.selected = i;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.accept(i, cx)))
                .child(icon.size(px(13.)).flex_shrink_0().text_color(theme.muted_foreground))
                .child(div().flex_shrink_0().max_w_full().truncate().child(s.label.clone()))
                .children(s.detail.clone().map(|d| {
                    div().ml_auto().min_w_0().max_w(relative(0.6)).pl_4().truncate().font_family(theme.font_family.clone()).italic().text_color(theme.muted_foreground).child(d)
                }))
        });
        let list = v_flex().id("suggestions").max_h((if up { above } else { below }).min(px(MENU_HEIGHT))).overflow_y_scroll().track_scroll(&self.suggest.scroll).p_1().children(rows);
        let place = div().absolute().left(left);
        let place = if up { place.bottom(self.grid.size.height + px(18.) - y) } else { place.top(y + self.cell.h + px(2.)) };
        Some(
            place
                .occlude()
                // A click must not move the focus out of the terminal, nor start a selection.
                .on_mouse_down(MouseButton::Left, |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                })
                .min_w(px(220.))
                .max_w((width - left).min(px(560.)))
                .overflow_hidden()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(t.surface_raised)
                .shadow(t.shadow_float())
                .font_family(theme.mono_font_family.clone())
                .text_size(px(12.5))
                .text_color(theme.foreground)
                .child(list),
        )
    }
}
