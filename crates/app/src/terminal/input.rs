//! What the keys, the mouse, the clipboard and the system's composed text (dead keys, AltGr, input methods) do in a
//! terminal.
use std::ops::Range;

use absinthe_i18n::tr;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point as Cell, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use gpui_kit::assets::IconName;
use gpui_kit::*;

use super::TerminalPanel;
use crate::ui::menu::{self, Entry};

impl TerminalPanel {
    pub(super) fn key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if !(m.control || m.alt || m.shift || m.platform) && self.menu_key(key, cx) {
            return cx.stop_propagation();
        }
        let clip = clipboard_key(key, m, crate::keymap::MAC, self.selected().is_some());
        match key {
            _ if clip == Some(Clip::Paste) => self.paste_clipboard(cx),
            _ if clip == Some(Clip::Copy) => {
                self.copy(cx);
                if key == "c" && !m.shift && !m.platform {
                    // Ctrl+C again interrupts.
                    self.term.selection = None;
                    cx.notify();
                }
            }
            "a" if m.platform => self.select_all(cx),
            "k" if m.platform => self.clear(cx),
            "pageup" if m.shift => self.scroll_by(Scroll::PageUp, cx),
            "pagedown" if m.shift => self.scroll_by(Scroll::PageDown, cx),
            _ => {
                if let Some(bytes) = key_bytes(key, m, self.term.mode().contains(TermMode::APP_CURSOR)) {
                    self.send(&bytes, cx);
                } else if let Some(text) = ev.keystroke.key_char.as_ref().filter(|_| m.alt && !crate::keymap::MAC && !ev.prefer_character_input) {
                    // Alt is the shell's ESC; Option makes characters on macOS (`|`, `{`…).
                    self.send(&format!("\x1b{text}"), cx);
                } else {
                    // Text comes composed by the system (dead keys, AltGr), through `replace_text_in_range`.
                    return;
                }
            }
        }
        cx.stop_propagation();
    }

    /// What the user typed (or pasted) goes to the shell, and the suggestions follow it.
    pub(super) fn send(&mut self, data: &str, cx: &mut Context<Self>) {
        self.follow_typing(data, cx);
        self.write(data.as_bytes());
        // Typing goes back to the live screen.
        self.term.scroll_display(Scroll::Bottom);
        self.term.selection = None;
        cx.notify();
    }

    pub(super) fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else { return };
        let text = clean_paste(&text);
        if self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            self.send(&format!("\x1b[200~{text}\x1b[201~"), cx);
        } else {
            self.send(&text.replace("\r\n", "\r").replace('\n', "\r"), cx);
        }
    }

    fn selected(&self) -> Option<String> {
        self.term.selection_to_string().filter(|t| !t.is_empty())
    }

    pub(super) fn copy(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let mut all = Selection::new(SelectionType::Simple, Cell::new(self.term.topmost_line(), Column(0)), Side::Left);
        all.update(Cell::new(self.term.bottommost_line(), self.term.last_column()), Side::Right);
        self.term.selection = Some(all);
        cx.notify();
    }

    /// « Effacer »: the scrollback, and the screen when the shell waits for input (it draws its prompt again at the top).
    fn clear(&mut self, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.term.selection = None;
        if self.waits_for_input() {
            self.processor.advance(&mut self.term, b"\x1b[H\x1b[2J\x1b[3J");
            self.write(b"\x0c");
        } else {
            self.processor.advance(&mut self.term, b"\x1b[3J");
        }
        cx.notify();
    }

    fn scroll_by(&mut self, by: Scroll, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.term.scroll_display(by);
        cx.notify();
    }

    /// The cell under the mouse, and which half of it.
    fn cell_at(&self, at: Point<Pixels>) -> (Cell, Side) {
        let x = ((at.x - self.grid.origin.x) / self.cell.w).max(0.);
        let y = ((at.y - self.grid.origin.y) / self.cell.h).max(0.);
        let (col, row) = ((x as usize).min(self.size.0 - 1), (y as usize).min(self.size.1 - 1));
        let side = if x - col as f32 >= 0.5 { Side::Right } else { Side::Left };
        (Cell::new(Line(row as i32 - self.term.grid().display_offset() as i32), Column(col)), side)
    }

    /// Tells the program that reads the mouse (`vim`, `htop`) of `button` (xterm's code) at `at`. Whether one does: Maj
    /// keeps the mouse for the selection.
    fn report(&self, button: u8, pressed: bool, at: Point<Pixels>, shift: bool) -> bool {
        let mode = self.term.mode();
        if shift || !mode.intersects(TermMode::MOUSE_MODE) {
            return false;
        }
        let cell = self.cell_at(at).0;
        let row = (cell.line.0 + self.term.grid().display_offset() as i32) as usize + 1;
        if let Some(bytes) = mouse_bytes(button, pressed, cell.column.0 + 1, row, mode.contains(TermMode::SGR_MOUSE)) {
            self.write(&bytes);
        }
        true
    }

    pub(super) fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.close_menu(cx);
        let button = if ev.button == MouseButton::Middle { 1 } else { 0 };
        if self.report(button, true, ev.position, ev.modifiers.shift) {
            self.reported = Some(button);
        } else if ev.button == MouseButton::Left {
            let (cell, side) = self.cell_at(ev.position);
            let kind = match ev.click_count {
                2 => SelectionType::Semantic,
                n if n > 2 => SelectionType::Lines,
                _ if ev.modifiers.alt => SelectionType::Block,
                _ => SelectionType::Simple,
            };
            match &mut self.term.selection {
                Some(selection) if ev.modifiers.shift => selection.update(cell, side),
                selection => *selection = Some(Selection::new(kind, cell, side)),
            }
            self.selecting = true;
        }
        cx.notify();
    }

    pub(super) fn mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(button) = self.reported {
            if self.term.mode().intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) {
                self.report(32 + button, true, ev.position, false);
            }
        } else if self.selecting && ev.pressed_button == Some(MouseButton::Left) {
            // Above or below the grid: the text comes to the mouse.
            if ev.position.y < self.grid.top() {
                self.term.scroll_display(Scroll::Delta(1));
            } else if ev.position.y > self.grid.bottom() {
                self.term.scroll_display(Scroll::Delta(-1));
            }
            let (cell, side) = self.cell_at(ev.position);
            if let Some(selection) = &mut self.term.selection {
                selection.update(cell, side);
            }
            cx.notify();
        }
    }

    pub(super) fn mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
        if let Some(button) = self.reported.take() {
            self.report(button, false, ev.position, false);
        }
    }

    pub(super) fn scroll(&mut self, ev: &ScrollEvent, line_height: Pixels, cx: &mut Context<Self>) {
        let lines = (ev.delta.pixel_delta(line_height).y / line_height).round() as i32;
        if lines == 0 {
            return;
        }
        let (up, count) = (lines > 0, lines.unsigned_abs() as usize);
        let mode = *self.term.mode();
        if !ev.modifiers.shift && mode.intersects(TermMode::MOUSE_MODE) {
            for _ in 0..count {
                self.report(if up { 64 } else { 65 }, true, ev.position, false);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // `less`, `man`: no scrollback of their own, the wheel is their arrows.
            let arrow = key_bytes(if up { "up" } else { "down" }, Modifiers::default(), mode.contains(TermMode::APP_CURSOR)).unwrap_or_default();
            self.write(arrow.repeat(count).as_bytes());
        } else {
            self.scroll_by(Scroll::Delta(lines), cx);
        }
    }

    /// The right click.
    pub(super) fn context_menu(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let enabled = self.suggests();
        let me = cx.weak_entity();
        let run = |f: fn(&mut Self, &mut Context<Self>)| {
            let me = me.clone();
            move |_: &mut Window, cx: &mut App| drop(me.update(cx, f))
        };
        let shell = self.project.shell().clone();
        let toggle = move |_: &mut Window, cx: &mut App| crate::settings::update(&shell, |s| s.terminal_suggestions = !enabled, cx);
        let items = vec![
            Entry::item(tr!("terminalPanel.copy"), run(Self::copy)).icon(IconName::Copy).disabled(self.selected().is_none()),
            Entry::item(tr!("terminalPanel.paste"), run(Self::paste_clipboard)).icon(IconName::ClipboardPaste),
            Entry::item(tr!("terminalPanel.select_all"), run(Self::select_all)).svg("brand/text-select.svg"),
            Entry::item(tr!("terminalPanel.clear"), run(Self::clear)).icon(IconName::Eraser),
            Entry::Separator,
            Entry::check("Suggestions", enabled, toggle),
            Entry::item(tr!("terminalPanel.show_suggestions"), run(Self::show_suggestions))
                .icon(IconName::SquareTerminal)
                .shortcut(crate::keymap::label("terminalSuggest"))
                .disabled(!enabled || !self.waits_for_input()),
            Entry::Separator,
            Entry::item(tr!("terminalPanel.new_terminal"), |window, cx| window.dispatch_action(Box::new(crate::workbench::NewTerminal), cx))
                .icon(IconName::SquareTerminal)
                .shortcut(crate::keymap::label("newTerminal")),
            Entry::item(tr!("terminalPanel.close"), |window, cx| window.dispatch_action(Box::new(crate::workbench::CloseTab), cx)).icon(IconName::X),
        ];
        menu::show(items, ev.position, false, window, cx);
    }
}

