wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

use absinthe::plugin::host;

struct WordCount;

impl Guest for WordCount {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, args: String) -> Result<String, String> {
        if id != "count" {
            return Err(format!("unknown command {id}"));
        }
        let args: serde_json::Value = serde_json::from_str(&args).map_err(|e| e.to_string())?;
        // The IDE gives the active file, relative to the project.
        let file = args["file"].as_str().ok_or("Open a document first.")?;
        let text = host::document_text(file).map_err(|e| format!("{e:?}"))?;
        Ok(format!("{} words, {} lines", text.split_whitespace().count(), text.lines().count()))
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, _message: String) -> Option<String> {
        None
    }
}

export!(WordCount);
