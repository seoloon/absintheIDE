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
            "run-line" => {
                let mut words = args.split(' ').map(String::from);
                let program = words.next().unwrap_or_default();
                show(host::run(&program, &words.collect::<Vec<_>>(), 10_000).map(|o| o.code))
            }
            "fetch" => show(host::fetch(&host::Request { method: "GET".into(), url: args, headers: vec![], body: None }).map(|r| r.status)),
            "secret" => show(host::secret_get(&args)),
            "store" => {
                host::storage_set("k", Some(&args)).map_err(|e| format!("{e:?}"))?;
                Ok(host::storage_get("k").unwrap_or_default())
            }
            "env" => Ok(format!("{} {}", std::env::vars().count(), std::fs::read_dir("/").is_ok())),
            "context" => Ok(format!("{} {}", show(host::active_document())?, show(host::selection())?).replace(['"', ')'], "").replace("Some(", "")),
            "edit" => show(host::apply_edits(&args, &[host::TextEdit { start_line: 0, start_character: 0, end_line: 0, end_character: 1, text: "replaced".into() }])),
            "terminal" => show(host::open_terminal(&args, &["--version".into()])),
            "post" => {
                host::post_to_panel(&args, "ping");
                Ok(String::new())
            }
            "pick" => Ok(format!("{:?}", host::pick("Which?", &["a".into(), "b".into()]))),
            other => Err(format!("unknown command {other}")),
        }
    }

    fn on_event(kind: String, path: String) {
        host::post_to_panel("events", &format!("{kind} {path}"));
    }

    fn on_panel_message(panel: String, message: String) -> Option<String> {
        Some(format!("{panel}:{message}"))
    }

}

export!(Plugin);
