mod files;
mod metrics;
mod registry;
mod terminal;
mod window;
mod windows;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    metrics::START.get_or_init(std::time::Instant::now);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(window::TrafficLights::default())
        .manage(terminal::Terminals::default())
        .manage(windows::Core::default())
        .setup(|app| {
            // Measurement aid: SPIKE_EXTRA_WINDOWS=n opens n extra (empty) windows at startup.
            let n: usize = std::env::var("SPIKE_EXTRA_WINDOWS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
            for _ in 0..n {
                windows::create_window(app.handle(), None)?;
            }
            Ok(())
        })
        .on_window_event(|w, e| {
            windows::on_window_event(w, e);
            match e {
            tauri::WindowEvent::Resized(_)
            | tauri::WindowEvent::ScaleFactorChanged { .. }
            | tauri::WindowEvent::Focused(_)
            | tauri::WindowEvent::ThemeChanged(_) => window::reapply(w, &w.state::<window::TrafficLights>()),
            tauri::WindowEvent::Destroyed => window::forget(w.label(), &w.state::<window::TrafficLights>()),
            _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            window::position_traffic_lights,
            files::read_file,
            files::startup_files,
            files::startup_terminal,
            metrics::mark_interactive,
            metrics::report_metric,
            terminal::spawn_terminal,
            terminal::attach_terminal,
            terminal::write_terminal,
            terminal::resize_terminal,
            terminal::terminal_bytes,
            windows::list_panels,
            windows::add_panel,
            windows::close_panel,
            windows::move_panel,
            windows::new_window,
            windows::begin_panel_drag,
            windows::drop_panel_here,
            windows::end_panel_drag_outside
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
