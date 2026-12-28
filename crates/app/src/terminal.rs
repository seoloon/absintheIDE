//! A terminal: the core owns the shell (PTY, scrollback, flow control), `alacritty_terminal` reads its bytes into a
//! grid, this panel draws the grid. What the keys and the mouse do is in `input`, the shell's suggestions in `suggest`.
mod input;
mod suggest;

use std::sync::Arc;

use absinthe_core::ids::TermId;
use absinthe_core::terminal::{TermOutput, Terminals};
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::Column;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, StdSyncHandler};
use alacritty_terminal::vte::{Parser, Perform};
use alacritty_terminal::Term;
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::shell::Project;

const FONT_SIZE: f32 = 13.;
const SCROLLBACK: usize = 10_000;

actions!(terminal, [ShowSuggestions]);

/// The core's side of the view: the bytes it reads from the shell reach the panel through a channel.
struct Output(UnboundedSender<Vec<u8>>);

impl TermOutput for Output {
    fn send(&self, bytes: Vec<u8>) -> bool {
        self.0.unbounded_send(bytes).is_ok()
    }
}

/// What the emulator asks of the shell (answers to queries such as the cursor position) goes straight back to it.
struct Proxy {
    terminals: Arc<Terminals>,
    id: TermId,
}

impl EventListener for Proxy {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            let _ = self.terminals.write(self.id, text.as_bytes());
        }
    }
}

struct Size {
    cols: usize,
    lines: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Sees the end of the shell's prompt go by: its integration's `B` mark (OSC 133 / 633).
#[derive(Default)]
struct PromptEnd(bool);

impl Perform for PromptEnd {
    fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
        self.0 = matches!(params, [b"133" | b"633", b"B", ..]);
    }

    fn terminated(&self) -> bool {
        self.0
    }
}

pub struct TerminalPanel {
    terminals: Arc<Terminals>,
    project: Project,
    id: TermId,
    term: Term<Proxy>,
    processor: Processor<StdSyncHandler>,
    marks: Parser,
    size: (usize, usize),
    /// Where the grid was last drawn, for the mouse and the suggestions' place.
    grid: Bounds<Pixels>,
    cell: Size2,
    /// The selection follows the mouse.
    selecting: bool,
    /// The button a program that reads the mouse was told of, until its release.
    reported: Option<u8>,
    /// What the system is composing (a dead key, an input method), drawn at the cursor.
    composing: String,
    suggest: suggest::Suggest,
    /// A task's name (its tab says it, as `add_titled_panel` does); the shell's otherwise.
    title: Option<String>,
    focus: FocusHandle,
    /// Moved to another window: its shell goes on there.
    moved: bool,
    _reader: Task<()>,
}

/// Every terminal shown, in any window: what quitting names when its command still runs.
#[derive(Default)]
struct Shown(Vec<WeakEntity<TerminalPanel>>);

impl Global for Shown {}

/// The terminals shown now, with their tab's name; one moved to another window counts once.
pub fn open_terminals(cx: &App) -> Vec<(TermId, String)> {
    let shown = cx.try_global::<Shown>().into_iter().flat_map(|s| &s.0).filter_map(|t| t.upgrade());
    shown.map(|t| t.read(cx)).filter(|t| !t.moved).map(|t| (t.id, t.name())).collect()
}

impl TerminalPanel {
    /// Starts a shell in `cwd` (a folder of the project) and shows it.
    pub fn open(project: &Project, cwd: &std::path::Path, program: Option<&std::path::Path>, cx: &mut App) -> Result<Entity<Self>, String> {
        let (id, title) = project.spawn_shell(cwd, program)?;
        Ok(cx.new(|cx| {
            let mut panel = Self::attach(project, id, cx);
            panel.title = title;
            panel
        }))
    }

