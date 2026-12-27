//! The IDE's updates, as the windows see them (`shell/update.rs` holds the state): the periodic check, and « Redémarrer
//! pour mettre à jour » with the same safeguards as closing a project.
use std::sync::Arc;
use std::time::Duration;

use absinthe_i18n::tr;
use futures::StreamExt as _;
use gpui_kit::*;

use crate::shell::{update::Phase, Shell};
use crate::ui::dialog::{confirm, Answer, Confirm};
use crate::workbench::{Benches, Offer, Workbench};

/// At startup: every window follows the update's state, an installation asked for « Au prochain démarrage » runs, and
/// the channel is asked once a day (the only automatic network access, never during the first minute).
pub fn start(shell: &Arc<Shell>, cx: &mut App) {
    let at_start = shell.update_setup();
    // The modules, against those this version ships: told in the first project window.
    let modules = shell.clone();
    let checked = shell.spawn(async move { tokio::task::spawn_blocking(move || modules.check_modules_after_update()).await.unwrap_or_default() });
    cx.spawn(async move |cx| {
        let Some(notes) = checked.await.filter(|n| !n.is_empty()) else { return };
        loop {
            cx.background_executor().timer(Duration::from_secs(4)).await;
            if let Some(w) = cx.update(|cx| benches(cx).into_iter().next()) {
                return w.update(cx, |w, cx| notes.into_iter().for_each(|n| w.notice("Modules".into(), n, cx)));
            }
        }
    })
    .detach();
    let mut changed = shell.update_changed();
    cx.spawn(async move |cx| {
        while changed.next().await.is_some() {
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    let mut downloads = shell.downloads_changed();
    cx.spawn(async move |cx| {
        while downloads.next().await.is_some() {
            cx.update(|cx| cx.refresh_windows());
        }
    })
    .detach();
    if at_start {
        // The version is checked and verified again; anything that closing would lose leaves it ready, for the user to start.
        let shell = shell.clone();
        cx.spawn(async move |cx| {
            if shell.update_check(false).await.is_err() || !matches!(shell.update_state().phase, Phase::Ready { .. }) {
                return;
            }
            if cx.update(|cx| risk(&shell, cx)).await.is_empty()
                && let Err(e) = leave(&shell, cx).await
            {
                tracing::warn!("installation au démarrage : {e}");
            }
        })
        .detach();
    }
    // A development build has nothing to update, unless a test server is given.
    if cfg!(debug_assertions) && std::env::var_os("ABSINTHE_UPDATE_BASE_URL").is_none() {
        return;
    }
    let shell = shell.clone();
    cx.spawn(async move |cx| {
        let timer = |s| cx.background_executor().timer(Duration::from_secs(s));
        timer(60).await;
        loop {
            let mut wait = 24 * 3600;
            if cx.update(|cx| crate::settings::current(&shell, cx)).update_auto_check {
                // A failed check (offline at that moment) is tried again within the hour, not the next day.
                if shell.update_check(false).await.is_err() {
                    wait = 3600;
                }
                // The plugins at the same moment (no index added: no request).
                match shell.plugins_browse().await {
                    Some(Ok(found)) if !found.updates.is_empty() => cx.update(|cx| {
                        let text = tr!("pluginHost.update_s_available_settings_plugins", payload = found.updates.len());
                        for w in benches(cx) {
                            w.update(cx, |w, cx| w.ask_notice("Plugins".into(), text.clone(), Offer::Updates, cx));
                        }
                    }),
                    Some(Err(e)) => tracing::warn!("mises à jour des plugins : {e}"),
                    _ => {}
                }
            }
            timer(wait).await;
        }
    })
    .detach();
}

fn benches(cx: &App) -> Vec<Entity<Workbench>> {
    cx.try_global::<Benches>().into_iter().flat_map(|b| b.0.values()).filter_map(|w| w.upgrade()).collect()
}

/// What quitting would lose, in every window: unsaved files, commands running in the terminals, and what `running` names.
fn risk(shell: &Arc<Shell>, cx: &mut App) -> impl std::future::Future<Output = Vec<String>> + use<> {
    let windows = benches(cx);
    let mut dirty: Vec<String> = windows.iter().flat_map(|w| w.read(cx).unsaved_in_project(cx)).map(|name| tr!("openProject.not_saved", d = name)).collect();
    dirty.sort();
    // A file open in two windows of its project.
    dirty.dedup();
    let names = crate::terminal::open_terminals(cx);
    let (terminals, ids) = (shell.terminals.clone(), names.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    // Reads the process table: off the interface.
    let busy = cx.background_spawn(async move { if ids.is_empty() { Vec::new() } else { terminals.running_children(&ids) } });
    let running = shell.running();
    async move {
        let busy = busy.await;
        dirty.extend(names.into_iter().filter(|(id, _)| busy.contains(id)).map(|(_, name)| name));
        dirty.extend(running.await);
        dirty
    }
}

/// Saves the layouts, starts the installer and quits; the windows ask nothing more.
async fn leave(shell: &Arc<Shell>, cx: &mut AsyncApp) -> Result<(), String> {
    cx.update(|cx| benches(cx).iter().for_each(|w| w.read(cx).save_layout(cx)));
    if shell.update_install().await? {
        cx.update(|cx| if cfg!(target_os = "macos") { cx.restart() } else { cx.quit() });
    }
    Ok(())
}

/// « Quitter » (macOS): asks in the window in front when quitting would lose something, then leaves nothing running.
#[cfg(target_os = "macos")]
pub fn quit(shell: Arc<Shell>, cx: &mut App) {
    let risk = risk(&shell, cx);
    cx.spawn(async move |cx| {
        let risk = risk.await;
        let ask_in = cx.update(|cx| cx.active_window().or_else(|| cx.windows().first().copied()));
        if let (false, Some(w)) = (risk.is_empty(), ask_in) {
            let c = Confirm { title: tr!("workbench.quit_absinthe_anyway").into(), body: Some(risk.join("\n")), confirm_label: tr!("rs.menu.quit", name = "Absinthe").into(), ..Default::default() };
            let asked = w.update(cx, |_, window, cx| {
                window.activate_window();
                confirm(c, window, cx)
            });
            let Ok(asked) = asked else { return };
            if asked.await != Ok(Answer::Yes) {
                return;
            }
        }
        cx.update(|cx| benches(cx).iter().for_each(|w| w.read(cx).save_layout(cx)));
        shell.stop_all().await;
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// « Restart » of a notice: asks first when closing would lose something.
pub fn restart(shell: Arc<Shell>, window: &mut Window, cx: &mut App) {
    let risk = risk(&shell, cx);
    window
        .spawn(cx, async move |cx| {
            let risk = risk.await;
            if !risk.is_empty() {
                let c = Confirm { title: tr!("rs.app.notice.restart").into(), body: Some(risk.join("\n")), confirm_label: tr!("updatesPanel.restart_anyway").into(), ..Default::default() };
                let Ok(asked) = cx.update(|window, cx| confirm(c, window, cx)) else { return };
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
            }
            cx.update(|_, cx| benches(cx).iter().for_each(|w| w.read(cx).save_layout(cx))).ok();
            shell.stop_all().await;
            cx.update(|_, cx| cx.restart()).ok();
        })
        .detach();
}

/// « Redémarrer pour mettre à jour » (`useInstallUpdate`): asks first when closing would lose something.
pub fn install(shell: Arc<Shell>, window: &mut Window, cx: &mut App) {
    let risk = risk(&shell, cx);
    window
        .spawn(cx, async move |cx| {
            let risk = risk.await;
            if !risk.is_empty() {
                let c = Confirm { title: tr!("updatesPanel.restart_to_update").into(), body: Some(risk.join("\n")), confirm_label: tr!("updatesPanel.restart_anyway").into(), ..Default::default() };
                let Ok(asked) = cx.update(|window, cx| confirm(c, window, cx)) else { return };
                if asked.await != Ok(Answer::Yes) {
                    return;
                }
            }
            if let Err(e) = leave(&shell, cx).await {
                let c = Confirm { title: tr!("updatesPanel.installation_failed").into(), body: Some(e), confirm_label: tr!("updatesPanel.close").into(), primary: true, ..Default::default() };
                cx.update(|window, cx| drop(confirm(c, window, cx))).ok();
            }
        })
        .detach();
}
