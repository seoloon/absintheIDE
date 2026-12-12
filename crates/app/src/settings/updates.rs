//! « Mises à jour » (`UpdatesPanel.tsx`): version, channel, automatic check, release notes, and the three steps (check,
//! download, install). Nothing is downloaded without a click.
use std::sync::Arc;

use absinthe_core::settings::UpdateChannel;
use absinthe_i18n::tr;
use gpui_kit::base::text::TextView;
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{current, row, section, update};
use crate::shell::{update::Phase, Shell};
use crate::ui::{button, segment, segmented, switch, Variant};

pub struct Updates {
    shell: Arc<Shell>,
    /// « Au prochain démarrage » was chosen here.
    later: bool,
}

impl Updates {
    pub fn new(shell: Arc<Shell>) -> Self {
        Self { shell, later: false }
    }

    /// « Relancer l'installation »: checked, downloaded again if it is not kept, then installed.
    fn again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shell = self.shell.clone();
        window
            .spawn(cx, async move |cx| {
                if shell.update_check(true).await.is_ok() && shell.update_download().await.is_ok() {
                    cx.update(|window, cx| crate::updates::install(shell, window, cx)).ok();
                }
            })
            .detach();
    }

    /// Under the settings: what the update is at.
    fn step(&self, phase: Phase, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = cx.theme().clone();
        let muted = |text: String| div().text_size(px(12.)).line_height(px(16.)).text_color(theme.muted_foreground).child(text);
        let said = |text: String| div().text_size(px(13.)).line_height(px(20.)).child(text);
        let shell = self.shell.clone();
        // The running checks and downloads go on when their future is dropped (`Shell::spawn`).
        let check = move |_: &ClickEvent, _: &mut Window, _: &mut App| drop(shell.update_check(true));
        Some(match phase {
            Phase::Checking => muted(tr!("updatesPanel.checking").into()).into_any_element(),
            Phase::Idle => muted(tr!("updatesPanel.absinthe_is_up_to_date").into()).into_any_element(),
            Phase::Installing { .. } => return None,
            Phase::Error { message } => h_flex()
                .flex_wrap()
                .gap_1()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(theme.danger)
                .child(format!("{} {message}", tr!("updatesPanel.failed")))
                .child(div().id("update-retry").cursor_pointer().underline().child(tr!("updatesPanel.retry")).on_click(check))
                .into_any_element(),
            Phase::Incomplete { version } => v_flex()
                .items_start()
                .gap_2()
                .child(said(format!("{} {version} {}", tr!("updatesPanel.the_update_to"), tr!("updatesPanel.did_not_complete_your_data"))))
                .child(button("update-again", tr!("updatesPanel.run_the_installation_again"), Variant::Primary, true, cx).on_click(cx.listener(|this, _, window, cx| this.again(window, cx))))
                .into_any_element(),
            Phase::Available { version, notes } => {
                let shell = self.shell.clone();
                let md = notes.filter(|n| !n.is_empty()).map(|n| {
                    div().id("update-notes").w_full().max_h(px(288.)).overflow_y_scroll().rounded(px(8.)).border_1().border_color(theme.border).p_3().text_size(px(12.5)).child(TextView::markdown("update-notes-text", n).style(crate::help::markdown_style(cx)).selectable(true).text_size(px(12.5)))
                });
                v_flex()
                    .items_start()
                    .gap_3()
                    .child(said(format!("{} {version} {}", tr!("updatesPanel.version"), tr!("updatesPanel.available"))))
                    .children(md)
                    .child(button("update-download", tr!("updatesPanel.download"), Variant::Primary, true, cx).on_click(move |_, _, _| drop(shell.update_download())))
                    .into_any_element()
            }
            Phase::Downloading { version, done, total } => {
                let size = |bytes: u64| tr!("updatesPanel.mb", value = super::general::decimal((bytes as f64 / 1e5).round() / 10.));
                let of = total.map(|t| tr!("updatesPanel.of", value = size(t))).unwrap_or_default();
                v_flex()
                    .gap_3()
                    .child(said(format!("{} {version} {}", tr!("updatesPanel.version"), tr!("updatesPanel.available"))))
                    .child(muted(format!("{} {}{of}", tr!("updatesPanel.downloading"), size(done))))
                    .into_any_element()
            }
            Phase::Ready { version } => {
                let (shell, later) = (self.shell.clone(), self.later);
                v_flex()
                    .items_start()
                    .gap_3()
                    .child(said(format!("{} {version} {}", tr!("updatesPanel.version"), tr!("updatesPanel.available"))))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .items_center()
                            .gap(px(6.))
                            .child(button("update-install", tr!("updatesPanel.restart_to_update_2"), Variant::Primary, true, cx).on_click(move |_, window, cx| crate::updates::install(shell.clone(), window, cx)))
                            .child(button("update-later", tr!("updatesPanel.at_next_start"), Variant::Secondary, true, cx).when(later, |b| b.opacity(0.5)).when(!later, |b| {
                                b.on_click(cx.listener(|this, _, window, cx| match this.shell.update_at_next_start() {
                                    Ok(()) => {
                                        this.later = true;
                                        cx.notify();
                                    }
                                    Err(e) => crate::ui::dialog::fail(e, window, cx),
                                }))
                            }))
                            .when(later, |s| s.child(muted(tr!("updatesPanel.will_be_installed_at_the").into()))),
                    )
                    .into_any_element()
            }
        })
    }
}

