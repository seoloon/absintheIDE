mod chrome;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be registered first: a second launch forwards its arguments here, then exits.
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            // shortcut: opening a project passed as argument is wired in Task 6.
            if let Some(w) = app.webview_windows().values().next() {
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(chrome::TrafficLights::default())
        .on_window_event(|w, e| match e {
            tauri::WindowEvent::Resized(_)
            | tauri::WindowEvent::ScaleFactorChanged { .. }
            | tauri::WindowEvent::Focused(_)
            | tauri::WindowEvent::ThemeChanged(_) => chrome::reapply(w, &w.state::<chrome::TrafficLights>()),
            tauri::WindowEvent::Destroyed => chrome::forget(w.label(), &w.state::<chrome::TrafficLights>()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![chrome::position_traffic_lights])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
