//! AbsintheIDE, GPUI interface (docs/migration-gpui.md). Opens the folder given as argument, else the current one.
mod editor;
mod explorer;
mod shell;
mod workbench;

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::*;

fn main() {
    absinthe_i18n::set_language("");
    let root = std::env::args_os().nth(1).map(PathBuf::from).or_else(|| std::env::current_dir().ok()).unwrap_or_default();
    let shell = Arc::new(shell::Shell::new(root));
    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        editor::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1280.), px(720.)), cx);
        let options = WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() };
        gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| workbench::Workbench::new(shell, window, cx))).detach_and_log_err(cx);
    });
}
