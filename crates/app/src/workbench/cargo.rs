//! « Cargo » (`CargoPanel.tsx`, bottom panel): the project's build, check or clippy as cargo prints it (colours kept),
//! its tool bar and its result; `Ctrl+F9` and the palette's `cargo.*`. Diagnostics go to « Problèmes »; tests and
//! formatting run in a terminal.
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

use absinthe_core::events::CargoRun;
use absinthe_i18n::{tr, trn};
use gpui_kit::assets::IconName;
use gpui_kit::component::dock::{register_panel, BasePanel, DockPlacement, Panel, PanelEvent, PanelId};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{add, handle, Restoring, Workbench, BOTTOM_HEIGHT};
use crate::shell::CargoEvent;
use crate::ui::menu::{self, Entry};
use crate::ui::{icon, Side, Tipped as _};

type Slot = Rc<RefCell<Option<(PanelId, WeakEntity<CargoPanel>)>>>;

/// A window's Cargo panel, once there is one (a restored one included).
#[derive(Default)]
struct Slots(HashMap<AnyWindowHandle, Slot>);

impl Global for Slots {}

fn slot(window: &Window, cx: &mut App) -> Slot {
    cx.default_global::<Slots>().0.entry(window.window_handle()).or_default().clone()
}

pub(super) fn register(cx: &mut App) {
    register_panel(cx, "cargo", |_, window, cx| {
        let wb = cx.global::<Restoring>().workbench.clone();
        let project = cx.global::<Restoring>().project.clone();
        let panel = cx.new(|cx| CargoPanel::new(wb, project, cx));
        *slot(window, cx).borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        handle(panel)
    });
}

impl Workbench {
    /// « Cargo »: the one already open, or a new one at the bottom.
    pub(super) fn show_cargo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let s = slot(window, cx);
        let shown = s.borrow().clone().filter(|(id, _)| self.area.read(cx).panel(*id).is_some());
        if let Some((id, _)) = shown {
            return self.area.update(cx, |a, cx| a.select_panel(id, window, cx));
        }
        let (wb, project) = (cx.weak_entity(), self.project.clone());
        let panel = cx.new(|cx| CargoPanel::new(wb, project, cx));
        *s.borrow_mut() = Some((PanelId::from(panel.entity_id()), panel.downgrade()));
        add(&self.area, panel, DockPlacement::Bottom, Some(px(BOTTOM_HEIGHT)), window, cx);
    }

    /// `Ctrl+F9`, the palette's `cargo.*` and the panel's tools: `build`, `check`, `clippy` (shown in the panel),
    /// `stop`, `panel`. A command already running shows in the panel; another failure in a dialog.
    pub(crate) fn run_cargo(&mut self, what: &str, window: &mut Window, cx: &mut Context<Self>) {
        match what {
            "stop" => self.project.cargo_stop(),
            "panel" => self.show_cargo(window, cx),
            command => {
                self.show_cargo(window, cx);
                if let Err(e) = self.project.cargo_run(command) {
                    if e != tr!("rs.app.cargo.a_cargo_command_is_already") {
                        crate::ui::dialog::fail(e, window, cx);
                    }
                }
            }
        }
    }

    /// « Tester » / « Formater »: `cargo test` / `cargo fmt` typed in a new terminal, where Cargo runs; restricted
    /// projects refuse (the project's config could alias them, its toolchain file name the cargo).
    fn cargo_terminal(&mut self, sub: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.restricted {
            return crate::ui::dialog::fail(absinthe_core::trust::restricted_reason(), window, cx);
        }
        let Some(dir) = crate::shell::cargo_dir(&self.project.root) else {
            return crate::ui::dialog::fail(tr!("rs.app.cargo.no_cargo_toml_in_the"), window, cx);
        };
        match crate::shell::cargo_line(&[sub]) {
            Ok(line) => self.typed_terminal(&dir, line, window, cx),
            Err(e) => crate::ui::dialog::fail(e, window, cx),
        }
    }
}

pub struct CargoPanel {
    wb: WeakEntity<Workbench>,
    run: Option<CargoRun>,
    /// What the view shows, as cargo printed it (its last 256 KiB, as the core keeps).
    output: String,
    /// `output` as styled text, made again when it changes.
    styled: Option<(SharedString, Vec<(Range<usize>, HighlightStyle)>)>,
    scroll: ScrollHandle,
    /// Follows the end unless the user scrolled up.
    at_end: bool,
    focus: FocusHandle,
    _following: Task<()>,
}

impl EventEmitter<PanelEvent> for CargoPanel {}

