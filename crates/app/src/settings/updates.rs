//! « Mises à jour » (`UpdatesPanel.tsx`): version, channel, automatic check, and the steps of an update.
use std::sync::Arc;

use absinthe_core::settings::UpdateChannel;
use gpui_kit::component::{v_flex, ActiveTheme as _};
use gpui_kit::*;

use super::{current, row, section, update};
use crate::shell::Shell;
use crate::ui::{button, segment, segmented, switch, Variant};

pub struct Updates {
    shell: Arc<Shell>,
}

impl Updates {
    pub fn new(shell: Arc<Shell>) -> Self {
        Self { shell }
    }
}

impl Render for Updates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = current(&self.shell, cx);
        let muted = cx.theme().muted_foreground;
        let channel = segmented(cx).children([(UpdateChannel::Stable, "Stable"), (UpdateChannel::Beta, absinthe_i18n::tr!("updatesPanel.beta"))].map(|(c, label)| {
            segment(SharedString::from(format!("update-channel-{c:?}")), label, s.update_channel == c, cx).on_click(cx.listener(move |this, _, _, cx| update(&this.shell, |s| s.update_channel = c, cx)))
        }));
        let auto = s.update_auto_check;
        // shortcut: the updater (check, download, install, « Au prochain démarrage ») is not in the GPUI app yet: the
        // button is inert, the last check is « jamais » and the state stays « à jour » (Tauri's state before any check).
        let check = button("update-check", absinthe_i18n::tr!("updatesPanel.check_now"), Variant::Secondary, true, cx);
        v_flex()
            .child(section("Absinthe", true, cx))
            .child(row(
                format!("Version {}", env!("CARGO_PKG_VERSION")),
                Some(absinthe_i18n::tr!("updatesPanel.publisher_seoloon_last_check", last = absinthe_i18n::tr!("updatesPanel.never")).into()),
                check,
                true,
                cx,
            ))
            .child(row(absinthe_i18n::tr!("updatesPanel.channel"), Some(absinthe_i18n::tr!("updatesPanel.beta_also_receives_trial_versions").into()), channel, false, cx))
            .child(row(
                absinthe_i18n::tr!("updatesPanel.check_automatically"),
                Some(absinthe_i18n::tr!("updatesPanel.once_a_day_60_s").into()),
                div().h(px(31.)).child(switch("update-auto", auto, cx).on_click(cx.listener(move |this, _, _, cx| update(&this.shell, |s| s.update_auto_check = !auto, cx)))),
                false,
                cx,
            ))
            .child(div().pt_5().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(absinthe_i18n::tr!("updatesPanel.absinthe_is_up_to_date")))
    }
}
