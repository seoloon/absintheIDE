//! Notes in a panel: several of them, common to all projects or of one project, with a Markdown preview.
//! The IDE keeps each input's text as it is typed, so every note has its own input and the plugin only stores which
//! notes exist.

wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use std::collections::BTreeMap;

use absinthe::plugin::host;
use absinthe_plugin_ui::{button, choice, div, input, item, list, markdown, spacer, tabs, text, view, Event, Node, Style, Styled};
use serde::{Deserialize, Serialize};

const KEY: &str = "book";
const TITLE: usize = 40;
/// The tabs: the notes common to all projects, the project's.
const ALL: &str = "all";
const HERE: &str = "project";

#[derive(Serialize, Deserialize, Debug, Default, Clone)]
struct Shelf {
    /// Newest first.
    notes: Vec<u32>,
    current: u32,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
struct Book {
    /// The common notes under `""`, a project's under its key.
    shelves: BTreeMap<String, Shelf>,
    /// Ids are never reused: the IDE still holds the text kept under an old one.
    next: u32,
    /// The project's notes are shown.
    here: bool,
    preview: bool,
}

impl Default for Book {
    fn default() -> Self {
        // Note 0 is the single field of version 1.0: its text carries over.
        Book { shelves: BTreeMap::from([(String::new(), Shelf { notes: vec![0], current: 0 })]), next: 1, here: false, preview: false }
    }
}

struct Words {
    all: &'static str,
    project: &'static str,
    new: &'static str,
    delete: &'static str,
    edit: &'static str,
    preview: &'static str,
    write: &'static str,
    empty: &'static str,
    ask: &'static str,
    unsaved: &'static str,
}

const EN: Words = Words { all: "Everywhere", project: "This project", new: "New note", delete: "Delete", edit: "Edit", preview: "Preview", write: "Write here… (Markdown)", empty: "Empty note", ask: "Delete this note?", unsaved: "The list of notes could not be saved." };
const FR: Words = Words { all: "Partout", project: "Ce projet", new: "Nouvelle note", delete: "Supprimer", edit: "Modifier", preview: "Aperçu", write: "Écrire ici… (Markdown)", empty: "Note vide", ask: "Supprimer cette note ?", unsaved: "La liste des notes n'a pas pu être enregistrée." };

/// The note's input.
fn field(note: u32) -> String {
    if note == 0 { "text".into() } else { format!("note{note}") }
}

fn title(text: &str, words: &Words) -> String {
    // Without Markdown's marks.
    let plain = |l: &str| l.trim().trim_start_matches('#').replace("**", "").replace('`', "").trim().to_string();
    let line = text.lines().map(plain).find(|l| !l.is_empty()).unwrap_or_else(|| words.empty.into());
    match line.char_indices().nth(TITLE) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}

impl Book {
    /// The shelf shown, with at least one note.
    fn shelf(&mut self, event: &Event) -> &mut Shelf {
        let key = if self.here { event.context.project_key.clone() } else { String::new() };
        let shelf = self.shelves.entry(key).or_default();
        if shelf.notes.is_empty() {
            shelf.notes.push(self.next);
            shelf.current = self.next;
            self.next += 1;
        }
        shelf
    }

    fn add(&mut self, event: &Event) {
        let note = self.next;
        self.next += 1;
        let shelf = self.shelf(event);
        shelf.notes.insert(0, note);
        shelf.current = note;
    }

    fn delete(&mut self, note: u32, event: &Event) {
        let shelf = self.shelf(event);
        let Some(at) = shelf.notes.iter().position(|n| *n == note) else { return };
        shelf.notes.remove(at);
        if shelf.current == note {
            shelf.current = shelf.notes.get(at.min(shelf.notes.len().saturating_sub(1))).copied().unwrap_or_default();
        }
        // The last one gone: an empty one takes its place.
        self.shelf(event);
    }

    /// Applies the event; `false` when the panel stays as it is. `confirm` is asked before text is thrown away.
    fn handle(&mut self, event: &Event, confirm: impl FnOnce(&str) -> bool, words: &Words) -> bool {
        let shelf = self.shelf(event).clone();
        let item = || event.item.parse().ok().filter(|n| shelf.notes.contains(n));
        let doomed = match (event.event.as_str(), event.id.as_str()) {
            ("open", _) => return true,
            ("change", "scope") => {
                self.here = event.item == HERE;
                self.shelf(event);
                return true;
            }
            // Typing renames the note in the list.
            ("change", _) => return true,
            ("click", "new") => {
                self.preview = false;
                // An empty note is already a new one.
                if !event.value(&field(shelf.current)).trim().is_empty() {
                    self.add(event);
                }
                return true;
            }
            ("click", "preview") => {
                self.preview = !self.preview;
                return true;
            }
            ("select", "notes") => match item() {
                Some(note) => {
                    self.shelf(event).current = note;
                    return true;
                }
                None => return false,
            },
            ("click", "delete") => shelf.current,
            ("menu", "notes") => match item() {
                Some(note) => note,
                None => return false,
            },
            _ => return false,
        };
        let text = event.value(&field(doomed));
        if text.trim().is_empty() || confirm(&title(text, words)) {
            self.delete(doomed, event);
        }
        true
    }

