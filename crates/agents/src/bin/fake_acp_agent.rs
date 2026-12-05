//! Fake ACP agent for the tests (conception §12): `fake_acp_agent --scenario <file.ndjson>` replays a scenario, in
//! the format of the protocol trace (`ABSINTHE_AGENT_TRACE`), line by line:
//! - `{"from":"agent","msg":…}`: written to stdout. A response's `id` is the one the client used for the matching
//!   request of the scenario.
//! - `{"from":"client","msg":…}`: waits for the client's line with that `method` (a response: with that `id`);
//!   other lines are skipped. An optional `"expect"` must be contained in the line received (same values for the
//!   keys it gives), else the agent exits with code 3 and says why on stderr.
//! - `{"fake":"write","path":…,"text":…}` (file relative to the working folder), `{"fake":"stderr","text":…}`,
//!   `{"fake":"run","command":["git","init"]}` (runs it in the working folder, as an agent's command; its output is
//!   dropped, never on stdout), `{"fake":"exit","code":…}`, `{"fake":"hang"}` (never answers again).
//!
//! At the end of the scenario, it waits for its stdin to close, like a real agent.

use std::collections::HashMap;
use std::io::{BufRead, Write};

use serde_json::Value;

/// Every key of `expected` is in `got` with the same value (objects compared the same way, recursively).
fn contains(got: &Value, expected: &Value) -> bool {
    match (got, expected) {
        (Value::Object(g), Value::Object(e)) => e.iter().all(|(k, v)| g.get(k).is_some_and(|gv| contains(gv, v))),
        _ => got == expected,
    }
}

fn fail(message: String) -> ! {
    eprintln!("fake_acp_agent : {message}");
    std::process::exit(3);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = match args.iter().position(|a| a == "--scenario") {
        Some(i) if i + 1 < args.len() => &args[i + 1],
        _ => fail("usage : fake_acp_agent --scenario <fichier.ndjson>".into()),
    };
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| fail(format!("{path} : {e}")));
    let mut input = std::io::stdin().lock().lines();
    let mut stdout = std::io::stdout().lock();
    // Request ids of the scenario → the ids the client really used.
    let mut ids: HashMap<String, Value> = HashMap::new();

    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let step: Value = serde_json::from_str(line).unwrap_or_else(|e| fail(format!("ligne {} du scénario : {e}", n + 1)));
        let msg = step.get("msg").cloned().unwrap_or(Value::Null);
        match (step.get("from").and_then(Value::as_str), step.get("fake").and_then(Value::as_str)) {
            (Some("agent"), _) => {
                let mut msg = msg;
                if msg.get("method").is_none()
                    && let Some(real) = msg.get("id").and_then(|id| ids.get(&id.to_string()))
                {
                    msg["id"] = real.clone();
                }
                writeln!(stdout, "{msg}").and_then(|()| stdout.flush()).unwrap_or_else(|e| fail(e.to_string()));
            }
            (Some("client"), _) => {
                let method = msg.get("method");
                let got = loop {
                    let Some(Ok(l)) = input.next() else { fail(format!("entrée fermée en attendant la ligne {} : {msg}", n + 1)) };
                    let Ok(got) = serde_json::from_str::<Value>(&l) else { continue };
                    let matches = match method {
                        Some(m) => got.get("method") == Some(m),
                        None => got.get("method").is_none() && got.get("id") == msg.get("id"),
                    };
                    if matches {
                        break got;
                    }
                };
                if let (Some(_), Some(id)) = (method, msg.get("id")) {
                    ids.insert(id.to_string(), got.get("id").cloned().unwrap_or(Value::Null));
                }
                if let Some(expected) = step.get("expect")
                    && !contains(&got, expected)
                {
                    fail(format!("ligne {} : attendu {expected}, reçu {got}", n + 1));
                }
            }
            (_, Some("write")) => {
                let (Some(file), Some(content)) = (step.get("path").and_then(Value::as_str), step.get("text").and_then(Value::as_str)) else {
                    fail(format!("ligne {} : `path` et `text` attendus", n + 1));
                };
                let file = std::path::Path::new(file);
                if let Some(parent) = file.parent() {
                    std::fs::create_dir_all(parent).unwrap_or_else(|e| fail(e.to_string()));
                }
                std::fs::write(file, content).unwrap_or_else(|e| fail(e.to_string()));
            }
            (_, Some("run")) => {
                let words: Vec<&str> = step.get("command").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
                let Some((program, args)) = words.split_first() else { fail(format!("ligne {} : `command` attendu", n + 1)) };
                std::process::Command::new(program)
                    .args(args)
                    .stdin(std::process::Stdio::null())
                    .output()
                    .unwrap_or_else(|e| fail(format!("ligne {} : « {program} » : {e}", n + 1)));
            }
            (_, Some("stderr")) => eprintln!("{}", step.get("text").and_then(Value::as_str).unwrap_or("")),
            (_, Some("exit")) => std::process::exit(step.get("code").and_then(Value::as_i64).unwrap_or(0) as i32),
            (_, Some("hang")) => loop {
                std::thread::sleep(std::time::Duration::from_secs(3600));
            },
            _ => fail(format!("ligne {} : ni `from`, ni `fake` connu", n + 1)),
        }
    }
    // Like a real agent: stays until the client closes its input.
    for _ in input {}
}
