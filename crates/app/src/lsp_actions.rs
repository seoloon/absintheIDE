//! A server's `WorkspaceEdit` (`applyEdit.ts`: renaming, a correction): applied to every file it names, whole or not
//! at all. The open editors take theirs as a change Ctrl+Z undoes, left unsaved; the other files are written. Plus
//! « 3 modifications dans 2 fichiers » (`editSummary.ts`).
use std::path::{Path, PathBuf};

use absinthe_i18n::{tr, trn};
use absinthe_lsp::edit::plan_workspace_edit;
use absinthe_lsp::uri::uri_to_path;
use gpui_kit::*;
use lsp_types::TextEdit;
use serde_json::Value;

use crate::ui::dialog::{self, Confirm};
use crate::workbench::Workbench;

/// The byte offset of an LSP position (UTF-16 column) in `text`, clamped to its line and to the text.
pub(crate) fn offset_at(text: &str, line: u32, character: u32) -> usize {
    let mut start = 0;
    for _ in 0..line {
        match text[start..].find('\n') {
            Some(i) => start += i + 1,
            None => return text.len(),
        }
    }
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let mut units = 0;
    for (i, c) in text[start..end].char_indices() {
        if units >= character as usize {
            return start + i;
        }
        units += c.len_utf16();
    }
    end
}

/// The edits from the last to the first: each applies on the text the server saw. Two at the same place keep their
/// order (an insertion listed first ends up first).
pub fn from_the_end(edits: &[TextEdit]) -> Vec<TextEdit> {
    let mut sorted: Vec<(usize, &TextEdit)> = edits.iter().enumerate().collect();
    sorted.sort_by(|(i, a), (j, b)| (b.range.start.line, b.range.start.character, j).cmp(&(a.range.start.line, a.range.start.character, i)));
    sorted.into_iter().map(|(_, e)| e.clone()).collect()
}

/// `text` with `edits` applied (positions on `text`; LSP edits of one list do not overlap).
pub fn apply_text_edits(text: &str, edits: &[TextEdit]) -> String {
    let mut out = text.to_string();
    for e in from_the_end(edits) {
        let (s, end) = (offset_at(&out, e.range.start.line, e.range.start.character), offset_at(&out, e.range.end.line, e.range.end.character));
        out.replace_range(s..end.max(s), &e.new_text);
    }
    out
}

/// « 3 modifications dans 2 fichiers ». File creations or renames count as files (they are refused when applied).
pub fn summary(edit: &Value) -> String {
    let mut files: Vec<String> = Vec::new();
    let mut edits = 0;
    if let Some(changes) = edit.get("documentChanges").and_then(Value::as_array) {
        for c in changes {
            let uri = c.pointer("/textDocument/uri").or_else(|| c.get("uri")).and_then(Value::as_str).unwrap_or_default().to_string();
            if !files.contains(&uri) {
                files.push(uri);
            }
            edits += c.get("edits").and_then(Value::as_array).map_or(1, Vec::len);
        }
    } else if let Some(by_uri) = edit.get("changes").and_then(Value::as_object) {
        for (uri, list) in by_uri {
            files.push(uri.clone());
            edits += list.as_array().map_or(0, Vec::len);
        }
    }
    tr!("editSummary.in", edits = trn!("count.edit_one", "count.edit_other", edits), files = trn!("count.file_one", "count.file_other", files.len()))
}