    fn view(&mut self, event: &Event, words: &Words, unsaved: bool) -> String {
        let (here, preview) = (self.here, self.preview);
        let shelf = self.shelf(event).clone();
        let mut items: Vec<Node> = Vec::new();
        if !event.context.project.is_empty() {
            items.push(tabs("scope", [choice(ALL, words.all), choice(HERE, words.project)]).selected(if here { HERE } else { ALL }));
        }
        items.push(
            div()
                .flex_row()
                .items_center()
                .gap(6.)
                .child(button("new", words.new).icon("plus").primary())
                .child(spacer())
                .child(button("preview", "").icon(if preview { "pencil" } else { "eye" }).ghost().tooltip(if preview { words.edit } else { words.preview }))
                .child(button("delete", "").icon("trash").ghost().tooltip(words.delete))
                .into(),
        );
        let notes = shelf.notes.iter().map(|&n| item(n.to_string(), title(event.value(&field(n)), words)).menu([words.delete]));
        items.push(div().max_h(160.).overflow_scroll().flex_none().child(list("notes", notes).selected(shelf.current.to_string())).into());
        items.push(if preview {
            markdown(event.value(&field(shelf.current)))
        } else {
            input(field(shelf.current)).fill().on_change().placeholder(words.write)
        });
        if unsaved {
            items.push(text(words.unsaved));
        }
        let mut view = view(items);
        view.style = Some(Style::default().p(10.).gap(8.));
        view.to_json()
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
        let event = Event::parse(&message)?;
        let words = if event.context.locale == "fr" { &FR } else { &EN };
        let stored = host::storage_get(KEY);
        let mut book: Book = stored.as_deref().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        let confirm = |title: &str| host::pick(&format!("{} “{title}”", words.ask), &[words.delete.into()]).is_some();
        if !book.handle(&event, confirm, words) {
            return None;
        }
        // `view` may add the first note of a shelf: saved after it.
        let shown = book.view(&event, words, false);
        let saved = serde_json::to_string(&book).unwrap_or_default();
        if stored.as_deref() != Some(saved.as_str()) && host::storage_set(KEY, Some(&saved)).is_err() {
            return Some(book.view(&event, words, true));
        }
        Some(shown)
    }
}

export!(Notes);

#[cfg(test)]
mod tests {
    use super::{title, Book, EN};
    use absinthe_plugin_ui::Event;

    fn event(json: &str) -> Event {
        Event::parse(json).unwrap()
    }

    #[test]
    fn notes_are_added_picked_and_deleted() {
        let mut book = Book::default();
        let new = event(r#"{"event":"click","id":"new","values":{"text":"first"}}"#);
        assert!(book.handle(&new, |_| unreachable!(), &EN));
        assert_eq!((book.shelves[""].notes.clone(), book.shelves[""].current), (vec![1, 0], 1));
        // The new note is empty: « New note » adds no other, and deleting it asks nothing.
        assert!(book.handle(&new, |_| unreachable!(), &EN));
        assert_eq!(book.shelves[""].notes, [1, 0]);
        assert!(book.handle(&event(r#"{"event":"click","id":"delete"}"#), |_| unreachable!(), &EN));
        assert_eq!(book.shelves[""].notes, [0]);
        // A note with text stays when the user says no; the last one deleted leaves an empty one, under a new id.
        let delete = event(r#"{"event":"menu","id":"notes","item":"0","index":0,"values":{"text":"first"}}"#);
        assert!(book.handle(&delete, |_| false, &EN));
        assert_eq!(book.shelves[""].notes, [0]);
        assert!(book.handle(&delete, |_| true, &EN));
        assert_eq!((book.shelves[""].notes.clone(), book.shelves[""].current), (vec![2], 2));
        assert!(!book.handle(&event(r#"{"event":"select","id":"notes","item":"99"}"#), |_| true, &EN));
    }

    #[test]
    fn a_project_has_notes_of_its_own() {
        let mut book = Book::default();
        let here = event(r#"{"event":"change","id":"scope","item":"project","context":{"locale":"en","dark":true,"project":"p","project_key":"k"}}"#);
        assert!(book.handle(&here, |_| true, &EN));
        assert!(book.here);
        assert_eq!((book.shelves["k"].notes.clone(), book.shelves[""].notes.clone()), (vec![1], vec![0]));
        assert!(book.view(&here, &EN, false).contains(r#""id":"note1""#));
    }

    #[test]
    fn a_title_is_the_first_line_cut_on_a_character() {
        assert_eq!(title("\n  # **Courses** `lait`\n", &EN), "Courses lait");
        assert_eq!(title("   ", &EN), "Empty note");
        assert_eq!(title(&"é".repeat(50), &EN), format!("{}…", "é".repeat(40)));
    }
}
