//! A read-only log (« Sortie », the debug console, « Cargo »): its text selectable like the Tauri app's `selectable`
//! `<pre>` (drag, double and triple click, Maj+clic, Ctrl+A, Ctrl+C), coloured by spans, wrapped, and following its end
//! while the view is there.
use std::ops::Range;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{TextDecoration, Textarea, TextareaState};
use gpui_kit::*;

use crate::ui::menu::{self, Entry};

pub struct LogView {
    state: Entity<TextareaState>,
    /// The text shown, to find what changed without reading the editor's text back.
    text: String,
    /// The next text is shown from its end, wherever the view was (a new run, another output).
    follow: bool,
}

impl LogView {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        Self { state: cx.new(|cx| TextareaState::new(window, cx)), text: String::new(), follow: true }
    }

    /// The next [`Self::set`] scrolls to the end.
    pub fn follow(&mut self) {
        self.follow = true;
    }

    /// Shows `text` with `colours` (byte ranges of `text`). Only what changed is laid out again (a log grows at its
    /// end and loses its start past its cap); the selection stays on its text; the view follows the end if it was there.
    pub fn set(&mut self, text: &str, colours: Vec<(Range<usize>, HighlightStyle)>, window: &mut Window, cx: &mut App) {
        // A `<pre>` shows no empty row after the last newline.
        let text = text.strip_suffix('\n').unwrap_or(text);
        let changes = edits(&self.text, text);
        let follow = std::mem::take(&mut self.follow);
        self.state.update(cx, |s, cx| {
            let at_end = s.content_height_f64() + s.scroll_y_f64() - f64::from(f32::from(s.input_bounds().size.height)) < 4.;
            if !changes.is_empty() {
                let (sel, reversed) = (s.selected_range(), s.is_selection_reversed());
                for (r, n) in &changes {
                    s.set_selected_range(r.clone(), cx);
                    s.replace(text[n.clone()].to_string(), window, cx);
                }
                let moved = |o: usize| changes.iter().fold(o, |o, (r, n)| moved(o, r, n.len()));
                s.set_selected_range_with_direction(moved(sel.start)..moved(sel.end), reversed, cx);
            }
            s.set_decorations(colours.into_iter().map(|(r, style)| TextDecoration::new(r, style)).collect(), cx);
            if follow || (at_end && !changes.is_empty()) {
                s.set_scroll_y_f64(-1e9, cx);
            }
        });
        for (r, n) in changes {
            self.text.replace_range(r, &text[n]);
        }
    }

    /// The view, with `items` (given the selected text) as its menu in place of the editor's.
    pub fn view(&self, paddings: Edges<Pixels>, items: impl Fn(String, &mut Window, &mut App) -> Vec<Entry> + 'static) -> Textarea {
        let state = self.state.clone();
        Textarea::new(&self.state)
            .appearance(false)
            .readonly(true)
            // A `<pre>`: selected, never typed in.
            .no_caret(true)
            .paddings(paddings)
            .size_full()
            .font_family("JetBrains Mono")
            .text_size(px(12.))
            .line_height(px(19.))
            .context_menu(move |empty, window, cx| {
                let selected = state.read(cx).selected_value().to_string();
                menu::show(items(selected, window, cx), window.mouse_position(), false, window, cx);
                empty
            })
    }
}

/// « Copier la sélection »: `selected` to the clipboard, disabled without a selection.
pub fn copy_selection(label: &str, selected: String) -> Entry {
    let none = selected.is_empty();
    Entry::item(label.to_string(), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(selected.clone()))).icon(IconName::Copy).disabled(none)
}

/// Offset `o` after the edit replacing `r` with `len` bytes.
fn moved(o: usize, r: &Range<usize>, len: usize) -> usize {
    if o <= r.start {
        o
    } else if o >= r.end {
        o - r.end + r.start + len
    } else {
        r.start + len
    }
}

/// The edits turning `old` into `new`, each `(range then in old, range of new)`, to apply in order: a log that lost its
/// start past its cap is an insertion at its end then a deletion at its start; anything else (growing at the end
/// included) is the one change between their common start and end.
fn edits(old: &str, new: &str) -> Vec<(Range<usize>, Range<usize>)> {
    if old == new {
        return Vec::new();
    }
    if !old.is_empty() && !new.starts_with(old) {
        let mut probe = new.len().min(64);
        while !new.is_char_boundary(probe) {
            probe -= 1;
        }
        if probe > 0 {
            if let Some(cut) = old.match_indices(&new[..probe]).map(|(i, _)| i).find(|&i| i > 0 && new.starts_with(&old[i..])) {
                let kept = old.len() - cut;
                return [(old.len()..old.len(), kept..new.len()), (0..cut, 0..0)].into_iter().filter(|(r, n)| !r.is_empty() || !n.is_empty()).collect();
            }
        }
    }
    let mut start = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let max = old.len().min(new.len()) - start;
    let mut end = old.bytes().rev().zip(new.bytes().rev()).take(max).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - end) || !new.is_char_boundary(new.len() - end) {
        end -= 1;
    }
    vec![(start..old.len() - end, start..new.len() - end)]
}

#[cfg(test)]
mod tests {
    use super::{edits, moved};

    fn apply(old: &str, new: &str) -> String {
        let mut s = old.to_string();
        for (r, n) in edits(old, new) {
            s.replace_range(r, &new[n]);
        }
        s
    }

    #[test]
    fn a_growing_log_is_one_insertion_and_a_capped_one_two_edits() {
        assert!(edits("ab", "ab").is_empty());
        assert_eq!(edits("line 1\n", "line 1\nline 2\n"), vec![(7..7, 7..14)]);
        let kept = "second line, long enough to be found again in the old text\nthird\n";
        let (old, new) = (format!("first\n{kept}"), format!("{kept}fourth"));
        assert_eq!(edits(&old, &new), vec![(old.len()..old.len(), kept.len()..new.len()), (0..6, 0..0)]);
        for (old, new) in [(old.as_str(), new.as_str()), ("", "x"), ("x", ""), ("héllo", "hèllo"), ("abc\rold", "abc\rnew"), ("aaaa", "aaab")] {
            assert_eq!(apply(old, new), new);
        }
    }

    #[test]
    fn the_selection_moves_with_its_text() {
        // `second` (6..12) stays on `second` once `first\n` is cut.
        let cut = 0..6;
        assert_eq!((moved(6, &cut, 0), moved(12, &cut, 0)), (0, 6));
        assert_eq!(moved(3, &(5..5), 4), 3);
    }
}