impl EntityInputHandler for TerminalPanel {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        (!self.composing.is_empty()).then(|| 0..self.composing.encode_utf16().count())
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        cx.notify();
    }

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.composing.clear();
        if !text.is_empty() {
            self.send(&text.replace('\n', "\r"), cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        self.composing = text.to_string();
        cx.notify();
    }

    fn bounds_for_range(&mut self, _: Range<usize>, grid: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let cur = self.term.grid().cursor.point;
        Some(Bounds::new(grid.origin + point(self.cell.w * cur.column.0 as f32, self.cell.h * cur.line.0 as f32), size(self.cell.w, self.cell.h)))
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

#[derive(Debug, PartialEq)]
enum Clip {
    Copy,
    Paste,
}

/// The system's clipboard keys. On macOS they are Cmd's and Ctrl stays the shell's; elsewhere Ctrl+C copies only a
/// selection (else it interrupts). AltGr is Ctrl+Alt: not a shortcut.
fn clipboard_key(key: &str, m: Modifiers, mac: bool, selected: bool) -> Option<Clip> {
    let ctrl = !mac && m.control && !m.alt;
    let chord = m.platform || (m.control && m.shift);
    match key {
        "v" if chord || ctrl => Some(Clip::Paste),
        "c" if chord || (ctrl && selected) => Some(Clip::Copy),
        "insert" if m.shift => Some(Clip::Paste),
        "insert" if m.control => Some(Clip::Copy),
        _ => None,
    }
}

/// Pasted text without control characters (ESC included) except tab and line breaks: a paste must not be able to end the
/// bracketed paste early (`ESC [ 201 ~`) and make the rest run as typed commands.
fn clean_paste(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n' | '\r')).collect()
}

/// What xterm sends for a key that is not text; `None` when it is (or nothing).
fn key_bytes(key: &str, m: Modifiers, app_cursor: bool) -> Option<String> {
    // xterm's modifier parameter: 1, plus 1 for Maj, 2 for Alt, 4 for Ctrl.
    let with = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let letter = |c: char| match with {
        1 if app_cursor => format!("\x1bO{c}"),
        1 => format!("\x1b[{c}"),
        _ => format!("\x1b[1;{with}{c}"),
    };
    let number = |n: u8| if with == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{with}~") };
    Some(match key {
        // Maj+Entrée too: a new line in Claude Code and zsh.
        "enter" if m.alt || m.shift => "\x1b\r".into(),
        "enter" => "\r".into(),
        "tab" if m.shift => "\x1b[Z".into(),
        "tab" => "\t".into(),
        "escape" => "\x1b".into(),
        "backspace" if m.control => "\x08".into(),
        "backspace" if m.alt => "\x1b\x7f".into(),
        "backspace" => "\x7f".into(),
        "up" => letter('A'),
        "down" => letter('B'),
        "right" => letter('C'),
        "left" => letter('D'),
        "home" => letter('H'),
        "end" => letter('F'),
        "insert" => number(2),
        "delete" => number(3),
        "pageup" => number(5),
        "pagedown" => number(6),
        "space" if m.control => "\0".into(),
        _ if m.control && !m.alt && key.len() == 1 && key.as_bytes()[0].is_ascii_lowercase() => char::from(key.as_bytes()[0] - b'a' + 1).into(),
        _ => match key.strip_prefix('f')?.parse::<u8>().ok()? {
            n @ 1..=4 if with == 1 => format!("\x1bO{}", char::from(b'O' + n)),
            n @ 1..=4 => letter(char::from(b'O' + n)),
            n @ 5..=12 => number([15, 17, 18, 19, 20, 21, 23, 24][usize::from(n) - 5]),
            _ => return None,
        },
    })
}

/// xterm's report of mouse `button` at a cell (from 1): SGR, else the old form, which cannot say a cell past 223.
fn mouse_bytes(button: u8, pressed: bool, col: usize, row: usize, sgr: bool) -> Option<Vec<u8>> {
    if sgr {
        return Some(format!("\x1b[<{button};{col};{row}{}", if pressed { 'M' } else { 'm' }).into_bytes());
    }
    let at = |n: usize| u8::try_from(n + 32).ok();
    Some(vec![0x1b, b'[', b'M', 32 + if pressed { button } else { 3 }, at(col)?, at(row)?])
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute, which shadows the standard one.
    use super::{clean_paste, clipboard_key, key_bytes, mouse_bytes, Clip, Modifiers};

    #[test]
    fn a_paste_cannot_carry_escape_sequences() {
        assert_eq!(clean_paste("ls\x1b[201~; rm -rf x\x1b[200~"), "ls[201~; rm -rf x[200~");
        assert_eq!(clean_paste("a\tb\r\nc\x07\x00d\u{9b}e"), "a\tb\r\ncde");
    }

    #[test]
    fn ctrl_c_copies_a_selection_and_else_interrupts() {
        let ctrl = Modifiers { control: true, ..Default::default() };
        let cmd = Modifiers { platform: true, ..Default::default() };
        let altgr = Modifiers { alt: true, ..ctrl };
        assert_eq!(clipboard_key("c", ctrl, false, true), Some(Clip::Copy));
        assert_eq!(clipboard_key("c", ctrl, false, false), None);
        assert_eq!(clipboard_key("v", ctrl, false, false), Some(Clip::Paste));
        assert_eq!((clipboard_key("c", ctrl, true, true), clipboard_key("v", ctrl, true, true)), (None, None));
        assert_eq!((clipboard_key("c", cmd, true, false), clipboard_key("v", cmd, true, false)), (Some(Clip::Copy), Some(Clip::Paste)));
        assert_eq!(clipboard_key("v", altgr, false, false), None);
    }

    #[test]
    fn keys_and_the_mouse_are_said_as_xterm_does() {
        let (none, ctrl) = (Modifiers::default(), Modifiers { control: true, ..Default::default() });
        let key = |k, m, app| key_bytes(k, m, app).unwrap_or_default();
        assert_eq!([key("up", none, false), key("up", none, true)], ["\x1b[A", "\x1bOA"]);
        assert_eq!([key("left", ctrl, true), key("delete", ctrl, false)], ["\x1b[1;5D", "\x1b[3;5~"]);
        assert_eq!([key("c", ctrl, false), key("f4", none, false), key("f5", none, false)], ["\x03", "\x1bOS", "\x1b[15~"]);
        assert_eq!((key_bytes("é", ctrl, false), key_bytes("f", none, false), key_bytes("a", none, false)), (None, None, None));
        let shift = Modifiers { shift: true, ..Default::default() };
        assert_eq!([key("enter", none, false), key("enter", shift, false)], ["\r", "\x1b\r"]);
        assert_eq!(mouse_bytes(0, false, 3, 4, true).unwrap(), b"\x1b[<0;3;4m");
        assert_eq!(mouse_bytes(0, true, 3, 4, false).unwrap(), b"\x1b[M\x20\x23\x24");
        assert_eq!(mouse_bytes(0, true, 300, 4, false), None);
    }
}
