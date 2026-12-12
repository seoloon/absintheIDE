//! A terminal: the core owns the shell (PTY, scrollback, flow control), `alacritty_terminal` reads its bytes into a
//! grid, this panel draws the grid and turns keys into bytes.
use std::sync::Arc;

use absinthe_core::ids::TermId;
use absinthe_core::terminal::{TermOutput, Terminals};
use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor, StdSyncHandler};
use alacritty_terminal::Term;
use futures::channel::mpsc::{unbounded, UnboundedSender};
use futures::StreamExt as _;
use gpui_kit::component::dock::{BasePanel, Panel, PanelEvent};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

use crate::shell::Project;

const FONT_SIZE: f32 = 13.;
const SCROLLBACK: usize = 10_000;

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

pub struct TerminalPanel {
    terminals: Arc<Terminals>,
    id: TermId,
    term: Term<Proxy>,
    processor: Processor<StdSyncHandler>,
    size: (usize, usize),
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
    pub fn open(project: &Project, cwd: &std::path::Path, cx: &mut App) -> Result<Entity<Self>, String> {
        let terminals = project.shell().terminals.clone();
        let (id, title) = project.spawn_shell(cwd)?;
        Ok(cx.new(|cx| {
            let mut panel = Self::attach(terminals, id, cx);
            panel.title = title;
            panel
        }))
    }

