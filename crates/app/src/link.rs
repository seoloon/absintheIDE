//! `absinthe://` links, from a web page (« Install in Absinthe » on the website). Only `plugins/install/<id>`, and
//! only its id is used: the plugin is looked up in the signed official catalogue and its page shown, never installed
//! without the user's confirmation.
use std::sync::Arc;

use gpui_kit::*;

use crate::shell::Shell;

const SCHEME: &str = "absinthe:";

/// Whether `arg` is an `absinthe:` link (the scheme in any case, RFC 3986), well formed or not.
pub fn is_link(arg: &str) -> bool {
    arg.get(..SCHEME.len()).is_some_and(|s| s.eq_ignore_ascii_case(SCHEME))
}

/// The plugin id of `absinthe://plugins/install/<id>` (a browser may add one `/`); `None` for anything else.
pub fn plugin_to_install(link: &str) -> Option<&str> {
    let id = link.get(SCHEME.len()..).filter(|_| is_link(link))?.strip_prefix("//plugins/install/")?;
    let id = id.strip_suffix('/').unwrap_or(id);
    absinthe_plugins::manifest::is_id(id).then_some(id)
}

/// Shows the plugin's page of the official catalogue in the window in front (a new home window if there is none).
pub fn open(shell: &Arc<Shell>, link: &str, cx: &mut App) {
    let Some(id) = plugin_to_install(link).map(str::to_string) else {
        tracing::warn!("lien ignoré : {link}");
        return crate::windows::open_asked(shell, None, cx);
    };
    tracing::info!("lien : installer {id}");
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        let window = match cx.update(|cx| cx.active_window().or_else(|| cx.windows().first().copied())) {
            Some(window) => window,
            None => match cx.update(|cx| crate::windows::home(shell.clone(), cx)).await {
                Ok(window) => window,
                Err(e) => return tracing::error!("fenêtre d'accueil : {e}"),
            },
        };
        window
            .update(cx, |_, window, cx| {
                window.activate_window();
                let bench = cx.try_global::<crate::workbench::Benches>().and_then(|b| b.0.get(&window.window_handle())?.upgrade());
                let tabs = match bench {
                    Some(bench) => bench.update(cx, |w, cx| w.show_settings(crate::settings::Tab::Plugins, window, cx)),
                    None => crate::settings::SettingsDialog::open(shell, crate::settings::Tab::Plugins, None, window, cx),
                };
                tabs.update(cx, |t, cx| t.show_store(id, cx));
            })
            .ok();
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{is_link, plugin_to_install};

    #[test]
    fn only_a_plugin_install_link_gives_an_id() {
        assert_eq!(plugin_to_install("absinthe://plugins/install/seoloon.notes"), Some("seoloon.notes"));
        assert_eq!(plugin_to_install("ABSINTHE://plugins/install/seoloon.notes/"), Some("seoloon.notes"));
        for bad in [
            "absinthe://plugins/install/",
            "absinthe://plugins/install/seoloon",
            "absinthe://plugins/install/Seoloon.Notes",
            "absinthe://plugins/install/seoloon.notes?index=https://evil",
            "absinthe://plugins/install/seoloon.notes#x",
            "absinthe://plugins/install/seoloon.notes//",
            "absinthe://plugins/install/../seoloon.notes",
            "absinthe://plugins/install/seoloon.notes/extra",
            "absinthe://plugins/install/seoloon%2Enotes",
            "absinthe://plugins/remove/seoloon.notes",
            "absinthe:plugins/install/seoloon.notes",
            "absinthe:/plugins/install/seoloon.notes",
            "https://plugins/install/seoloon.notes",
            "absinth",
            "",
        ] {
            assert_eq!(plugin_to_install(bad), None, "{bad}");
        }
        assert!(is_link("Absinthe:anything") && !is_link("D:\\absinthe") && !is_link("absinth"));
    }
}
