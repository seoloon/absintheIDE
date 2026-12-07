//! A plugin that tries whatever the tests ask: the command id says what, the arguments say on what.
wit_bindgen::generate!({ world: "plugin", path: "../../wit" });

use absinthe::plugin::host;

struct Plugin;

fn show<T: std::fmt::Debug>(r: Result<T, host::Error>) -> Result<String, String> {
    r.map(|v| format!("{v:?}")).map_err(|e| format!("{e:?}"))
}

impl Guest for Plugin {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, args: String) -> Result<String, String> {
        match id.as_str() {
            "echo" => Ok(args),
            "loop" => loop {
                std::hint::black_box(());
            },
            "memory" => {
                let mut all = Vec::new();
                loop {
                    all.push(vec![1u8; 8 << 20]);
                    std::hint::black_box(&all);
                }
            }
            "read" => show(host::read_file(&args).map(|b| String::from_utf8_lossy(&b).into_owned())),
            "write" => show(host::write_file(&args, b"written")),
            "run" => show(host::run(&args, &["--version".into()], 10_000).map(|o| o.code)),
            "fetch" => show(host::fetch(&host::Request { method: "GET".into(), url: args, headers: vec![], body: None }).map(|r| r.status)),
            "secret" => show(host::secret_get(&args)),
            "store" => {
                host::storage_set("k", Some(&args)).map_err(|e| format!("{e:?}"))?;
                Ok(host::storage_get("k").unwrap_or_default())
            }
            "env" => Ok(format!("{} {}", std::env::vars().count(), std::fs::read_dir("/").is_ok())),
            other => Err(format!("unknown command {other}")),
        }
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, message: String) -> Option<String> {
        Some(message)
    }
}

export!(Plugin);
