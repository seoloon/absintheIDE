mod window;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(window::TrafficLights::default())
        .on_window_event(|w, e| match e {
            tauri::WindowEvent::Resized(_)
            | tauri::WindowEvent::ScaleFactorChanged { .. }
            | tauri::WindowEvent::Focused(_)
            | tauri::WindowEvent::ThemeChanged(_) => window::reapply(w, &w.state::<window::TrafficLights>()),
            tauri::WindowEvent::Destroyed => window::forget(w.label(), &w.state::<window::TrafficLights>()),
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![window::position_traffic_lights])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
