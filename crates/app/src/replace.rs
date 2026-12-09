//! « Remplacer tout » / « Remplacer dans ce fichier » (`ReplacePreview.tsx`): each match as it is now and as it will
//! be (`plan_replace`, groups `$1` expanded), a box per match and per file; « Remplacer » applies the chosen ones. Open
//! editors take theirs as a change (Ctrl+Z there), left unsaved; the other files are written.
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use absinthe_i18n::{tr, trn};
use absinthe_search::{plan_replace, FileMatches, Query, ReplaceError, TextEdit};
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Project;
use crate::style;
use crate::ui::dialog::{self, Confirm};
use crate::ui::menu::{self, Entry};
use crate::ui::{button, icon, modal, Variant};
use crate::workbench::Workbench;

/// One file's edits, on the text it was planned on.
struct FilePlan {
    path: String,
    edits: Vec<TextEdit>,
}

/// A match's key: its file, line and start.
type Key = (String, u32, u32);

/// `text` with `edits` applied (each on one line, UTF-16 columns).
pub fn apply_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    // From the end of each line: the columns before stay true.
    sorted.sort_by(|a, b| (b.line, b.start).cmp(&(a.line, a.start)));
    for e in sorted {
        let Some(line) = lines.get_mut(e.line as usize) else { continue };
        let (s, end) = (byte_at(line, e.start as usize), byte_at(line, e.end as usize));
        line.replace_range(s..end, &e.new_text);
    }
    lines.join("\n")
}