    /// A new terminal in `cwd` where `line` is typed once the shell waits for input (`type_when_ready`): the
    /// dependency managers' and the tools' commands, run where the user sees them. `typed` gets its id once it is.
    pub fn open_typed(project: &Project, cwd: &std::path::Path, line: String, typed: Option<std::sync::mpsc::SyncSender<TermId>>, cx: &mut App) -> Result<Entity<Self>, String> {
        // The lines typed are written for the default shell, whatever the user's.
        let (id, title) = project.spawn_shell(cwd, Some(&absinthe_core::terminal::default_shell_path()))?;
        let typing = project.shell().terminals.clone();
        // Runs on the shell's runtime whether or not its result is awaited.
        drop(project.shell().spawn(async move {
            use absinthe_core::terminal::shell::ShellState;
            let start = std::time::Instant::now();
            let (mut seen, mut quiet_since) = (0, start);
            while start.elapsed() < std::time::Duration::from_secs(15) {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                let Ok(n) = typing.bytes(id) else { return };
                if typing.shell_state(id) == Ok(ShellState::Input) {
                    break;
                }
                if n != seen {
                    (seen, quiet_since) = (n, std::time::Instant::now());
                } else if n > 0 && quiet_since.elapsed() >= std::time::Duration::from_millis(500) {
                    break;
                }
            }
            // In the same write: Ctrl+Home deletes the input before the cursor in PowerShell and cmd, Ctrl+U in zsh and bash.
            let clear = if cfg!(windows) { "\x1b[1;5H" } else { "\x15" };
            let written = tokio::task::spawn_blocking(move || typing.write(id, format!("{clear}{line}\r").as_bytes())).await;
            if let (Ok(Ok(())), Some(typed)) = (written, typed) {
                let _ = typed.send(id);
            }
        }));
        Ok(cx.new(|cx| {
            let mut panel = Self::attach(project, id, cx);
            panel.title = title;
            panel
        }))
    }

    /// Its shell runs a command (closing would stop it).
    pub fn busy(&self) -> bool {
        !self.terminals.running_children(&[self.id]).is_empty()
    }

    /// The tab's name.
    pub fn name(&self) -> String {
        self.title.clone().unwrap_or_else(absinthe_core::terminal::default_shell_name)
    }

    /// The terminal of a task the core started (`Project::run_task`).
    pub fn open_task(project: &Project, id: TermId, name: String, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut panel = Self::attach(project, id, cx);
            panel.title = Some(name);
            panel
        })
    }

    /// Leaves this tab without ending its shell, which another window's tab takes (`adopt`): its id and name.
    pub fn release(&mut self) -> (TermId, Option<String>) {
        self.moved = true;
        (self.id, self.title.clone())
    }

    /// The tab of a shell `release`d by another window.
    pub fn adopt(project: &Project, id: TermId, title: Option<String>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let mut panel = Self::attach(project, id, cx);
            panel.title = title;
            panel
        })
    }

    fn attach(project: &Project, id: TermId, cx: &mut Context<Self>) -> Self {
        let terminals = project.shell().terminals.clone();
        let me = cx.weak_entity();
        let shown = cx.default_global::<Shown>();
        shown.0.retain(|t| t.upgrade().is_some());
        shown.0.push(me);
        let term = Term::new(Config { scrolling_history: SCROLLBACK, ..Config::default() }, &Size { cols: 80, lines: 24 }, Proxy { terminals: terminals.clone(), id });
        let (tx, mut rx) = unbounded();
        // Replays what the shell printed so far, then streams.
        // `id` was just started: it exists.
        let _ = terminals.attach(id, Box::new(Output(tx)));
        let reader = cx.spawn({
            let terminals = terminals.clone();
            async move |this, cx| {
                while let Some(bytes) = rx.next().await {
                    let n = bytes.len() as u64;
                    let alive = this
                        .update(cx, |this, cx| {
                            this.read(&bytes);
                            this.output_drawn(cx);
                            cx.notify();
                        })
                        .is_ok();
                    // The core slows the shell down until the view says what it drew.
                    let _ = terminals.ack(id, n);
                    if !alive {
                        break;
                    }
                }
            }
        });
        Self {
            terminals,
            project: project.clone(),
            id,
            term,
            processor: Processor::default(),
            marks: Parser::new(),
            size: (80, 24),
            grid: Bounds::default(),
            cell: Size2 { w: px(8.), h: px(17.) },
            selecting: false,
            reported: None,
            composing: String::new(),
            suggest: suggest::Suggest::default(),
            title: None,
            focus: cx.focus_handle(),
            moved: false,
            _reader: reader,
        }
    }

    /// The shell's output, up to each end of its prompt: what is on the cursor's line then is the prompt.
    fn read(&mut self, bytes: &[u8]) {
        if let Some(prompt) = read(&mut self.term, &mut self.processor, &mut self.marks, bytes) {
            self.suggest.prompt = Some(prompt);
        }
    }

    fn write(&self, bytes: &[u8]) {
        let _ = self.terminals.write(self.id, bytes);
    }

    /// Cells that fit in `bounds`, told to the emulator and to the shell when they change.
    fn fit(&mut self, bounds: Bounds<Pixels>, cell: Size2, cx: &mut Context<Self>) {
        (self.grid, self.cell) = (bounds, cell);
        let cols = ((bounds.size.width / cell.w).floor() as usize).max(2);
        let lines = ((bounds.size.height / cell.h).floor() as usize).max(1);
        if (cols, lines) != self.size {
            self.size = (cols, lines);
            self.close_menu(cx);
            self.term.resize(Size { cols, lines });
            let _ = self.terminals.resize(self.id, cols as u16, lines as u16);
        }
    }
}

