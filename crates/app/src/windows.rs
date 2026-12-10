//! The app's windows: the home window, and one window per opened folder.
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::home::Home;
use crate::shell::Shell;
use crate::workbench::Workbench;

fn options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1280.), px(720.)), cx);
    WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), window_min_size: Some(size(px(720.), px(480.))), ..TitleBar::window_options() }
}

pub fn open_home(shell: Arc<Shell>, cx: &mut App) {
    open_window(options(cx), cx, move |window, cx| {
        window.set_window_title("Absinthe");
        cx.new(|cx| Home::new(shell, window, cx))
    })
    .detach_and_log_err(cx);
}

/// Opens the project's window; the task ends once the window exists (closing another one before would quit the app).
pub fn open_project(shell: &Arc<Shell>, root: PathBuf, cx: &mut App) -> Task<Result<()>> {
    let project = shell.open_project(root);
    let opening = open_window(options(cx), cx, move |window, cx| {
        window.set_window_title(&format!("{} — Absinthe", project.name));
        cx.new(|cx| Workbench::new(project, window, cx))
    });
    cx.spawn(async move |_| opening.await.map(|_| ()))
}

/// A new window of `root` showing only the tab `moved` (« Détacher dans une nouvelle fenêtre »).
pub fn open_moved(shell: &Arc<Shell>, root: PathBuf, moved: crate::workbench::detach::Moved, cx: &mut App) {
    let project = shell.open_project(root);
    open_window(options(cx), cx, move |window, cx| {
        window.set_window_title(&format!("{} — Absinthe", project.name));
        cx.new(|cx| Workbench::with(project, Some(moved), window, cx))
    })
    .detach_and_log_err(cx);
}

/// Opens `root` and then closes `closing` (the home window it was chosen from), if any.
pub fn open_then_close(shell: &Arc<Shell>, root: PathBuf, closing: Option<AnyWindowHandle>, cx: &mut App) {
    let opening = open_project(shell, root, cx);
    cx.spawn(async move |cx| {
        if opening.await.is_ok()
            && let Some(old) = closing
        {
            cx.update(|cx| {
                old.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
    })
    .detach();
}

/// A recent project (the title row's menu, the palette): one on an SSH host is connected first.
pub fn open_recent(shell: &Arc<Shell>, path: String, closing: Option<AnyWindowHandle>, window: &mut Window, cx: &mut App) {
    if crate::shell::ssh_alias(&path).is_some() {
        return crate::home_dialogs::connect_remote(shell.clone(), path, closing, window, cx);
    }
    open_then_close(shell, PathBuf::from(path), closing, cx);
}

/// Asks for a folder, then opens it as a project in a new window (and closes `closing`, if any).
pub fn pick_and_open(shell: Arc<Shell>, closing: Option<AnyWindowHandle>, cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions { files: false, directories: true, multiple: false, prompt: None });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = picked.await
            && let Some(root) = paths.into_iter().next()
        {
            cx.update(|cx| open_then_close(&shell, root, closing, cx));
        }
    })
    .detach();
}
