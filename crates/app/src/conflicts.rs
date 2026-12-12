//! Merge conflicts in a file: its markers found, its sides tinted, and above each conflict the row of « Garder la nôtre /
//! la leur / les deux ».
use std::cell::RefCell;
use std::ops::Range;

use absinthe_i18n::tr;
use gpui_kit::base::input::{LineDecoration, LineDecorationProvider, Spacer, SpacerProvider};
use gpui_kit::component::input::EditorState;
use gpui_kit::component::{h_flex, ActiveTheme as _};
use gpui_kit::*;

/// Past this size a file is not scanned.
const MAX_SCAN: usize = 5 * 1024 * 1024;

/// A marker's line: its number (0-based) and its bytes, its line break included.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Mark {
    line: usize,
    from: usize,
    to: usize,
}

/// `<<<<<<<`, `|||||||` (diff3's base, maybe absent), `=======`, `>>>>>>>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conflict {
    open: Mark,
    base: Option<Mark>,
    sep: Mark,
    close: Mark,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keep {
    Ours,
    Theirs,
    Both,
}

impl Conflict {
    /// Where it starts in the text: what names it.
    fn from(&self) -> usize {
        self.open.from
    }

    /// The whole conflict's bytes, and the text that replaces them.
    pub fn resolved(&self, text: &str, keep: Keep) -> (Range<usize>, String) {
        let ours = &text[self.open.to..self.base.unwrap_or(self.sep).from];
        let theirs = &text[self.sep.to..self.close.from];
        let kept = match keep {
            Keep::Ours => ours.to_string(),
            Keep::Theirs => theirs.to_string(),
            Keep::Both => format!("{ours}{theirs}"),
        };
        (self.open.from..self.close.to, kept)
    }
}

/// The length of the run of `ch` a marker line starts with: 7 at least, then a space and a label, or nothing.
fn marker(line: &str, ch: char) -> Option<usize> {
    let rest = line.trim_start_matches(ch);
    let n = line.len() - rest.len();
    (n >= 7 && (rest.is_empty() || rest.starts_with(' '))).then_some(n)
}

/// Every complete conflict of `text`, nested ones included (git lengthens the markers of a conflict inside another), in
/// the text's order. An unclosed or stray marker is not a conflict.
pub fn find(text: &str) -> Vec<Conflict> {
    if text.len() > MAX_SCAN || !text.contains("<<<<<<<") {
        return Vec::new();
    }
    let (mut found, mut at) = (Vec::new(), 0);
    let mut open: Vec<(usize, Mark, Option<Mark>, Option<Mark>)> = Vec::new();
    for (line, piece) in text.split_inclusive('\n').enumerate() {
        let here = Mark { line, from: at, to: at + piece.len() };
        at = here.to;
        let body = piece.trim_end_matches(['\n', '\r']);
        if let Some(size) = marker(body, '<') {
            open.push((size, here, None, None));
            continue;
        }
        let Some((size, start, base, sep)) = open.last_mut() else { continue };
        if marker(body, '|') == Some(*size) && sep.is_none() && base.is_none() {
            *base = Some(here);
        } else if sep.is_none() && body.trim_end().len() == *size && marker(body.trim_end(), '=').is_some() {
            *sep = Some(here);
        } else if let Some(sep) = sep.filter(|_| marker(body, '>') == Some(*size)) {
            found.push(Conflict { open: *start, base: *base, sep, close: here });
            open.pop();
        }
    }
    found.sort_by_key(Conflict::from);
    found
}

/// An editor's conflicts, as last read: the tinted lines and the blank row each conflict has above it.
#[derive(Default)]
pub struct Conflicts(RefCell<Vec<Conflict>>);

impl Conflicts {
    pub fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    /// Reads `text` again: whether the conflicts changed.
    pub fn read(&self, text: &str) -> bool {
        let now = find(text);
        let changed = *self.0.borrow() != now;
        *self.0.borrow_mut() = now;
        changed
    }
}

impl LineDecorationProvider for Conflicts {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let (theme, theirs) = (cx.theme(), crate::style::tokens(cx).syntax_type.opacity(0.12));
        let (marks, ours, base) = (theme.foreground.opacity(0.06), theme.primary.opacity(0.1), theme.foreground.opacity(0.03));
        // A nested conflict comes after the one it is in: its lines keep its own tints.
        let mut tints = std::collections::BTreeMap::new();
        for c in self.0.borrow().iter().filter(|c| c.open.line < rows.end && c.close.line >= rows.start) {
            for line in c.open.line.max(rows.start)..(c.close.line + 1).min(rows.end) {
                let is = |m: &Mark| m.line == line;
                let tint = if is(&c.open) || is(&c.sep) || is(&c.close) || c.base.as_ref().is_some_and(is) {
                    marks
                } else if line > c.sep.line {
                    theirs
                } else if c.base.is_some_and(|b| line > b.line) {
                    base
                } else {
                    ours
                };
                tints.insert(line, tint);
            }
        }
        tints.into_iter().map(|(line, tint)| LineDecoration::new(line).with_background(tint)).collect()
    }
}