/// How the grid is drawn: the font and the default colors.
#[derive(Clone)]
struct Look {
    font: Font,
    fg: Hsla,
    bg: Hsla,
    /// The 16 named colors (the design's colors).
    ansi: [Hsla; 16],
    cursor: Hsla,
    selection: Hsla,
    focused: bool,
}

/// `xtermTheme`: the named colors from the design tokens.
pub(crate) fn ansi(cx: &App) -> [Hsla; 16] {
    let (theme, t) = (cx.theme(), crate::style::tokens(cx));
    let design = [
        t.surface_raised, theme.danger, t.syntax_string, t.syntax_function, t.syntax_type, t.syntax_keyword, t.syntax_type, theme.muted_foreground,
        t.syntax_comment, theme.danger, theme.primary, t.syntax_function, t.syntax_type, t.syntax_macro, t.syntax_type, theme.foreground,
    ];
    std::array::from_fn(|i| crate::style::plugin_color(cx, crate::style::ANSI[i]).unwrap_or(design[i]))
}

#[derive(Clone, Copy)]
struct Size2 {
    w: Pixels,
    h: Pixels,
}

/// Feeds `bytes` to the emulator; the line up to the end of the shell's last prompt in them, if any.
fn read<T: EventListener>(term: &mut Term<T>, processor: &mut Processor<StdSyncHandler>, marks: &mut Parser, mut bytes: &[u8]) -> Option<String> {
    let mut prompt = None;
    while !bytes.is_empty() {
        let mut end = PromptEnd::default();
        let n = marks.advance_until_terminated(&mut end, bytes);
        processor.advance(term, &bytes[..n]);
        bytes = &bytes[n..];
        if end.0 {
            prompt = Some(line_to_cursor(term));
        }
    }
    prompt
}

/// The cursor's line up to the cursor, with the rows it wraps from.
fn line_to_cursor<T>(term: &Term<T>) -> String {
    let (grid, last) = (term.grid(), term.last_column());
    let cur = grid.cursor.point;
    let mut row = cur.line;
    while row > term.topmost_line() && grid[row - 1i32][last].flags.contains(Flags::WRAPLINE) {
        row -= 1i32;
    }
    let mut text = String::new();
    while row <= cur.line {
        let end = if row < cur.line || grid.cursor.input_needs_wrap { grid.columns() } else { cur.column.0 };
        let cells = (0..end).map(|c| &grid[row][Column(c)]);
        text.extend(cells.filter(|c| !c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)).map(|c| c.c));
        row += 1i32;
    }
    text
}

/// The xterm palette: the 16 named colors, the 6×6×6 cube, the grays.
pub(crate) fn indexed(i: u8, ansi: &[Hsla; 16]) -> Hsla {
    if let Some(c) = ansi.get(usize::from(i)) {
        return *c;
    }
    const BASE: [u32; 16] = [
        0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
    ];
    let rgb = match i {
        0..=15 => BASE[i as usize],
        16..=231 => {
            let n = u32::from(i) - 16;
            let level = |v: u32| if v == 0 { 0 } else { 55 + 40 * v };
            (level(n / 36) << 16) | (level(n / 6 % 6) << 8) | level(n % 6)
        }
        _ => {
            let v = 8 + 10 * (u32::from(i) - 232);
            (v << 16) | (v << 8) | v
        }
    };
    rgb_to_hsla(rgb)
}

pub(crate) fn rgb_to_hsla(rgb: u32) -> Hsla {
    Rgba { r: ((rgb >> 16) & 0xff) as f32 / 255., g: ((rgb >> 8) & 0xff) as f32 / 255., b: (rgb & 0xff) as f32 / 255., a: 1. }.into()
}

fn resolve(color: Color, look: &Look) -> Hsla {
    let (fg, bg) = (look.fg, look.bg);
    match color {
        Color::Spec(c) => rgb_to_hsla((u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b)),
        Color::Indexed(i) => indexed(i, &look.ansi),
        Color::Named(n) => match n {
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::DimForeground => fg,
            NamedColor::Background => bg,
            NamedColor::Cursor => fg,
            n => indexed(
                match n as usize {
                    i @ 0..=15 => i as u8,
                    // dim colors: the plain ones
                    i @ 259..=266 => (i - 259) as u8,
                    _ => 7,
                },
                &look.ansi,
            ),
        },
    }
}