    /// A new terminal in `cwd` where `line` is typed once the shell waits for input (`type_when_ready`): the
    /// dependency managers' and the tools' commands, run where the user sees them.
    pub fn open_typed(project: &Project, cwd: &std::path::Path, line: String, cx: &mut App) -> Result<Entity<Self>, String> {
        let terminals = project.shell().terminals.clone();
        let (id, title) = project.spawn_shell(cwd)?;
        let typing = terminals.clone();
        // Runs on the shell's runtime whether or not its result is awaited.
        let _ = project.shell().spawn(async move {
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
            let _ = tokio::task::spawn_blocking(move || typing.write(id, format!("{clear}{line}\r").as_bytes())).await;
        });
        Ok(cx.new(|cx| {
            let mut panel = Self::attach(terminals, id, cx);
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
        let terminals = project.shell().terminals.clone();
        cx.new(|cx| {
            let mut panel = Self::attach(terminals, id, cx);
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
        let terminals = project.shell().terminals.clone();
        cx.new(|cx| {
            let mut panel = Self::attach(terminals, id, cx);
            panel.title = title;
            panel
        })
    }

    fn attach(terminals: Arc<Terminals>, id: TermId, cx: &mut Context<Self>) -> Self {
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
                            this.processor.advance(&mut this.term, &bytes);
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
        Self { terminals, id, term, processor: Processor::default(), size: (80, 24), title: None, focus: cx.focus_handle(), moved: false, _reader: reader }
    }

    fn write(&self, bytes: &[u8]) {
        let _ = self.terminals.write(self.id, bytes);
    }

    fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let (ctrl, alt, shift) = (k.modifiers.control, k.modifiers.alt, k.modifiers.shift);
        let app_cursor = self.term.mode().contains(TermMode::APP_CURSOR);
        let arrow = |c: char| if app_cursor { format!("\x1bO{c}") } else { format!("\x1b[{c}") };
        let named = match k.key.as_str() {
            "enter" => Some("\r".to_string()),
            "tab" => Some(if shift { "\x1b[Z" } else { "\t" }.to_string()),
            "escape" => Some("\x1b".to_string()),
            "backspace" => Some("\x7f".to_string()),
            "delete" => Some("\x1b[3~".to_string()),
            "up" => Some(arrow('A')),
            "down" => Some(arrow('B')),
            "right" => Some(arrow('C')),
            "left" => Some(arrow('D')),
            "home" => Some("\x1b[H".to_string()),
            "end" => Some("\x1b[F".to_string()),
            "pageup" => Some("\x1b[5~".to_string()),
            "pagedown" => Some("\x1b[6~".to_string()),
            _ => None,
        };
        if let Some(seq) = named {
            self.write(seq.as_bytes());
        } else if (ctrl && shift && k.key == "v") || (shift && k.key == "insert") || (k.modifiers.platform && k.key == "v") {
            if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
                self.paste(&text);
            }
        } else if ctrl && !alt && k.key.len() == 1 && k.key.as_bytes()[0].is_ascii_lowercase() {
            self.write(&[k.key.as_bytes()[0] - b'a' + 1]);
        } else if let Some(text) = k.key_char.as_ref().filter(|_| !ctrl && !k.modifiers.platform) {
            if alt {
                self.write(b"\x1b");
            }
            self.write(text.as_bytes());
        } else {
            return;
        }
        // Typing goes back to the live screen.
        self.term.scroll_display(Scroll::Bottom);
        cx.stop_propagation();
        cx.notify();
    }

    fn paste(&self, text: &str) {
        let text = clean_paste(text);
        if self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            self.write(text.replace("\r\n", "\r").replace('\n', "\r").as_bytes());
        }
    }

    fn scroll(&mut self, ev: &ScrollEvent, line_height: Pixels, cx: &mut Context<Self>) {
        let lines = ev.delta.pixel_delta(line_height).y / line_height;
        self.term.scroll_display(Scroll::Delta(lines.round() as i32));
        cx.notify();
    }

    /// Cells that fit in `bounds`, told to the emulator and to the shell when they change.
    fn fit(&mut self, bounds: Bounds<Pixels>, cell: Size2) {
        let cols = ((bounds.size.width / cell.w).floor() as usize).max(2);
        let lines = ((bounds.size.height / cell.h).floor() as usize).max(1);
        if (cols, lines) != self.size {
            self.size = (cols, lines);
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
    /// The 16 named colors (`xtermTheme.ts`: the design's colors).
    ansi: [Hsla; 16],
    cursor: Hsla,
    focused: bool,
}

/// `xtermTheme`: the named colors from the design tokens, as the Tauri terminal has them.
pub(crate) fn ansi(cx: &App) -> [Hsla; 16] {
    let (theme, t) = (cx.theme(), crate::style::tokens(cx));
    [
        t.surface_raised, theme.danger, t.syntax_string, t.syntax_function, t.syntax_type, t.syntax_keyword, t.syntax_type, theme.muted_foreground,
        t.syntax_comment, theme.danger, theme.primary, t.syntax_function, t.syntax_type, t.syntax_macro, t.syntax_type, theme.foreground,
    ]
}

#[derive(Clone, Copy)]
struct Size2 {
    w: Pixels,
    h: Pixels,
}

/// Pasted text without control characters (ESC included) except tab and line breaks: a paste must not be able to end the
/// bracketed paste early (`ESC [ 201 ~`) and make the rest run as typed commands.
fn clean_paste(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect()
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
        let (ansi, focused) = (ansi(cx), self.focus.is_focused(window));
        let theme = cx.theme();
        let font = Font { family: theme.mono_font_family.clone(), ..Font::default() };
        let (fg, bg) = (theme.foreground, theme.background);
        let size = px(FONT_SIZE);
        let line_height = px((FONT_SIZE * 1.25).ceil());
        let weak = this.downgrade();
        let look = Look { font: font.clone(), fg, bg, ansi, cursor: theme.primary, focused };
        div()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
            .on_scroll(cx.listener(move |this, ev, _, cx| this.scroll(ev, line_height, cx)))
            .size_full()
            .bg(bg)
            // `TerminalPanel.tsx`: the grid inside 8 px above and below, 14 px on the left, 8 px on the right.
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
                            weak.update(cx, |this, _| this.fit(bounds, cell)).ok();
                            cell
                        }
                    },
                    move |bounds, cell, window, cx| {
                        paint_this.update(cx, |this, cx| this.paint(bounds, cell, &look, window, cx));
                    },
                )
                .size_full(),
            )
    }
}

impl TerminalPanel {
    fn paint(&self, bounds: Bounds<Pixels>, cell: Size2, look: &Look, window: &mut Window, cx: &mut App) {
        let (font, fg, bg) = (&look.font, look.fg, look.bg);
        let _ = bg;
        let content = self.term.renderable_content();
        let offset = content.display_offset as i32;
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
        if offset == 0 && content.mode.contains(TermMode::SHOW_CURSOR) {
            let cur = content.cursor.point;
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
        gpui_kit::component::h_flex().gap_2().child(crate::ui::icon(gpui_kit::assets::IconName::Terminal, 14.).flex_shrink_0()).child(self.title.clone().unwrap_or_else(|| absinthe_core::terminal::default_shell_name()))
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
    use super::clean_paste;

    #[test]
    fn a_paste_cannot_carry_escape_sequences() {
        assert_eq!(clean_paste("ls\x1b[201~; rm -rf x\x1b[200~"), "ls[201~; rm -rf x[200~");
        assert_eq!(clean_paste("a\tb\r\nc\x07\x00d\u{9b}e"), "a\tb\r\ncde");
    }
}
