//! Runs a program the user picks, in the background: its output goes to the log, a timer says how long it has run.
//! Or connects to a port of this computer (a setting) and logs what comes; a line `ERROR src/main.rs:3 message` becomes
//! a problem of that file, and the status bar says which port it listens to.
wit_bindgen::generate!({ world: "plugin-v2", path: "../../../crates/plugins/wit" });

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use absinthe::plugin::host;

/// The program running (0: none), and the timer ticks since it started.
static RUNNING: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
const TIMER: u32 = 1;
const EVERY_MS: u32 = 5_000;

/// What it listens to.
#[derive(Default)]
struct Connection {
    id: Option<u32>,
    /// The start of a line whose end did not come yet.
    rest: Vec<u8>,
    /// Each error said, with its file.
    errors: Vec<(String, host::Diagnostic)>,
}
static CONNECTION: Mutex<Option<Connection>> = Mutex::new(None);

/// `ERROR src/main.rs:3 message`: the file, the line from 1, the message.
fn error_line(line: &str) -> Option<(&str, u32, &str)> {
    let (place, message) = line.strip_prefix("ERROR ")?.split_once(' ')?;
    let (path, number) = place.rsplit_once(':')?;
    Some((path, number.parse().ok().filter(|n| *n > 0)?, message))
}

struct Runner;

impl Guest for Runner {
    fn activate() -> Result<(), String> {
        Ok(())
    }

    fn run_command(id: String, _args: String) -> Result<String, String> {
        match id.as_str() {
            "run" => {
                if RUNNING.load(Ordering::Relaxed) != 0 {
                    return Err("A program is already running: stop it first.".into());
                }
                // Choosing the program is what allows Runner to start it.
                let Some(program) = host::pick_program("Program to run") else { return Ok("Cancelled.".into()) };
                let id = host::spawn(&program, &[], None, &[]).map_err(|e| format!("{e:?}"))?;
                RUNNING.store(id, Ordering::Relaxed);
                TICKS.store(0, Ordering::Relaxed);
                host::set_timer(TIMER, EVERY_MS, true);
                Ok(format!("Running {program}"))
            }
            "stop" => match RUNNING.load(Ordering::Relaxed) {
                0 => Ok("Nothing is running.".into()),
                id => host::kill(id).map(|_| "Stopping.".into()).map_err(|e| format!("{e:?}")),
            },
            "connect" => {
                let port: u16 = host::setting_get("port").and_then(|p| p.parse().ok()).ok_or("The port in Runner's settings is not one (1 to 65535).")?;
                let id = host::connect(host::Protocol::Tcp, "127.0.0.1", port).map_err(|e| format!("{e:?}"))?;
                // A new connection replaces the one before, and the errors it said.
                let before = CONNECTION.lock().unwrap().replace(Connection { id: Some(id), ..Connection::default() });
                if let Some(old) = before.and_then(|c| c.id) {
                    let _ = host::close(old);
                }
                // Refused permissions are not errors: Runner still logs what comes.
                let _ = host::clear_diagnostics();
                let _ = host::set_status("conn", &format!("Runner: {port}"), Some("Connect again"), Some("seoloon.runner.connect"));
                Ok(format!("Connected to port {port}"))
            }
            other => Err(format!("unknown command {other}")),
        }
    }

    fn on_event(_kind: String, _path: String) {}

    fn on_panel_message(_panel: String, _message: String) -> Option<String> {
        None
    }

    fn on_process_output(_id: u32, _stderr: bool, data: Vec<u8>) {
        for line in String::from_utf8_lossy(&data).lines() {
            host::log(line);
        }
    }

    fn on_process_exit(id: u32, code: Option<i32>) {
        if RUNNING.compare_exchange(id, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            host::clear_timer(TIMER);
        }
        host::notify(&match code {
            Some(code) => format!("The program ended (code {code})."),
            None => "The program was stopped.".into(),
        });
    }

    fn on_socket_data(id: u32, data: Vec<u8>) {
        let mut connection = CONNECTION.lock().unwrap();
        let Some(c) = connection.as_mut().filter(|c| c.id == Some(id)) else { return };
        c.rest.extend(data);
        // Whole lines only: a piece may end anywhere.
        let Some(end) = c.rest.iter().rposition(|b| *b == b'\n') else { return };
        let lines: Vec<u8> = c.rest.drain(..=end).collect();
        for line in String::from_utf8_lossy(&lines).lines() {
            host::log(line);
            let Some((path, number, message)) = error_line(line) else { continue };
            let at = number - 1;
            let problem = host::Diagnostic { start_line: at, start_character: 0, end_line: number, end_character: 0, severity: host::Severity::Error, message: message.into(), code: None };
            c.errors.push((path.into(), problem));
            // What is published replaces what was said of the file: all its errors, each time.
            let of_file: Vec<_> = c.errors.iter().filter(|(p, _)| p == path).map(|(_, d)| d.clone()).collect();
            let _ = host::publish_diagnostics(path, &of_file);
            // One question a connection: the others are in Problems.
            if c.errors.len() == 1 && matches!(host::ask(&format!("{path}:{number}: {message}"), &["Open".into()]), Ok(Some(0))) {
                let _ = host::open_file(path, at, 0);
            }
        }
    }

    fn on_socket_closed(id: u32) {
        let mut connection = CONNECTION.lock().unwrap();
        let Some(c) = connection.as_mut().filter(|c| c.id == Some(id)) else { return };
        c.id = None;
        let _ = host::clear_status("conn");
        host::notify("The connection closed.");
    }

    fn on_timer(_id: u32) {
        let ticks = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
        host::log(&format!("running for {}s", u64::from(ticks) * u64::from(EVERY_MS) / 1000));
    }
}

export!(Runner);