impl CargoPanel {
    fn new(wb: WeakEntity<Workbench>, project: crate::shell::Project, cx: &mut Context<Self>) -> Self {
        let (state, mut rx) = project.cargo_follow();
        let (run, output) = state.map_or((None, String::new()), |(r, o)| (Some(r), o));
        let following = cx.spawn(async move |this, cx| {
            use futures::StreamExt as _;
            while let Some(first) = rx.next().await {
                // What came meanwhile is drawn at once (a build prints in bursts).
                let mut batch = vec![first];
                while let Ok(ev) = rx.try_recv() {
                    batch.push(ev);
                }
                if this.update(cx, |this, cx| batch.into_iter().for_each(|ev| this.apply(ev, cx))).is_err() {
                    break;
                }
            }
        });
        Self { wb, run, output, styled: None, scroll: ScrollHandle::new(), at_end: true, focus: cx.focus_handle(), _following: following }
    }

    fn apply(&mut self, ev: CargoEvent, cx: &mut Context<Self>) {
        match ev {
            CargoEvent::Run(r) => {
                // A newer run starts on a clean view; an older run's end, told late, is dropped.
                if self.run.as_ref().is_some_and(|old| r.id < old.id) {
                    return;
                }
                if self.run.as_ref().is_none_or(|old| old.id != r.id) {
                    self.output.clear();
                    self.at_end = true;
                }
                self.run = Some(r);
            }
            CargoEvent::Output(text) => crate::shell::push_cargo_output(&mut self.output, &text),
        }
        self.styled = None;
        if self.at_end {
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn running(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.success.is_none())
    }

    fn restricted(&self, cx: &App) -> bool {
        self.wb.upgrade().is_some_and(|w| w.read(cx).restricted)
    }

    /// The menu of the output: copy, clear, run again, stop.
    fn menu(&self, view: WeakEntity<Self>, cx: &App) -> Vec<Entry> {
        let all = plain(&self.output);
        let (running, blocked) = (self.running(), self.restricted(cx));
        let last = self.run.as_ref().and_then(|r| r.command.split(' ').nth(1).map(str::to_string));
        let (wb, wb2) = (self.wb.clone(), self.wb.clone());
        let again_label = match &self.run {
            Some(r) => tr!("cargoPanel.rerun", command = r.command.as_str()),
            None => tr!("cargoPanel.rerun_the_last_command").to_string(),
        };
        let again_label = if blocked { tr!("projectStore.restricted_label", label = again_label.as_str()) } else { again_label };
        let has_output = !self.output.is_empty();
        let mut again = Entry::item(again_label, {
            let last = last.clone();
            move |window, cx| {
                if let Some(cmd) = &last {
                    wb.update(cx, |w, cx| w.run_cargo(cmd, window, cx)).ok();
                }
            }
        })
        .icon(IconName::RotateCw)
        .disabled(last.is_none() || running || blocked);
        if last.as_deref() == Some("build") {
            again = again.shortcut(crate::keymap::label("cargoBuild"));
        }
        vec![
            // shortcut: the output is plain styled text in the GPUI app (no selection yet): « Copier la sélection » stays
            // disabled until text selection comes to the read-only views.
            Entry::item(tr!("cargoPanel.copy_selection"), |_, _| {}).icon(IconName::Copy).disabled(true),
            {
                let t = all.clone();
                Entry::item(tr!("cargoPanel.copy_all_output"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(t.clone()))).icon(IconName::Copy).disabled(all.trim().is_empty())
            },
            Entry::item(tr!("cargoPanel.clear_view"), move |_, cx| {
                view.update(cx, |p, cx| {
                    p.output.clear();
                    p.styled = None;
                    cx.notify();
                })
                .ok();
            })
            .icon(IconName::Eraser)
            .disabled(!has_output),
            Entry::Separator,
            again,
            Entry::item(tr!("cargoPanel.stop"), move |window, cx| drop(wb2.update(cx, |w, cx| w.run_cargo("stop", window, cx)))).icon(IconName::OctagonX).disabled(!running),
        ]
    }
}

/// The output without colours, and without the lines cargo rewrote after a carriage return (« Copier toute la sortie »).
fn plain(text: &str) -> String {
    styled_text(text, &[Hsla::default(); 16], Hsla::default()).0
}

/// SGR state of the text being read.
#[derive(Clone, Copy, PartialEq, Default)]
struct Sgr {
    fg: Option<Hsla>,
    bold: bool,
    dim: bool,
}

/// `text` as cargo's terminal would show it: its SGR colours (the terminal's palette `ansi`, dim at half `muted`'s
/// weight) as highlights, the other escape sequences dropped, a line rewritten after `\r` kept from there.
fn styled_text(text: &str, ansi: &[Hsla; 16], muted: Hsla) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let mut out = String::with_capacity(text.len());
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    let mut sgr = Sgr::default();
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = &line[line.rfind('\r').map_or(0, |i| i + 1)..];
        let mut chars = line.char_indices().peekable();
        while let Some((_, c)) = chars.next() {
            if c != '\x1b' {
                let start = out.len();
                out.push(c);
                if sgr != Sgr::default() {
                    let style = HighlightStyle {
                        color: sgr.fg.or(sgr.dim.then_some(muted)),
                        font_weight: sgr.bold.then_some(FontWeight::MEDIUM),
                        ..Default::default()
                    };
                    match runs.last_mut() {
                        Some((r, s)) if r.end == start && *s == style => r.end = out.len(),
                        _ => runs.push((start..out.len(), style)),
                    }
                }
                continue;
            }
            if chars.peek().map(|(_, c)| *c) != Some('[') {
                chars.next();
                continue;
            }
            chars.next();
            let mut params = String::new();
            let mut last = None;
            for (_, c) in chars.by_ref() {
                if ('\x40'..='\x7e').contains(&c) {
                    last = Some(c);
                    break;
                }
                params.push(c);
            }
            if last == Some('m') {
                apply_sgr(&mut sgr, &params, ansi);
            }
        }
        if lines.peek().is_some() {
            out.push('\n');
        }
    }
    (out, runs)
}

