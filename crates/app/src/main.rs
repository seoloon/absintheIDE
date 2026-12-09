//! AbsintheIDE, GPUI interface (docs/migration-gpui.md). Opens the folder given as argument, else the home window.
mod editor;
mod explorer;
mod home;
mod shell;
mod terminal;
mod windows;
mod workbench;

use std::path::PathBuf;

use gpui_kit::TaskExt as _;


fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ABSINTHE_DATA_DIR") {
        return dir.into();
    }
    // shortcut: its own folder until parity with the Tauri app, so the two never read each other's state.
    let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("HOME")).map(PathBuf::from).unwrap_or_default();
    base.join("com.seoloon.absinthe.gpui")
}

/// The design's fonts (Sora, JetBrains Mono: SIL OFL, `assets/fonts`), and the theme uses them. The system font drew `(` and `)` as `*` and `+`.
fn fonts(cx: &mut gpui_kit::App) {
    let files: [&'static [u8]; 5] = [
        include_bytes!("../assets/fonts/Sora-Regular.ttf"),
        include_bytes!("../assets/fonts/Sora-Medium.ttf"),
        include_bytes!("../assets/fonts/Sora-SemiBold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
    ];
    // Without them the theme keeps the system fonts.
    if cx.text_system().add_fonts(files.into_iter().map(std::borrow::Cow::Borrowed).collect()).is_ok() {
        let theme = gpui_kit::component::Theme::global_mut(cx);
        theme.font_family = "Sora".into();
        theme.mono_font_family = "JetBrains Mono".into();
    }
}

fn main() {
    absinthe_i18n::set_language("");
    let shell = shell::Shell::new(data_dir());
    let folder = std::env::args_os().nth(1).map(PathBuf::from);
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        fonts(cx);
        editor::bind_keys(cx);
        workbench::init(cx);
        // Closing the last window quits, except on macOS (the core's rule).
        if absinthe_core::app::quits_when_no_window(absinthe_core::app::Platform::current()) {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
        }
        match folder {
            Some(root) => windows::open_project(&shell, root, cx).detach_and_log_err(cx),
            None => windows::open_home(shell, cx),
        }
    });
}
