wit_bindgen::generate!({ world: "plugin", path: "../../../crates/plugins/wit" });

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
        Some(format!("{} words", message.split_whitespace().count()))
    }
}

export!(Notes);