fn apply_sgr(sgr: &mut Sgr, params: &str, ansi: &[Hsla; 16]) {
    let codes: Vec<u32> = params.split(';').map(|p| p.parse().unwrap_or(0)).collect();
    let mut i = 0;
    while i < codes.len() {
        match codes[i] {
            0 => *sgr = Sgr::default(),
            1 => sgr.bold = true,
            2 => sgr.dim = true,
            22 => (sgr.bold, sgr.dim) = (false, false),
            c @ 30..=37 => sgr.fg = Some(ansi[(c - 30) as usize]),
            c @ 90..=97 => sgr.fg = Some(ansi[(c - 90 + 8) as usize]),
            39 => sgr.fg = None,
            38 => match codes.get(i + 1) {
                Some(5) => {
                    sgr.fg = codes.get(i + 2).map(|&n| crate::terminal::indexed(n as u8, ansi));
                    i += 2;
                }
                Some(2) => {
                    let c = |k: usize| codes.get(i + k).copied().unwrap_or(0).min(255);
                    sgr.fg = Some(crate::terminal::rgb_to_hsla((c(2) << 16) | (c(3) << 8) | c(4)));
                    i += 4;
                }
                _ => {}
            },
            _ => {}
        }
        i += 1;
    }
}

impl Focusable for CargoPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl BasePanel for CargoPanel {
    fn panel_name(&self) -> &'static str {
        "cargo"
    }
}

impl Panel for CargoPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        "Cargo"
    }
}

