//! The app's windows: the home window, and one window per opened folder.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_i18n::tr;
use gpui_kit::component::TitleBar;
use gpui_kit::*;

use crate::home::Home;
use crate::shell::Shell;
use crate::ui::dialog::{confirm, Answer, Confirm};
use crate::workbench::{Benches, Workbench};

/// Where and how the window last active stood (its size and place, maximized or full screen): the next window opened
/// takes it, rather than the default 1280 × 720.
struct LastBounds(WindowBounds);

impl Global for LastBounds {}

/// Called as each window draws: the active one is remembered.
pub fn remember_bounds(window: &Window, cx: &mut App) {
    if window.is_window_active() {
        cx.set_global(LastBounds(window.window_bounds()));
    }
}

fn options(cx: &App) -> WindowOptions {
    let bounds = cx.try_global::<LastBounds>().map_or_else(|| WindowBounds::Windowed(Bounds::centered(None, size(px(1280.), px(720.)), cx)), |b| b.0);
    WindowOptions { window_bounds: Some(bounds), window_min_size: Some(size(px(720.), px(480.))), ..TitleBar::window_options() }
}

fn open<V: Render>(cx: &mut App, build: impl FnOnce(&mut Window, &mut App) -> Entity<V> + 'static) -> Task<Result<(AnyWindowHandle, Entity<V>)>> {
    open_window(options(cx), cx, |window, cx| {
        #[cfg(windows)]
        crate::zoom::install(window, cx);
        build(window, cx)
    })
}

pub fn open_home(shell: Arc<Shell>, cx: &mut App) {
    home(shell, cx).detach_and_log_err(cx);
}

pub(crate) fn home(shell: Arc<Shell>, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let opening = open(cx, move |window, cx| {
        window.set_window_title("Absinthe");
        cx.new(|cx| Home::new(shell, window, cx))
    });
    cx.spawn(async move |_| opening.await.map(|(window, _)| window))
}

/// What the system asks for, at the start or from a later launch (`instance.rs`): a path to open, or just the IDE.
/// An `absinthe:` link comes the same way, as a path (`link.rs`).
pub fn open_asked(shell: &Arc<Shell>, path: Option<PathBuf>, cx: &mut App) {
    if let Some(link) = path.as_deref().and_then(|p| p.to_str()).filter(|p| crate::link::is_link(p)) {
        return crate::link::open(shell, link, cx);
    }
    let opening = path.map(|p| open_path(shell, p, cx));
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        let failed = match opening {
            Some(opening) => match opening.await {
                Ok(()) => return,
                Err(e) => Some(e),
            },
            None => None,
        };
        let window = match cx.update(|cx| cx.active_window().or_else(|| cx.windows().first().copied())) {
            Some(window) => window,
            None => match cx.update(|cx| home(shell, cx)).await {
                Ok(window) => window,
                Err(e) => return tracing::error!("fenêtre d'accueil : {e}"),
            },
        };
        window
            .update(cx, |_, window, cx| {
                window.activate_window();
                if let Some(e) = failed {
                    crate::ui::dialog::fail(e, window, cx);
                }
            })
            .ok();
    })
    .detach();
}

/// A folder is a project; a file opens in the project that holds it, else its folder becomes the project. One already
/// open is shown.
fn open_path(shell: &Arc<Shell>, path: PathBuf, cx: &mut App) -> Task<Result<(), String>> {
    let shell = shell.clone();
    // Off the interface: the path may be on a network share.
    let real = cx.background_spawn(async move {
        let real = dunce::canonicalize(&path).map_err(|e| format!("{} : {e}", path.display()))?;
        let file = !real.is_dir();
        Ok::<_, String>((real, file))
    });
    cx.spawn(async move |cx| {
        let (path, file) = real.await?;
        let holder = cx.update(|cx| {
            let shown = |dir: &std::path::Path| {
                let benches = cx.try_global::<Benches>()?;
                benches.0.iter().find(|(_, w)| w.upgrade().is_some_and(|w| w.read(cx).project.root == dir)).map(|(h, _)| *h)
            };
            path.ancestors().skip(file as usize).take(if file { usize::MAX } else { 1 }).find_map(shown)
        });
        let window = match holder {
            Some(window) => window,
            None => {
                let root = if file { folder_of(&path)? } else { path.clone() };
                cx.update(|cx| open_project(&shell, root, cx)).await.map_err(|e| e.to_string())?
            }
        };
        window
            .update(cx, |_, window, cx| {
                window.activate_window();
                if file && let Some(bench) = cx.try_global::<Benches>().and_then(|b| b.0.get(&window.window_handle())?.upgrade()) {
                    bench.update(cx, |w, cx| w.open(path, None, window, cx));
                }
            })
            .map_err(|e| e.to_string())
    })
}

/// The folder that becomes the project of a file opened outside any.
fn folder_of(file: &std::path::Path) -> Result<PathBuf, String> {
    let whole = || absinthe_i18n::tr!("rs.app.projects.is_at_the_root_of", a0 = file.display());
    file.parent().filter(|p| p.parent().is_some()).map(PathBuf::from).ok_or_else(whole)
}

/// Opens the project's window; the task ends once the window exists (closing another one before would quit the app).
pub fn open_project(shell: &Arc<Shell>, root: PathBuf, cx: &mut App) -> Task<Result<AnyWindowHandle>> {
    let project = shell.open_project(root);
    let opening = open(cx, move |window, cx| {
        window.set_window_title(&format!("{} — Absinthe", project.name));
        cx.new(|cx| Workbench::new(project, window, cx))
    });
    cx.spawn(async move |_| opening.await.map(|(window, _)| window))
}

/// A new window of `root` showing only the tab `moved` (« Détacher dans une nouvelle fenêtre »).
pub fn open_moved(shell: &Arc<Shell>, root: PathBuf, moved: crate::workbench::detach::Moved, cx: &mut App) {
    let project = shell.open_project(root);
    open(cx, move |window, cx| {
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

/// A recent project picked from a project's window: asks whether it takes that window or gets its own.
pub fn ask_where(shell: Arc<Shell>, path: String, name: String, window: &mut Window, cx: &mut App) {
    let asked = confirm(
        Confirm { title: tr!("rs.app.windows.open_where", name = name.as_str()).to_string(), confirm_label: tr!("home.this_window").into(), alt_label: Some(tr!("home.new_window").into()), primary: true, ..Default::default() },
        window,
        cx,
    );
    let here = window.window_handle();
    window
        .spawn(cx, async move |cx| {
            let closing = match asked.await {
                Ok(Answer::Yes) => Some(here),
                Ok(Answer::Alt) => None,
                _ => return,
            };
            cx.update(|window, cx| open_recent(&shell, path, closing, window, cx)).ok();
        })
        .detach();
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

#[cfg(test)]
mod tests {
    use super::folder_of;
    use std::path::Path;

    #[test]
    fn a_whole_drive_never_becomes_a_project() {
        let root = Path::new(if cfg!(windows) { "C:\\" } else { "/" });
        assert!(folder_of(&root.join("a.txt")).is_err());
        assert_eq!(folder_of(&root.join("p").join("a.txt")).unwrap(), root.join("p"));
    }
}