impl Focusable for TerminalPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<PanelEvent> for TerminalPanel {}

impl Render for TerminalPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let paint_this = this.clone();
        if !self.focus.is_focused(window) {
            self.close_menu(cx);
        }
        let suggestions = self.suggestion_list(cx);
        let (ansi, focused) = (ansi(cx), self.focus.is_focused(window));
        let theme = cx.theme();
        // Symbols JetBrains Mono lacks (`⏺` of Claude Code).
        let fallbacks = Some(FontFallbacks::from_fonts(vec!["Segoe UI Symbol".into()]));
        let font = Font { family: theme.mono_font_family.clone(), fallbacks, ..Font::default() };
        let (fg, bg) = (theme.foreground, theme.background);
        let size = px(FONT_SIZE);
        let line_height = px((FONT_SIZE * 1.25).ceil());
        let weak = this.downgrade();
        let look = Look { font: font.clone(), fg, bg, ansi, cursor: theme.primary, selection: theme.selection, focused };
        div()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // macOS's Edit menu.
            .on_action(cx.listener(|this, _: &gpui_kit::component::input::Copy, _, cx| this.copy(cx)))
            .on_action(cx.listener(|this, _: &gpui_kit::component::input::Paste, _, cx| this.paste_clipboard(cx)))
            .on_action(cx.listener(|this, _: &gpui_kit::component::input::SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &ShowSuggestions, _, cx| {
                if this.waits_for_input() && this.suggests() {
                    this.show_suggestions(cx);
                } else {
                    // The running program's key.
                    cx.propagate();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::context_menu))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_scroll(cx.listener(move |this, ev, _, cx| this.scroll(ev, line_height, cx)))
            .size_full()
            .relative()
            .bg(bg)
            // The grid inside 8 px above and below, 14 px on the left, 8 px on the right.
            .pt_2()
            .pb_2()
            .pl(px(14.))
            .pr_2()
            .child(
                canvas(
                    {
                        let font = font.clone();
                        move |bounds, window, cx| {
                            let system = window.text_system();
                            let id = system.resolve_font(&font);
                            let w = system.advance(id, size, 'm').map_or(px(8.), |a| a.width);
                            let cell = Size2 { w, h: line_height };
                            weak.update(cx, |this, cx| this.fit(bounds, cell, cx)).ok();
                            cell
                        }
                    },
                    move |bounds, cell, window, cx| {
                        let focus = paint_this.read(cx).focus.clone();
                        window.handle_input(&focus, ElementInputHandler::new(bounds, paint_this.clone()), cx);
                        // The window's moves: a selection goes on outside the panel.
                        let following = paint_this.downgrade();
                        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Bubble {
                                following.update(cx, |this, cx| this.mouse_move(ev, window, cx)).ok();
                            }
                        });
                        paint_this.update(cx, |this, cx| this.paint(bounds, cell, &look, window, cx));
                    },
                )
                .size_full(),
            )
            .children(suggestions)
    }
}