impl Render for CargoPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let (running, blocked) = (self.running(), self.restricted(cx));
        let restricted_label = tr!("projectStore.trust_the_project_to_run").to_string();
        let (hover, fg) = (theme.list_hover, theme.foreground);
        // `blocked`: restricted mode, shown inert, its tooltip says why; `disabled`: not now (40 %, no hover).
        // shortcut: the labels always show (Tauri hides them under 34 rem, a container query); hide them by the
        // panel's width when a narrow bottom group needs it.
        let tool = |id: &'static str, label: &str, tip: &str, name: IconName, shortcut: Option<String>, disabled: bool, blocked: bool, run: Box<dyn Fn(&mut Window, &mut App)>| {
            h_flex()
                .id(id)
                .h_6()
                .flex_shrink_0()
                .items_center()
                .gap(px(6.))
                .whitespace_nowrap()
                .rounded(px(6.))
                .px_2()
                .text_size(px(11.5))
                .text_color(muted)
                .tip(Side::Bottom, if blocked { restricted_label.clone() } else { tip.to_string() }, shortcut)
                .child(icon(name, 14.))
                .child(label.to_string())
                .map(|b| if disabled || blocked { b.opacity(0.4) } else { b.hover(move |s| s.bg(hover).text_color(fg)).on_click(move |_, window, cx| run(window, cx)) })
        };
        let wb = self.wb.clone();
        let call = move |what: &'static str| -> Box<dyn Fn(&mut Window, &mut App)> {
            let wb = wb.clone();
            Box::new(move |window, cx| drop(wb.update(cx, |w, cx| w.run_cargo(what, window, cx))))
        };
        let wb = self.wb.clone();
        let terminal = move |sub: &'static str| -> Box<dyn Fn(&mut Window, &mut App)> {
            let wb = wb.clone();
            Box::new(move |window, cx| drop(wb.update(cx, |w, cx| w.cargo_terminal(sub, window, cx))))
        };
        let status = self.run.as_ref().map(|run| {
            let counts: Vec<String> = [(run.errors > 0).then(|| trn!("count.errors_word_one", "count.errors_word_other", run.errors)), (run.warnings > 0).then(|| trn!("count.warning_one", "count.warning_other", run.warnings))].into_iter().flatten().collect();
            let word = if running { tr!("cargoPanel.running") } else if run.success == Some(true) { tr!("cargoPanel.done") } else { tr!("cargoPanel.failed") };
            let mark = if running {
                icon(IconName::LoaderCircle, 14.).with_animation("cargo-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d)))).into_any_element()
            } else if run.success == Some(true) {
                icon(IconName::CircleCheck, 14.).text_color(theme.primary).into_any_element()
            } else {
                icon(IconName::CircleX, 14.).text_color(theme.danger).into_any_element()
            };
            h_flex()
                .min_w_0()
                .items_center()
                .gap(px(6.))
                .whitespace_nowrap()
                .text_size(px(11.5))
                .text_color(muted)
                .child(div().flex_shrink_0().child(mark))
                .child(div().flex_shrink_0().font_family("JetBrains Mono").text_size(px(11.)).text_color(theme.foreground).child(run.command.clone()))
                .child(div().min_w_0().truncate().child(if counts.is_empty() { word.to_string() } else { format!("{word} · {}", counts.join(" · ")) }))
        });
        let bar = h_flex()
            .h_9()
            .flex_shrink_0()
            .items_center()
            .gap_1()
            .pl_2()
            .pr(px(10.))
            .child(tool("cargo-build", tr!("cargoPanel.build"), tr!("cargoPanel.build_cargo_build"), IconName::Hammer, Some(crate::keymap::label("cargoBuild")), running, blocked, call("build")))
            .child(tool("cargo-clippy", "Clippy", tr!("cargoPanel.analyze_with_clippy_cargo_clippy"), IconName::Paperclip, None, running, blocked, call("clippy")))
            .child(tool("cargo-test", tr!("cargoPanel.test"), tr!("cargoPanel.run_tests_in_a_terminal"), IconName::FlaskConical, None, false, blocked, terminal("test")))
            .child(tool("cargo-fmt", tr!("cargoPanel.format"), tr!("cargoPanel.format_code_cargo_fmt"), IconName::TextAlignStart, None, false, blocked, terminal("fmt")))
            .child(tool("cargo-stop", tr!("cargoPanel.stop"), tr!("cargoPanel.stop_the_running_command"), IconName::Square, None, !running, false, call("stop")))
            .child(div().flex_1())
            .children(status);
        let ansi = crate::terminal::ansi(cx);
        let output = &self.output;
        let (text, runs) = self.styled.get_or_insert_with(|| {
            let (s, r) = styled_text(output, &ansi, muted.opacity(0.7));
            (s.into(), r)
        });
        let body = div()
            .id("cargo-output")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .on_scroll(cx.listener(|this, _, _, cx| {
                let (offset, max) = (this.scroll.offset().y, this.scroll.max_offset().y);
                this.at_end = max - (-offset) < px(4.);
                cx.notify();
            }))
            .px_4()
            .pb(px(10.))
            .font_family("JetBrains Mono")
            .text_size(px(12.))
            .line_height(px(19.))
            .text_color(theme.foreground)
            .child(StyledText::new(text.clone()).with_highlights(runs.iter().cloned()));
        let view = cx.entity().downgrade();
        let body = menu::context(body, move |_, cx| view.upgrade().map(|v| v.read(cx).menu(view.clone(), cx)).unwrap_or_default());
        v_flex()
            .size_full()
            .bg(theme.background)
            .track_focus(&self.focus)
            .child(bar)
            .child(div().relative().flex_1().min_h_0().child(body).child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll)))
    }
}

#[cfg(test)]
mod tests {
    use super::styled_text;
    use gpui_kit::Hsla;

    #[test]
    fn colours_become_runs_and_rewritten_lines_keep_their_end() {
        let red = gpui_kit::red();
        let mut ansi = [Hsla::default(); 16];
        ansi[1] = red;
        let (text, runs) = styled_text("\x1b[1m\x1b[31merror\x1b[0m: x\nold\rnew\r\n\x1b[?25lend", &ansi, Hsla::default());
        assert_eq!(text, "error: x\nnew\nend");
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].0, 0..5);
        assert_eq!(runs[0].1.color, Some(red));
    }
}