impl SpacerProvider for Conflicts {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.0.borrow().iter().filter(|c| lines.contains(&c.open.line)).map(|c| Spacer::above(c.open.line, 1)).collect()
    }
}

/// The buttons of each conflict shown, in the blank row above it, laid over `state`'s editor (the next child after it: the
/// rows are placed by then). `keep` is given where the conflict starts.
pub fn actions<F: Fn(usize, Keep, &mut Window, &mut App) + Clone + 'static>(conflicts: &Conflicts, state: &Entity<EditorState>, keep: F) -> impl IntoElement + use<F> {
    let (list, state) = (conflicts.0.borrow().clone(), state.clone());
    canvas(
        move |_, window, cx| {
            let mut bars = Vec::new();
            for c in list {
                let s = state.read(cx);
                let (Some(row), Some(left)) = (s.row_bounds(c.open.line), s.text_origin_offset()) else { continue };
                let at = point(row.left() + left, row.top() - px(21.));
                let mut bar = bar(&c, keep.clone(), cx).into_any_element();
                bar.prepaint_as_root(at, AvailableSpace::min_size(), window, cx);
                bars.push(bar);
            }
            bars
        },
        |_, bars, window, cx| {
            for mut bar in bars {
                bar.paint(window, cx);
            }
        },
    )
    .absolute()
    .size_full()
}

fn bar<F: Fn(usize, Keep, &mut Window, &mut App) + Clone + 'static>(c: &Conflict, keep: F, cx: &App) -> impl IntoElement + use<F> {
    let theme = cx.theme();
    let (hover, fg, from) = (theme.list_hover, theme.foreground, c.from());
    let choices = [(Keep::Ours, tr!("conflicts.keep_ours")), (Keep::Theirs, tr!("conflicts.keep_theirs")), (Keep::Both, tr!("conflicts.keep_both"))];
    // The editor under the row gets no click (the wheel still scrolls it).
    h_flex().h(px(21.)).gap_1().items_center().block_mouse_except_scroll().font_family(theme.font_family.clone()).text_size(px(11.5)).line_height(px(17.)).text_color(theme.muted_foreground).children(choices.into_iter().map(|(which, label)| {
        let keep = keep.clone();
        div()
            .id(SharedString::from(format!("conflict-{from}-{which:?}")))
            .rounded(px(6.))
            .px(px(6.))
            .whitespace_nowrap()
            .hover(move |s| s.bg(hover).text_color(fg))
            .child(label)
            .on_click(move |_, window, cx| keep(from, which, window, cx))
    }))
}

/// The change that resolves the conflict starting at byte `from` of `text`, if it is still there.
pub fn resolution(text: &str, from: usize, keep: Keep) -> Option<(Range<usize>, String)> {
    find(text).iter().find(|c| c.from() == from).map(|c| c.resolved(text, keep))
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{find, resolution, Keep};

    #[test]
    fn diff3_nested_and_stray_markers_are_read_and_resolved() {
        let text = "before\n<<<<<<< HEAD\nours\n||||||| base\nbase\n=======\ntheirs\n>>>>>>> feature\nmiddle\n======= not a marker\n=======\n<<<<<<< HEAD\n<<<<<<<< Temporary merge branch 1\ninner ours\n========\ninner theirs\n>>>>>>>> Temporary merge branch 2\n=======\nouter theirs\n>>>>>>> other\n<<<<<<< unclosed\nafter";
        let found = find(text);
        assert_eq!(found.iter().map(|c| (c.open.line, c.sep.line, c.close.line)).collect::<Vec<_>>(), [(1, 5, 7), (11, 17, 19), (12, 14, 16)]);
        let apply = |i: usize, keep| {
            let (range, kept) = resolution(text, found[i].from(), keep).unwrap();
            format!("{}{kept}{}", &text[..range.start], &text[range.end..])
        };
        assert!(apply(0, Keep::Ours).starts_with("before\nours\nmiddle"));
        assert!(apply(0, Keep::Theirs).starts_with("before\ntheirs\nmiddle"));
        assert!(apply(0, Keep::Both).starts_with("before\nours\ntheirs\nmiddle"));
        assert!(apply(1, Keep::Theirs).contains("=======\nouter theirs\n<<<<<<< unclosed"));
        assert!(apply(2, Keep::Ours).contains("<<<<<<< HEAD\ninner ours\n=======\nouter theirs"));
        // Windows line ends; a conflict that is gone.
        let crlf = "<<<<<<< a\r\nx\r\n=======\r\ny\r\n>>>>>>> b\r\nz";
        assert_eq!(resolution(crlf, 0, Keep::Theirs), Some((0..crlf.len() - 1, "y\r\n".into())));
        assert_eq!(resolution("x\ny\n", 0, Keep::Ours), None);
    }
}
