//! Runs a program the user picks, in the background: its output goes to the log, a timer says how long it has run.
//! Or connects to a port of this computer and logs what comes.
wit_bindgen::generate!({ world: "plugin-v2", path: "../../../crates/plugins/wit" });

use std::sync::atomic::{AtomicU32, Ordering};

use absinthe::plugin::host;

/// The program running (0: none), and the timer ticks since it started.
static RUNNING: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
const TIMER: u32 = 1;
const EVERY_MS: u32 = 5_000;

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
                let ports = ["30120", "8080", "3000"].map(String::from);
                let Some(i) = host::pick("Port", &ports) else { return Ok("Cancelled.".into()) };
                let port: u16 = ports[i as usize].parse().map_err(|_| "port".to_string())?;
                host::connect(host::Protocol::Tcp, "127.0.0.1", port).map_err(|e| format!("{e:?}"))?;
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

    fn on_socket_data(_id: u32, data: Vec<u8>) {
        for line in String::from_utf8_lossy(&data).lines() {
            host::log(line);
        }
    }

    fn on_socket_closed(_id: u32) {
        host::notify("The connection closed.");
    }

    fn on_timer(_id: u32) {
        let ticks = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
        host::log(&format!("running for {}s", u64::from(ticks) * u64::from(EVERY_MS) / 1000));
    }
}

export!(Runner);