/// Applies `edit` in `wb`'s project. Refused whole (a file outside the project, a document changed since the server
/// read it, a file created or renamed): said in a dialog. A file that cannot be written is named after.
pub fn apply_workspace_edit(wb: &WeakEntity<Workbench>, edit: &Value, window: &mut Window, cx: &mut App) {
    let Some(w) = wb.upgrade() else { return };
    let project = w.read(cx).project.clone();
    let planned = plan_workspace_edit(edit, |uri| uri_to_path(uri).and_then(|p| project.doc_version(&p))).map_err(|e| e.to_string()).and_then(|plan| {
        plan.into_iter()
            .map(|(uri, list)| {
                let path = uri_to_path(&uri).ok_or_else(|| tr!("rs.app.documents.is_not_a_file", uri = uri.as_str()).to_string())?;
                if !absinthe_core::project::is_within(&project.root, &path) {
                    return Err(tr!("rs.app.documents.is_outside_the_project", a0 = path.display()).to_string());
                }
                let edits: Vec<TextEdit> = list.into_iter().filter_map(|v| serde_json::from_value(v).ok()).collect();
                Ok((path, edits))
            })
            .collect::<Result<Vec<_>, String>>()
    });
    let plan = match planned {
        Ok(p) => p,
        Err(e) => return dialog::fail(e, window, cx),
    };
    // The open editors first (the user sees them change); the others after, through their document (encoding and line
    // ends kept).
    let mut closed: Vec<(PathBuf, Vec<Vec<TextEdit>>)> = Vec::new();
    for (path, edits) in plan {
        match w.read(cx).editor_of(&path) {
            Some(e) => e.update(cx, |e, cx| e.apply_lsp_edits(&edits, window, cx)),
            None => match closed.iter_mut().find(|(p, _)| *p == path) {
                Some((_, lists)) => lists.push(edits),
                None => closed.push((path, vec![edits])),
            },
        }
    }
    if closed.is_empty() {
        return;
    }
    window
        .spawn(cx, async move |cx| {
            let mut problems = Vec::new();
            for (path, lists) in closed {
                if let Err(e) = write_closed(&project, &path, &lists).await {
                    problems.push(tr!("applyEdit.not_saved_left_open", u = format!("{} : {e}", path.display())).to_string());
                }
            }
            if !problems.is_empty() {
                cx.update(|window, cx| {
                    let c = Confirm { title: tr!("applyEdit.change_partly_applied").into(), body: Some(problems.join("\n")), confirm_label: tr!("replacePreview.close").into(), primary: true, ..Default::default() };
                    drop(dialog::confirm(c, window, cx));
                })
                .ok();
            }
        })
        .detach();
}

// shortcut: the document stays open in the core after the write (Tauri releases it); harmless, freed with the project.
async fn write_closed(project: &crate::shell::Project, path: &Path, lists: &[Vec<TextEdit>]) -> Result<(), String> {
    let snapshot = project.open_doc(path.to_path_buf()).await.ok_or("cancelled")??;
    let text = lists.iter().fold(snapshot.text.clone(), |t, edits| apply_text_edits(&t, edits));
    project.set_text(snapshot.id, &text);
    match project.save(snapshot.id).await {
        Some(Ok(true)) => Ok(()),
        Some(Ok(false)) => Err(tr!("rs.app.documents.change_refused").to_string()),
        Some(Err(e)) => Err(e),
        None => Err("cancelled".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_text_edits, offset_at};
    use lsp_types::{Position, Range, TextEdit};

    fn edit(l0: u32, c0: u32, l1: u32, c1: u32, t: &str) -> TextEdit {
        TextEdit { range: Range { start: Position::new(l0, c0), end: Position::new(l1, c1) }, new_text: t.into() }
    }

    #[test]
    fn edits_apply_on_the_text_the_server_saw() {
        assert_eq!(offset_at("aé\nb", 0, 2), 3);
        assert_eq!(offset_at("a\r\nb", 1, 0), 3);
        assert_eq!(offset_at("a\nb", 5, 0), 3);
        let text = "fn a() {\n    old();\n}\n";
        let out = apply_text_edits(text, &[edit(0, 3, 0, 4, "b"), edit(1, 4, 1, 7, "new"), edit(2, 1, 2, 1, "x"), edit(2, 1, 2, 1, "y")]);
        assert_eq!(out, "fn b() {\n    new();\n}xy\n");
        // Across lines.
        assert_eq!(apply_text_edits("a\nb\nc", &[edit(0, 1, 2, 0, "-")]), "a-c");
    }
}
