//! A plugin that tries whatever the tests ask: the command id says what, the arguments say on what.
wit_bindgen::generate!({ world: "plugin-v2", path: "../../wit" });

use absinthe::plugin::host;

struct Plugin;

fn show<T: std::fmt::Debug>(r: Result<T, host::Error>) -> Result<String, String> {
    r.map(|v| format!("{v:?}")).map_err(|e| format!("{e:?}"))
}

impl Guest for Plugin {
    fn activate() -> Result<(), String> {
        // A first question, when the test left one.
        if let Some(question) = host::storage_get("ask-first") {
            let _ = host::ask(&question, &[]);
        }
        Ok(())
    }

    fn run_command(id: String, args: String) -> Result<String, String> {
        match id.as_str() {
            "echo" => Ok(args),
            // Never takes no for an answer.
            "nag" => loop {
                if let Ok(Some(i)) = host::ask(&args, &[]) {
                    return Ok(i.to_string());
                }
            },
            // The language's standard library, through WASI.
            "fs-read" => std::fs::read_to_string(&args).map_err(|e| e.to_string()),
            "fs-write" => std::fs::write(&args, "x").map(|_| "written".into()).map_err(|e| e.to_string()),
            "tcp" => {
                use std::io::Read;
                let port: u16 = args.parse().map_err(|_| "port".to_string())?;
                let mut got = String::new();
                std::net::TcpStream::connect(("127.0.0.1", port)).and_then(|mut s| s.read_to_string(&mut got)).map(|_| got).map_err(|e| e.to_string())
            }
            "listen" => std::net::TcpListener::bind(&args).map(|_| "listening".into()).map_err(|e| e.to_string()),
            "lookup" => {
                use std::net::ToSocketAddrs;
                (args.as_str(), 80).to_socket_addrs().map(|a| a.count().to_string()).map_err(|e| e.to_string())
            }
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
            "get" => Ok(host::storage_get(&args).unwrap_or_default()),
            "timer" => {
                let (ms, repeat) = args.split_once(' ').unwrap_or((&args, "false"));
                host::set_timer(1, ms.parse().unwrap_or(10), repeat == "true");
                Ok(String::new())
            }
            "clear" => {
                host::clear_timer(1);
                Ok(String::new())
            }
            "spawn" => {
                let mut words = args.split(' ').map(String::from);
                let program = words.next().unwrap_or_default();
                let id = host::spawn(&program, &words.collect::<Vec<_>>(), None, &[]).map_err(|e| format!("{e:?}"))?;
                host::storage_set("proc", Some(&id.to_string())).map_err(|e| format!("{e:?}"))?;
                Ok(id.to_string())
            }
            "spawn-env" => show(host::spawn(&args, &["--version".into()], None, &[("GIT_DIR".into(), "x".into())])),
            "stdin" => show(host::write_stdin(proc(), args.replace("\\n", "\n").as_bytes())),
            "eof" => show(host::write_stdin(proc(), &[])),
            "kill" => show(host::kill(proc())),
            "tool-path" => Ok(format!("{:?}", host::tool_path(&args))),
            "install-tool" => show(host::install_tool(&args)),
            "pick-program" => Ok(format!("{:?}", host::pick_program("Program"))),
            "connect" => {
                let mut words = args.split(' ');
                let protocol = if words.next() == Some("udp") { host::Protocol::Udp } else { host::Protocol::Tcp };
                let (name, port) = (words.next().unwrap_or_default(), words.next().and_then(|p| p.parse().ok()).unwrap_or(0));
                let id = host::connect(protocol, name, port).map_err(|e| format!("{e:?}"))?;
                let _ = host::storage_set("sock", Some(&id.to_string()));
                Ok(id.to_string())
            }
            "open" => {
                let mut words = args.split(' ');
                let path = words.next().unwrap_or_default().to_string();
                let mut number = || words.next().and_then(|n| n.parse().ok()).unwrap_or(0);
                let (line, character) = (number(), number());
                show(host::open_file(&path, line, character))
            }
            "ask" => show(host::ask("Sure?", &args.split(',').filter(|b| !b.is_empty()).map(String::from).collect::<Vec<_>>())),
            "prompt" => Ok(format!("{:?}", host::prompt(&args, "hint", "initial"))),
            "setting" => Ok(format!("{:?}", host::setting_get(&args))),
            "status" => {
                let mut words = args.split(' ');
                let (id, text) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
                show(host::set_status(id, text, Some("tip"), words.next()))
            }
            "unstatus" => show(host::clear_status(&args)),
            "diag" => {
                let (path, n) = args.split_once(' ').unwrap_or((&args, "1"));
                let one = host::Diagnostic { start_line: 1, start_character: 2, end_line: 1, end_character: 5, severity: host::Severity::Error, message: "boom".into(), code: None };
                show(host::publish_diagnostics(path, &vec![one; n.parse().unwrap_or(1)]))
            }
            "undiag" => show(host::clear_diagnostics()),
            "git" => show(host::git(&args.split(' ').map(String::from).collect::<Vec<_>>(), 10_000).map(|o| o.stdout)),
            "term" => {
                let id = host::terminal_open(&args, &["--version".into()]).map_err(|e| format!("{e:?}"))?;
                let _ = host::storage_set("term", Some(&id.to_string()));
                Ok(id.to_string())
            }
            "type" => show(host::terminal_send(host::storage_get("term").and_then(|t| t.parse().ok()).unwrap_or(u32::MAX), &args)),
            "send" => show(host::send(sock(), args.as_bytes())),
            "close" => show(host::close(sock())),
            other => Err(format!("unknown command {other}")),
        }
    }

    fn on_event(kind: String, path: String) {
        if kind == "install-tool" {
            let _ = host::install_tool(&path);
        }
        if kind == "pick-program" {
            let _ = host::storage_set("picked", Some(&format!("{:?}", host::pick_program("Program"))));
        }
        host::post_to_panel("events", &format!("{kind} {path}"));
    }

    fn on_panel_message(panel: String, message: String) -> Option<String> {
        if message == "pick-program" {
            return Some(format!("{:?}", host::pick_program("Program")));
        }
        Some(format!("{panel}:{message}"))
    }

    fn on_process_output(_id: u32, _stderr: bool, data: Vec<u8>) {
        let text = String::from_utf8_lossy(&data).into_owned();
        if text.contains("panic") {
            panic!("asked to");
        }
        let before = host::storage_get("out").unwrap_or_default();
        let _ = host::storage_set("out", Some(&(before + &text)));
    }

    fn on_process_exit(_id: u32, code: Option<i32>) {
        let _ = host::storage_set("exit", Some(&format!("{code:?}")));
    }

    fn on_socket_data(_id: u32, data: Vec<u8>) {
        let net = host::storage_get("net").unwrap_or_default();
        let _ = host::storage_set("net", Some(&format!("{net}{}|", String::from_utf8_lossy(&data))));
    }

    fn on_socket_closed(_id: u32) {
        let _ = host::storage_set("closed", Some("1"));
    }

    fn on_timer(_id: u32) {
        let ticks: u32 = host::storage_get("ticks").and_then(|t| t.parse().ok()).unwrap_or(0);
        let _ = host::storage_set("ticks", Some(&(ticks + 1).to_string()));
    }

}

fn sock() -> u32 {
    host::storage_get("sock").and_then(|p| p.parse().ok()).unwrap_or(u32::MAX)
}

fn proc() -> u32 {
    host::storage_get("proc").and_then(|p| p.parse().ok()).unwrap_or(u32::MAX)
}

export!(Plugin);