impl TerminalPanel {
    fn paint(&self, bounds: Bounds<Pixels>, cell: Size2, look: &Look, window: &mut Window, cx: &mut App) {
        let (font, fg, bg) = (&look.font, look.fg, look.bg);
        let content = self.term.renderable_content();
        let (offset, selection) = (content.display_offset as i32, content.selection);
        // One string and its styled runs per row.
        let mut rows: Vec<(String, Vec<TextRun>)> = (0..self.size.1).map(|_| (String::new(), Vec::new())).collect();
        for item in content.display_iter {
            let c = item.cell;
            if c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
                continue;
            }
            let row = item.point.line.0 + offset;
            let Some((text, runs)) = usize::try_from(row).ok().and_then(|r| rows.get_mut(r)) else { continue };
            let (mut front, mut back) = (resolve(c.fg, look), resolve(c.bg, look));
            if c.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut front, &mut back);
            }
            if c.flags.contains(Flags::DIM) {
                front.a *= 0.7;
            }
            if selection.is_some_and(|s| s.contains(item.point)) {
                back = look.selection;
            }
            let ch = if c.flags.contains(Flags::HIDDEN) || c.c == '\0' { ' ' } else { c.c };
            // Cells are in column order: pad skipped columns so text lines up.
            let col = item.point.column.0;
            let have = text.chars().count();
            for _ in have..col {
                text.push(' ');
                push_run(runs, 1, font, fg, None, false, false);
            }
            text.push(ch);
            let weight_bold = c.flags.contains(Flags::BOLD);
            push_run(runs, ch.len_utf8(), font, front, (back != bg).then_some(back), weight_bold, c.flags.contains(Flags::UNDERLINE));
        }
        let origin = bounds.origin;
        for (i, (text, runs)) in rows.into_iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let line = window.text_system().shape_line(text.into(), px(FONT_SIZE), &runs, None);
            let at = point(origin.x, origin.y + cell.h * i as f32);
            let _ = line.paint_background(at, cell.h, TextAlign::Left, None, window, cx);
            let _ = line.paint(at, cell.h, TextAlign::Left, None, window, cx);
        }
        let cur = content.cursor.point;
        if offset == 0 && !self.composing.is_empty() {
            let underline = Some(UnderlineStyle { thickness: px(1.), color: Some(fg), wavy: false });
            let run = TextRun { len: self.composing.len(), font: font.clone(), color: fg, background_color: Some(bg), underline, strikethrough: None };
            let line = window.text_system().shape_line(self.composing.clone().into(), px(FONT_SIZE), &[run], None);
            let at = point(origin.x + cell.w * cur.column.0 as f32, origin.y + cell.h * cur.line.0 as f32);
            let _ = line.paint_background(at, cell.h, TextAlign::Left, None, window, cx);
            let _ = line.paint(at, cell.h, TextAlign::Left, None, window, cx);
        } else if offset == 0 && content.mode.contains(TermMode::SHOW_CURSOR) {
            let at = point(origin.x + cell.w * cur.column.0 as f32, origin.y + cell.h * cur.line.0 as f32);
            // xterm: a block in the accent, its letter in the surface color; an outline while the terminal is not focused.
            let cell_bounds = Bounds::new(at, size(cell.w, cell.h));
            if look.focused {
                window.paint_quad(fill(cell_bounds, look.cursor));
                let ch = self.term.grid()[cur].c;
                if ch != ' ' && ch != '\0' {
                    let run = TextRun { len: ch.len_utf8(), font: font.clone(), color: look.bg, background_color: None, underline: None, strikethrough: None };
                    let line = window.text_system().shape_line(ch.to_string().into(), px(FONT_SIZE), &[run], None);
                    let _ = line.paint(at, cell.h, TextAlign::Left, None, window, cx);
                }
            } else {
                window.paint_quad(outline(cell_bounds, look.cursor, BorderStyle::Solid));
            }
        }
    }
}

fn push_run(runs: &mut Vec<TextRun>, len: usize, font: &Font, color: Hsla, background: Option<Hsla>, bold: bool, underline: bool) {
    let mut font = font.clone();
    if bold {
        font.weight = FontWeight::BOLD;
    }
    let underline = underline.then(|| UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false });
    if let Some(last) = runs.last_mut()
        && last.font == font
        && last.color == color
        && last.background_color == background
        && last.underline == underline
    {
        last.len += len;
        return;
    }
    runs.push(TextRun { len, font, color, background_color: background, underline, strikethrough: None });
}

impl BasePanel for TerminalPanel {
    fn panel_name(&self) -> &'static str {
        "terminal"
    }
}

impl Panel for TerminalPanel {
    fn title(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::component::h_flex().gap_2().child(crate::ui::icon(gpui_kit::assets::IconName::Terminal, 14.).flex_shrink_0()).child(self.title.clone().unwrap_or_else(absinthe_core::terminal::default_shell_name))
    }
}

impl Drop for TerminalPanel {
    fn drop(&mut self) {
        // The panel is closed (or the window): the shell ends with it.
        if !self.moved {
            self.terminals.kill(self.id);
        }
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute, which shadows the standard one.
    use super::{line_to_cursor, read, Size};
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
    use alacritty_terminal::vte::Parser;
    use alacritty_terminal::Term;

    #[test]
    fn the_input_typed_is_read_after_the_prompt_even_wrapped() {
        let mut term = Term::new(Config::default(), &Size { cols: 10, lines: 4 }, VoidListener);
        let (mut processor, mut marks) = (Processor::<StdSyncHandler>::default(), Parser::new());
        // The mark comes in two pieces; a command's output and another OSC before it are not the prompt.
        assert_eq!(read(&mut term, &mut processor, &mut marks, b"out\r\n\x1b]0;title\x07\x1b]133;A\x07PS> \x1b]63"), None);
        assert_eq!(read(&mut term, &mut processor, &mut marks, b"3;B;nonce\x07git ").as_deref(), Some("PS> "));
        assert_eq!(read(&mut term, &mut processor, &mut marks, b"checkout m"), None);
        assert_eq!(line_to_cursor(&term), "PS> git checkout m");
    }
}