/// The byte offset of a UTF-16 position in `text` (its end when past it).
fn byte_at(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (i, c) in text.char_indices() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// The current text of each file: the open editor's, else the disk's (as a document reads it). `None`: unreadable.
fn texts(wb: &WeakEntity<Workbench>, project: &Project, paths: Vec<String>, cx: &App) -> impl std::future::Future<Output = Vec<(String, Option<String>)>> + use<> {
    let open: Vec<(String, Option<String>)> = paths.iter().map(|p| (p.clone(), wb.upgrade().and_then(|w| w.read(cx).editor_text(Path::new(p), cx)))).collect();
    let project = project.clone();
    async move {
        let mut out = Vec::new();
        for (path, text) in open {
            let text = match text {
                Some(t) => Some(t),
                None => project.read_text(PathBuf::from(&path)).await,
            };
            out.push((path, text));
        }
        out
    }
}

pub struct ReplacePreview {
    wb: WeakEntity<Workbench>,
    project: Project,
    search: WeakEntity<crate::search_panel::SearchPanel>,
    /// The matches as the search found them: their lines' texts.
    files: Vec<FileMatches>,
    query: Query,
    replacement: String,
    plan: Option<(Vec<FilePlan>, Vec<String>)>,
    off: HashSet<Key>,
    busy: bool,
    error: Option<String>,
    scroll: ScrollHandle,
}

impl ReplacePreview {
    /// What the preview shows is what gets replaced, even if the fields change behind it.
    pub fn open(wb: WeakEntity<Workbench>, project: Project, search: WeakEntity<crate::search_panel::SearchPanel>, files: Vec<FileMatches>, query: Query, replacement: String, window: &mut Window, cx: &mut App) {
        let view = cx.new(|cx| {
            let mut p = ReplacePreview { wb, project, search, files, query, replacement, plan: None, off: HashSet::new(), busy: false, error: None, scroll: ScrollHandle::new() };
            p.prepare(cx);
            p
        });
        modal::open(view.into(), 760., 8., window, cx);
    }

    /// Every match the search found, checked again on the current texts (`search_preview`).
    fn prepare(&mut self, cx: &mut Context<Self>) {
        let reading = texts(&self.wb, &self.project, self.files.iter().map(|f| f.path.clone()).collect(), cx);
        let choices: Vec<Vec<(u32, u32)>> = self.files.iter().map(|f| f.matches.iter().flat_map(|m| m.ranges.iter().map(move |r| (m.line, r.0))).collect()).collect();
        let (query, replacement) = (self.query.clone(), self.replacement.clone());
        cx.spawn(async move |this, cx| {
            let texts = reading.await;
            let mut files = Vec::new();
            let mut skipped = Vec::new();
            let mut failed = None;
            for ((path, text), selected) in texts.into_iter().zip(choices) {
                let Some(text) = text else {
                    skipped.push(path);
                    continue;
                };
                match plan_replace(&text, &query, &selected, &replacement) {
                    Ok(edits) => files.push(FilePlan { path, edits }),
                    Err(ReplaceError::Changed) => skipped.push(path),
                    Err(ReplaceError::Query(e)) => failed = Some(e.to_string()),
                }
            }
            this.update(cx, |p, cx| {
                match failed {
                    Some(e) => p.error = Some(e),
                    None => p.plan = Some((files, skipped)),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// The chosen matches of each file: (path, starts).
    fn chosen(&self) -> Vec<(String, Vec<(u32, u32)>)> {
        let Some((files, _)) = &self.plan else { return Vec::new() };
        files
            .iter()
            .map(|f| (f.path.clone(), f.edits.iter().filter(|e| !self.off.contains(&(f.path.clone(), e.line, e.start))).map(|e| (e.line, e.start)).collect::<Vec<_>>()))
            .filter(|(_, s)| !s.is_empty())
            .collect()
    }

    fn rel(&self, path: &str) -> String {
        Path::new(path).strip_prefix(&self.project.root).map_or_else(|_| path.to_string(), |r| r.to_string_lossy().replace('\\', "/"))
    }

    /// « Remplacer » (`search_replace`): the chosen matches checked again on the current texts, then applied. A file
    /// changed meanwhile is left out and named.
    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen();
        if chosen.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let reading = texts(&self.wb, &self.project, chosen.iter().map(|(p, _)| p.clone()).collect(), cx);
        let (query, replacement, project) = (self.query.clone(), self.replacement.clone(), self.project.clone());
        cx.spawn_in(window, async move |this, cx| {
            let texts = reading.await;
            let mut problems = Vec::new();
            let mut done = Vec::new();
            for ((path, text), (_, selected)) in texts.into_iter().zip(chosen) {
                let rel = this.update(cx, |p, _| p.rel(&path)).unwrap_or_default();
                let Some(text) = text else {
                    problems.push(tr!("replacePreview.changed_since_the_search_not", value = rel.as_str()).to_string());
                    continue;
                };
                match plan_replace(&text, &query, &selected, &replacement) {
                    Ok(edits) => done.push((path, apply_edits(&text, &edits))),
                    Err(_) => problems.push(tr!("replacePreview.changed_since_the_search_not", value = rel.as_str()).to_string()),
                }
            }
            // The open editors take theirs; the others are written through their document (encoding, line ends kept).
            let mut closed = Vec::new();
            let wb = this.update(cx, |p, _| p.wb.clone()).ok();
            for (path, text) in done {
                let editor = cx.update(|_, cx| wb.as_ref().and_then(|w| w.upgrade()).and_then(|w| w.read(cx).editor_of(Path::new(&path)))).ok().flatten();
                match editor {
                    Some(e) => drop(cx.update(|window, cx| e.update(cx, |e, cx| e.set_text(text, window, cx)))),
                    None => closed.push((path, text)),
                }
            }
            for (path, text) in closed {
                // shortcut: the document stays open in the core after the write (Tauri releases it); harmless, freed with the project.
                let written = match project.open_doc(PathBuf::from(&path)).await {
                    Some(Ok(snapshot)) => {
                        project.set_text(snapshot.id, &text);
                        match project.save(snapshot.id).await {
                            Some(Ok(true)) => Ok(()),
                            Some(Ok(false)) => Err(tr!("replacePreview.changed_since_the_search_not", value = path.as_str()).to_string()),
                            Some(Err(e)) => Err(tr!("replacePreview.not_saved_left_open", u = format!("{path} : {e}")).to_string()),
                            None => Err(tr!("replacePreview.not_saved_left_open", u = path.as_str()).to_string()),
                        }
                    }
                    Some(Err(e)) => Err(tr!("replacePreview.not_saved_left_open", u = format!("{path} : {e}")).to_string()),
                    None => Err(tr!("replacePreview.not_saved_left_open", u = path.as_str()).to_string()),
                };
                if let Err(e) = written {
                    problems.push(e);
                }
            }
            this.update_in(cx, |p, window, cx| {
                modal::close(window, cx);
                if let Some(s) = p.search.upgrade() {
                    s.update(cx, |s, cx| s.search_again(cx));
                }
                if !problems.is_empty() {
                    let c = Confirm { title: tr!("replacePreview.replacement_partly_applied").into(), body: Some(problems.iter().map(|p| format!("• {p}")).collect::<Vec<_>>().join("\n")), confirm_label: tr!("replacePreview.close").into(), primary: true, ..Default::default() };
                    drop(dialog::confirm(c, window, cx));
                }
            })
            .ok();
        })
        .detach();
    }

    fn flip(&mut self, keys: Vec<Key>, on: bool, cx: &mut Context<Self>) {
        for k in keys {
            if on {
                self.off.remove(&k);
            } else {
                self.off.insert(k);
            }
        }
        cx.notify();
    }

    fn row_menu(&self, path: String, line: Option<String>) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        let wb = self.wb.clone();
        move |e, window, cx| {
            let (wb, p1, p2) = (wb.clone(), path.clone(), path.clone());
            let mut items = vec![
                Entry::item(tr!("replacePreview.open"), move |window, cx| drop(wb.update(cx, |w, cx| w.open_path(PathBuf::from(&p1), window, cx)))).icon(IconName::FileText),
                Entry::item(tr!("replacePreview.copy_path"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(p2.clone()))).icon(IconName::Copy),
            ];
            if let Some(l) = line.clone() {
                items.push(Entry::item(tr!("replacePreview.copy_line"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(l.clone()))).icon(IconName::Copy));
            }
            menu::show(items, e.position, false, window, cx);
            cx.stop_propagation();
        }
    }
}

/// The preview's 13 px box: checked, empty, or partly (a bar).
fn mini_check(state: Option<bool>, cx: &App) -> Div {
    let theme = cx.theme();
    let on = state != Some(false);
    div()
        .flex()
        .flex_none()
        .size(px(13.))
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .border_1()
        .map(|s| if on { s.border_color(theme.primary).bg(theme.primary) } else { s.border_color(theme.muted_foreground) })
        .map(|s| match state {
            Some(true) => s.child(svg().path("icons-3/check.svg").size(px(10.)).text_color(theme.background)),
            None => s.child(div().w(px(7.)).h(px(2.)).rounded(px(1.)).bg(theme.background)),
            Some(false) => s,
        })
}

impl Render for ReplacePreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = style::tokens(cx);
        let (muted, hover) = (theme.muted_foreground, theme.list_hover);
        let title = if self.files.len() > 1 { tr!("replacePreview.files", count = self.files.len()).to_string() } else { self.files.first().map(|f| self.rel(&f.path)).unwrap_or_default() };
        let mono = |text: String| div().font_family("JetBrains Mono").text_color(theme.foreground).child(text);
        let quoted = |text: String| h_flex().child(tr!("quote.open")).child(mono(text)).child(tr!("quote.close"));
        let lines: std::collections::HashMap<(String, u32), String> = self.files.iter().flat_map(|f| f.matches.iter().map(move |m| ((f.path.clone(), m.line), m.text.clone()))).collect();
        let mut body: Vec<AnyElement> = Vec::new();
        match &self.plan {
            None if self.error.is_none() => body.push(
                h_flex()
                    .gap_2()
                    .px_2()
                    .py_1()
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(icon(IconName::LoaderCircle, 14.).with_animation("replace-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d)))))
                    .child(tr!("replacePreview.preparing_the_preview"))
                    .into_any_element(),
            ),
            None => {}
            Some((files, skipped)) => {
                for p in skipped {
                    body.push(div().px_2().py_1().text_size(px(12.)).text_color(t.accent_2).child(format!("{} {}", tr!("replacePreview.changed_since_the_search_left"), self.rel(p))).into_any_element());
                }
                for (fi, f) in files.iter().enumerate() {
                    let keys: Vec<Key> = f.edits.iter().map(|e| (f.path.clone(), e.line, e.start)).collect();
                    let on = keys.iter().filter(|k| !self.off.contains(*k)).count();
                    let state = if on == keys.len() { Some(true) } else if on == 0 { Some(false) } else { None };
                    let all = keys.clone();
                    body.push(
                        h_flex()
                            .id(("replace-file", fi))
                            .h(px(26.))
                            .gap_2()
                            .px_2()
                            .rounded(px(6.))
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .hover(move |s| s.bg(hover))
                            .on_mouse_down(MouseButton::Right, self.row_menu(f.path.clone(), None))
                            .on_click(cx.listener(move |p, _, _, cx| p.flip(all.clone(), on != keys.len(), cx)))
                            .child(mini_check(state, cx))
                            .child(div().min_w_0().truncate().child(self.rel(&f.path)))
                            .child(
                                h_flex()
                                    .h_4()
                                    .flex_shrink_0()
                                    .items_center()
                                    .rounded_full()
                                    .border_1()
                                    .border_color(theme.border)
                                    .px(px(6.))
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(muted)
                                    .child(format!("{on}/{}", f.edits.len())),
                            )
                            .into_any_element(),
                    );
                    for (ei, e) in f.edits.iter().enumerate() {
                        let text = lines.get(&(f.path.clone(), e.line)).cloned().unwrap_or_default();
                        let k: Key = (f.path.clone(), e.line, e.start);
                        let checked = !self.off.contains(&k);
                        let from = byte_at(&text, crate::search_panel::snippet_start(&text, e.start as usize));
                        let (s, end) = (byte_at(&text, e.start as usize), byte_at(&text, e.end as usize));
                        let lead = if from > 0 { format!("…{}", &text[from..s]) } else { text[..s].to_string() };
                        body.push(
                            h_flex()
                                .id(("replace-edit", fi * 100_000 + ei))
                                .h(px(26.))
                                .gap_2()
                                .pl_6()
                                .pr_2()
                                .rounded(px(6.))
                                .whitespace_nowrap()
                                .font_family("JetBrains Mono")
                                .text_size(px(12.))
                                .hover(move |s| s.bg(hover))
                                .on_mouse_down(MouseButton::Right, self.row_menu(f.path.clone(), Some(text.clone())))
                                .on_click(cx.listener(move |p, _, _, cx| p.flip(vec![k.clone()], !checked, cx)))
                                .child(mini_check(Some(checked), cx))
                                .child(div().w_8().flex_shrink_0().text_right().text_size(px(11.)).text_color(muted).child((e.line + 1).to_string()))
                                .child(
                                    h_flex()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .child(div().flex_shrink_0().child(lead))
                                        .child(div().flex_shrink_0().rounded(px(3.)).bg(t.danger_muted).text_color(theme.danger).line_through().child(text[s..end].to_string()))
                                        .child(div().flex_shrink_0().rounded(px(3.)).bg(t.accent_muted).text_color(theme.primary).child(e.new_text.clone()))
                                        .child(div().truncate().child(text[end..].to_string())),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }
        }
        let chosen = self.chosen();
        let count: usize = chosen.iter().map(|(_, s)| s.len()).sum();
        let label = format!(
            "{} {}{}",
            tr!("replacePreview.replace"),
            trn!("count.occurrence_one", "count.occurrence_other", count),
            if chosen.len() > 1 { tr!("replacePreview.in_files", length = chosen.len()).to_string() } else { String::new() }
        );
        let ready = !self.busy && count > 0;
        v_flex()
            .max_h(window.viewport_size().height * 0.8)
            .w_full()
            .gap_3()
            .p_2()
            .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(format!("{} {title}", tr!("replacePreview.replace_in"))))
            .child(
                h_flex()
                    .flex_wrap()
                    .text_size(px(12.5))
                    .text_color(muted)
                    .child(quoted(self.query.pattern.clone()))
                    .child(format!(" {} ", tr!("replacePreview.by")))
                    .map(|s| if self.replacement.is_empty() { s.child(tr!("replacePreview.nothing")) } else { s.child(quoted(self.replacement.clone())) })
                    .child(tr!("replacePreview.closed_files_are_saved_open")),
            )
            .child(v_flex().id("replace-list").min_h_0().flex_1().overflow_y_scroll().track_scroll(&self.scroll).rounded(px(8.)).border_1().border_color(theme.border).bg(theme.background).p(px(6.)).children(body))
            .children(self.error.clone().map(|e| div().text_size(px(12.)).text_color(theme.danger).child(e)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(button("replace-cancel", tr!("replacePreview.cancel"), Variant::Secondary, false, cx).when(!self.busy, |b| b.on_click(|_, window, cx| modal::close(window, cx))))
                    .child(
                        button("replace-go", label, Variant::Primary, false, cx)
                            .when(self.busy, |b| b.child(icon(IconName::LoaderCircle, 14.).with_animation("replace-go-spin", Animation::new(std::time::Duration::from_secs(1)).repeat(), |i, d| i.transform(Transformation::rotate(percentage(d))))).flex_row_reverse())
                            .when(!ready, |b| b.opacity(0.5))
                            .when(ready, |b| b.on_click(cx.listener(|p, _, window, cx| p.apply(window, cx)))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    // Not `super::*`: it brings GPUI's own `test` attribute.
    use super::{apply_edits, TextEdit};

    #[test]
    fn edits_apply_from_the_end_of_each_line() {
        let e = |line, start, end, t: &str| TextEdit { line, start, end, new_text: t.into() };
        assert_eq!(apply_edits("foo foo\nbar", &[e(0, 0, 3, "x"), e(0, 4, 7, "yy"), e(1, 0, 3, "")]), "x yy\n");
        // UTF-16 columns: « é » is one unit, « 😀 » two.
        assert_eq!(apply_edits("é😀a", &[e(0, 3, 4, "b")]), "é😀b");
    }
}
