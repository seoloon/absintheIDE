//! Several notes in a panel. The IDE keeps each input's text as it is typed, so every note has its own input and the
//! plugin only stores which notes exist and which one is shown.

wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use absinthe::plugin::host;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const KEY: &str = "book";
const TITLE: usize = 40;

#[derive(Serialize, Deserialize, Debug)]
struct Book {
    /// Newest first; never empty.
    notes: Vec<u32>,
    current: u32,
    /// Ids are never reused: the IDE still holds the text kept under an old one.
    next: u32,
}

impl Default for Book {
    fn default() -> Self {
        Book { notes: vec![0], current: 0, next: 1 }
    }
}

/// The note's input. Note 0 is the single field of version 1.0: its text carries over.
fn input(note: u32) -> String {
    if note == 0 { "text".into() } else { format!("note{note}") }
}

fn text<'a>(event: &'a Value, note: u32) -> &'a str {
    event["values"][input(note)].as_str().unwrap_or_default()
}

fn title(text: &str) -> String {
    let line = text.lines().map(|l| l.trim().trim_start_matches('#').trim()).find(|l| !l.is_empty()).unwrap_or("Empty note");
    match line.char_indices().nth(TITLE) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.into(),
    }
}

impl Book {
    fn add(&mut self) {
        self.current = self.next;
        self.notes.insert(0, self.next);
        self.next += 1;
    }

    fn delete(&mut self, note: u32) {
        let Some(at) = self.notes.iter().position(|n| *n == note) else { return };
        self.notes.remove(at);
        if self.notes.is_empty() {
            self.add();
        } else if self.current == note {
            self.current = self.notes[at.min(self.notes.len() - 1)];
        }
    }

    /// Applies the event; `false` when the panel stays as it is. `confirm` is asked before text is thrown away.
    fn handle(&mut self, event: &Value, confirm: impl FnOnce(&str) -> bool) -> bool {
        let item = || event["item"].as_str().and_then(|i| i.parse().ok()).filter(|n| self.notes.contains(n));
        let doomed = match (event["event"].as_str(), event["id"].as_str()) {
            (Some("open"), _) => return true,
            (Some("click"), Some("new")) => {
                // An empty note is already a new one.
                if !text(event, self.current).trim().is_empty() {
                    self.add();
                }
                return true;
            }
            (Some("select"), _) => match item() {
                Some(note) => {
                    self.current = note;
                    return true;
                }
                None => return false,
            },
            (Some("click"), Some("delete")) => self.current,
            (Some("menu"), _) => match item() {
                Some(note) => note,
                None => return false,
            },
            _ => return false,
        };
        let text = text(event, doomed);
        if text.trim().is_empty() || confirm(&title(text)) {
            self.delete(doomed);
        }
        true
    }

    fn view(&self, event: &Value, error: Option<&str>) -> String {
        let mut items = vec![
            json!({ "type": "row", "items": [
                { "type": "button", "id": "new", "label": "New note", "primary": true },
                { "type": "button", "id": "delete", "label": "Delete" },
            ] }),
            json!({ "type": "input", "id": input(self.current), "lines": 18, "placeholder": "Write here…" }),
        ];
        if let Some(error) = error {
            items.push(json!({ "type": "text", "text": error }));
        }
        if self.notes.len() > 1 {
            let notes: Vec<Value> = self
                .notes
                .iter()
                .map(|&n| {
                    let mark = if n == self.current { "● " } else { "" };
                    json!({ "id": n.to_string(), "label": format!("{mark}{}", title(text(event, n))), "menu": ["Delete"] })
                })
                .collect();
            items.push(json!({ "type": "separator" }));
            items.push(json!({ "type": "list", "id": "notes", "items": notes }));
        }
        json!({ "items": items }).to_string()
    }
}

struct Notes;

impl Guest for Notes {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, _args: String) -> Result<String, String> {
        Err(format!("unknown command {id}"))
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, message: String) -> Option<String> {
        let event: Value = serde_json::from_str(&message).ok()?;
        let mut book: Book = host::storage_get(KEY).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        let confirm = |title: &str| host::pick(&format!("Delete “{title}”?"), &["Delete".into()]).is_some();
        if !book.handle(&event, confirm) {
            return None;
        }
        let saved = serde_json::to_string(&book).ok().and_then(|s| host::storage_set(KEY, Some(&s)).ok());
        Some(book.view(&event, saved.is_none().then_some("The list of notes could not be saved.")))
    }
}

export!(Notes);

#[cfg(test)]
mod tests {
    use super::{title, Book};
    use serde_json::json;

    #[test]
    fn notes_are_added_picked_and_deleted() {
        let mut book = Book::default();
        let typed = json!({ "event": "click", "id": "new", "values": { "text": "first" } });
        assert!(book.handle(&typed, |_| unreachable!()));
        assert_eq!((book.notes.clone(), book.current), (vec![1, 0], 1));
        // The new note is empty: « New note » adds no other, and deleting it asks nothing.
        assert!(book.handle(&typed_new(), |_| unreachable!()));
        assert_eq!(book.notes, [1, 0]);
        assert!(book.handle(&json!({ "event": "click", "id": "delete", "values": {} }), |_| unreachable!()));
        assert_eq!((book.notes.clone(), book.current), (vec![0], 0));
        // A note with text stays when the user says no; the last one deleted leaves an empty one, under a new id.
        let delete = json!({ "event": "menu", "id": "notes", "item": "0", "index": 0, "values": { "text": "first" } });
        assert!(book.handle(&delete, |_| false));
        assert_eq!(book.notes, [0]);
        assert!(book.handle(&delete, |_| true));
        assert_eq!((book.notes.clone(), book.current), (vec![2], 2));
        assert!(!book.handle(&json!({ "event": "select", "item": "99" }), |_| true));
    }

    fn typed_new() -> serde_json::Value {
        json!({ "event": "click", "id": "new", "values": { "text": "first" } })
    }

    #[test]
    fn a_title_is_the_first_line_cut_on_a_character() {
        assert_eq!(title("\n  # Courses\nlait"), "Courses");
        assert_eq!(title("   "), "Empty note");
        assert_eq!(title(&"é".repeat(50)), format!("{}…", "é".repeat(40)));
    }
}
