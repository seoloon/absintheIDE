wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use serde_json::{json, Value};

struct Notes;

/// The panel: the notes (the IDE keeps what is typed), a button, the answer.
fn view(answer: &str) -> String {
    json!({ "items": [
        { "type": "input", "id": "text", "lines": 8, "placeholder": "Write here…" },
        { "type": "row", "items": [{ "type": "button", "id": "count", "label": "Count the words", "primary": true }] },
        { "type": "text", "text": answer, "muted": true },
    ] })
    .to_string()
}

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
        match (event["event"].as_str()?, event["id"].as_str()) {
            ("open", _) => Some(view("")),
            ("click", Some("count")) => {
                let n = event["values"]["text"].as_str().unwrap_or_default().split_whitespace().count();
                Some(view(&format!("{n} words")))
            }
            _ => None,
        }
    }
}

export!(Notes);
