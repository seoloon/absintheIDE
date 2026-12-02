mod files;
mod metrics;
mod terminal;
mod window;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(window::TrafficLights::default())
        .manage(terminal::Terminals::default())
        .on_window_event(|w, e| match e {
            tauri::WindowEvent::Resized(_)
            | tauri::WindowEvent::ScaleFactorChanged { .. }
            | tauri::WindowEvent::Focused(_)
            | tauri::WindowEvent::ThemeChanged(_) => window::reapply(w, &w.state::<window::TrafficLights>()),
            tauri::WindowEvent::Destroyed => window::forget(w.label(), &w.state::<window::TrafficLights>()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            window::position_traffic_lights,
            files::read_file,
            files::startup_files,
            metrics::report_metric,
            terminal::spawn_terminal,
            terminal::attach_terminal,
            terminal::write_terminal,
            terminal::resize_terminal
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