impl Render for Updates {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = current(&self.shell, cx);
        let state = self.shell.update_state();
        let channel = segmented(cx).children([(UpdateChannel::Stable, "Stable"), (UpdateChannel::Beta, tr!("updatesPanel.beta"))].map(|(c, label)| {
            segment(SharedString::from(format!("update-channel-{c:?}")), label, s.update_channel == c, cx).on_click(cx.listener(move |this, _, _, cx| update(&this.shell, |s| s.update_channel = c, cx)))
        }));
        let auto = s.update_auto_check;
        let busy = matches!(state.phase, Phase::Checking | Phase::Downloading { .. } | Phase::Installing { .. });
        let shell = self.shell.clone();
        let check = button("update-check", tr!("updatesPanel.check_now"), Variant::Secondary, true, cx).when(busy, |b| b.opacity(0.5)).when(!busy, |b| b.on_click(move |_, _, _| drop(shell.update_check(true))));
        let last = state.last_check.and_then(|at| jiff::Timestamp::from_second(at).ok()).map_or_else(
            || tr!("updatesPanel.never").to_string(),
            // `toLocaleString(language)`: the local time, as each language writes it.
            |at| at.to_zoned(jiff::tz::TimeZone::system()).strftime(if absinthe_i18n::language() == "fr" { "%d/%m/%Y %H:%M:%S" } else { "%-m/%-d/%Y, %-I:%M:%S %p" }).to_string(),
        );
        v_flex()
            .child(section("Absinthe", true, cx))
            .child(row(format!("Version {}", env!("CARGO_PKG_VERSION")), Some(tr!("updatesPanel.publisher_seoloon_last_check", last = last).into()), check, true, cx))
            .child(row(tr!("updatesPanel.channel"), Some(tr!("updatesPanel.beta_also_receives_trial_versions").into()), channel, false, cx))
            .child(row(
                tr!("updatesPanel.check_automatically"),
                Some(tr!("updatesPanel.once_a_day_60_s").into()),
                div().h(px(31.)).child(switch("update-auto", auto, cx).on_click(cx.listener(move |this, _, _, cx| update(&this.shell, |s| s.update_auto_check = !auto, cx)))),
                false,
                cx,
            ))
            .child(div().pt_5().children(self.step(state.phase, cx)))
    }
}
