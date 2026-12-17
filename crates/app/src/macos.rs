//! What only macOS asks of an app: the user's `PATH`, the menu bar with a quit that loses nothing, what the Finder opens.
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_i18n::tr;
use futures::channel::mpsc::{unbounded, UnboundedReceiver};
use gpui_kit::component::input as gi;
use gpui_kit::*;

use crate::shell::Shell;

actions!(absinthe_app, [About, Hide, HideOthers, ShowAll, Quit, Fullscreen, Minimize, Zoom]);

/// An app opened from the Finder only gets `/usr/bin:/bin:…`: rustc, node, git… of the user are in their shell's `PATH`.
pub fn adopt_login_path() {
    use std::process::{Command, Stdio};
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/zsh".into());
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // `-i`: .zshrc too (nvm, cargo). `printenv`: the same in fish.
        let _ = tx.send(Command::new(shell).args(["-ilc", "/usr/bin/printenv PATH"]).stdin(Stdio::null()).stderr(Stdio::null()).output());
    });
    // A shell profile that waits for something must not keep the app from opening.
    let Ok(Ok(out)) = rx.recv_timeout(std::time::Duration::from_secs(3)) else { return };
    // The last line: a profile may print before it.
    if let Some(path) = String::from_utf8_lossy(&out.stdout).lines().last().filter(|l| l.starts_with('/')) {
        // SAFETY: called first in `main`; the thread above has sent its result and does nothing more.
        unsafe { std::env::set_var("PATH", path) };
    }
}

/// What the Finder sends (« Ouvrir avec », a drop on the icon) and `absinthe:` links (as paths, `link.rs`), from now on;
/// a click on the Dock without a window opens the home.
pub fn opened(app: &Application, shell: &Arc<Shell>) -> UnboundedReceiver<PathBuf> {
    let (tx, rx) = unbounded();
    app.on_open_urls(move |urls| {
        let asked = |u: &String| match crate::link::is_link(u) {
            true => Some(PathBuf::from(u)),
            false => reqwest::Url::parse(u).ok()?.to_file_path().ok(),
        };
        for path in urls.iter().filter_map(asked) {
            let _ = tx.unbounded_send(path);
        }
    });
    let shell = shell.clone();
    app.on_reopen(move |cx| {
        if cx.windows().is_empty() {
            crate::windows::open_asked(&shell, None, cx);
        }
    });
    rx
}

/// What the menus do.
pub fn install(shell: &Arc<Shell>, cx: &mut App) {
    cx.on_action(|_: &About, _| {
        if let Some(main) = objc2::MainThreadMarker::new() {
            objc2_app_kit::NSApplication::sharedApplication(main).orderFrontStandardAboutPanel(None);
        }
    });
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Fullscreen, cx| front(cx, |w| w.toggle_fullscreen()));
    cx.on_action(|_: &Minimize, cx| front(cx, |w| w.minimize_window()));
    cx.on_action(|_: &Zoom, cx| front(cx, |w| w.zoom_window()));
    let shell = shell.clone();
    cx.on_action(move |_: &Quit, cx| {
        let shell = shell.clone();
        cx.defer(move |cx| crate::updates::quit(shell, cx));
    });
}

/// Runs `f` on the window in front, once the key or click that asked for it is over (it holds the window).
fn front(cx: &mut App, f: impl FnOnce(&mut Window) + 'static) {
    cx.defer(move |cx| {
        if let Some(w) = cx.active_window() {
            w.update(cx, |_, window, _| f(window)).ok();
        }
    });
}

/// The menu bar and its keys, in the app's language. « Quitter » is our own: the system's `terminate:` asks nothing.
/// No « Fermer la fenêtre »: Cmd+W closes the active tab.
pub fn menus(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-ctrl-f", Fullscreen, None),
    ]);
    const NAME: &str = "Absinthe";
    let menu = |name: &str, items| Menu { name: name.to_string().into(), items, disabled: false };
    cx.set_menus([
        menu(
            NAME,
            vec![
                MenuItem::action(tr!("rs.app.menu.about", name = NAME), About),
                MenuItem::separator(),
                MenuItem::os_submenu(tr!("rs.app.menu.services"), SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action(tr!("rs.app.menu.hide", name = NAME), Hide),
                MenuItem::action(tr!("rs.app.menu.hide_others"), HideOthers),
                MenuItem::action(tr!("rs.app.menu.show_all"), ShowAll),
                MenuItem::separator(),
                MenuItem::action(tr!("rs.menu.quit", name = NAME), Quit),
            ],
        ),
        menu(
            tr!("rs.app.quit.edit"),
            vec![
                MenuItem::os_action(tr!("keybindings.undo"), gi::Undo, OsAction::Undo),
                MenuItem::os_action(tr!("keybindings.redo"), gi::Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action(tr!("keymap.cut"), gi::Cut, OsAction::Cut),
                MenuItem::os_action(tr!("keymap.copy"), gi::Copy, OsAction::Copy),
                MenuItem::os_action(tr!("keymap.paste"), gi::Paste, OsAction::Paste),
                MenuItem::os_action(tr!("keymap.select_all"), gi::SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(tr!("rs.app.quit.view"), vec![MenuItem::action(tr!("rs.app.menu.fullscreen"), Fullscreen)]),
        menu(
            tr!("rs.app.quit.window"),
            vec![MenuItem::action(tr!("titleRow.minimize"), Minimize), MenuItem::action(tr!("titleRow.maximize"), Zoom)],
        ),
    ]);
}
