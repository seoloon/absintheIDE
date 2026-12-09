//! `DiagnosticsDialog.tsx`: every file of the bundle, readable and removable, before anything is written. Nothing is
//! sent.
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use absinthe_core::diagnostics::{build_bundle, write_zip, BundleFile, DiagnosticInputs};
use gpui_kit::component::input::{Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::shell::Shell;
use crate::ui::{button, checkbox, modal, Variant};

const ISSUES: &str = "https://github.com/seoloon/absintheIDE/issues/new";

/// The window shows the end of a long file; the zip holds it whole.
const PREVIEW: usize = 100_000;

pub struct Diagnostics {
    files: Option<Vec<BundleFile>>,
    out: HashSet<String>,
    shown: Option<String>,
    note: Entity<TextareaState>,
    status: String,
    scroll: ScrollHandle,
}

/// Opens the dialog in this window (« Paquet de diagnostic » of « Réglages › Journal », the crash banner).
pub fn open(shell: Arc<Shell>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Diagnostics::new(shell, window, cx));
    // The Tauri app's `w-[min(640px,92vw)]` loses to the Modal's `max-w-sm` (384 px, the buttons cut at the bottom): a
    // layout mistake, so the width asked for here.
    modal::open(view.into(), 640., 20., window, cx);
}

impl Diagnostics {
    fn new(shell: Arc<Shell>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let note = cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 8).placeholder(absinthe_i18n::tr!("diagnosticsDialog.problem_description")));
        // `diagnostics_prepare`, in the background: it reads the logs and lists the modules.
        let settings = shell.store.load_settings();
        let servers = shell.server_states().into_iter().map(|(s, state)| format!("{s} : {}", serde_json::to_string(&state).unwrap_or_default())).collect::<Vec<_>>().join("\n");
        let modules: String = shell.modules().iter().map(|m| format!("{} {} : {:?}\n", m.id, m.version.as_deref().unwrap_or("-"), m.source)).collect();
        // shortcut: the plugins' state (running, stopped) is not known to the GPUI app yet; their versions only.
        let plugins: String = absinthe_plugins::store::Store::new(shell.store.data_dir().join("plugins")).list().iter().map(|i| format!("{} {}\n", i.manifest.id, i.manifest.version)).collect();
        let system = absinthe_i18n::tr!(
            "rs.app.diagnostics.absinthe_channel_system_webview_processors",
            version = env!("CARGO_PKG_VERSION"),
            a0 = format!("{:?}", settings.update_channel),
            a1 = std::env::consts::OS,
            a2 = std::env::consts::ARCH,
            webview = "GPUI",
            a3 = std::thread::available_parallelism().map_or(0, |n| n.get())
        );
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
        let user = std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" }).unwrap_or_default();
        let inputs = DiagnosticInputs {
            system,
            extra: vec![("settings.json".into(), serde_json::to_string_pretty(&settings).unwrap_or_default()), ("servers.txt".into(), servers), ("modules.txt".into(), modules), ("plugins.txt".into(), plugins)],
            // shortcut: the GPUI app writes no log files yet; the bundle takes those of `<data>/logs` when there are.
            logs: shell.store.data_dir().join("logs"),
            home,
            user,
        };
        let building = cx.background_executor().spawn(async move { build_bundle(&inputs) });
        cx.spawn(async move |this, cx| {
            let files = building.await;
            this.update(cx, |this, cx| {
                this.files = Some(files);
                cx.notify();
            })
            .ok();
        })
        .detach();
        Self { files: None, out: HashSet::new(), shown: None, note, status: String::new(), scroll: ScrollHandle::new() }
    }

    /// « Enregistrer le zip… »: where the user chooses, the files left checked and the note (redacted all the same).
    fn write(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(files) = &self.files else { return };
        let files: Vec<(String, String)> = files.iter().filter(|f| !self.out.contains(&f.name)).map(|f| (f.name.clone(), f.content.clone())).collect();
        let note = absinthe_core::logging::redact(&self.note.read(cx).value()).into_owned();
        let downloads = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join("Downloads")).unwrap_or_default();
        let name = format!("absinthe-diagnostic-{}.zip", today());
        let picked = cx.prompt_for_new_path(&downloads, Some(&name));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(dest))) = picked.await else { return };
            let written = cx.background_executor().spawn({
                let dest = dest.clone();
                async move { write_zip(&files, &note, &dest) }
            });
            let status = match written.await {
                Ok(()) => absinthe_i18n::tr!("diagnosticsDialog.saved", dest = dest.display().to_string()),
                Err(e) => format!("{} : {e}", dest.display()),
            };
            this.update(cx, |this, cx| {
                this.status = status;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// `new Date().toISOString().slice(0, 10)`: today's UTC date, `YYYY-MM-DD`.
fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    date(secs / 86_400)
}

/// The civil date of a day count since 1970-01-01 (H. Hinnant's `civil_from_days`).
fn date(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + i64::from(m <= 2))
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates() {
        use super::date;
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(11_016), "2000-02-29");
        assert_eq!(date(20_796), "2026-12-09");
    }
}

fn preview(text: &str) -> String {
    let mut start = text.len().saturating_sub(PREVIEW);
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

impl Render for Diagnostics {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let muted = theme.muted_foreground;
        let small = |text: String| div().text_size(px(12.)).line_height(px(16.)).text_color(muted).child(text);
        let rows = self.files.iter().flatten().map(|f| {
            let name = f.name.clone();
            let open = self.shown.as_deref() == Some(f.name.as_str());
            let (toggled, flipped) = (name.clone(), name.clone());
            v_flex()
                .gap_1()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .text_size(px(13.))
                        .child(checkbox(SharedString::from(format!("diag-in-{name}")), !self.out.contains(&name), "", cx).on_click(cx.listener(move |this, _, _, cx| {
                            if !this.out.remove(&toggled) {
                                this.out.insert(toggled.clone());
                            }
                            cx.notify();
                        })))
                        .child(div().min_w_0().flex_1().truncate().child(name.clone()))
                        .child(small(format!("{} {}", f.content.len().div_ceil(1000), absinthe_i18n::tr!("diagnosticsDialog.kb"))))
                        .child(
                            button(SharedString::from(format!("diag-show-{name}")), if open { absinthe_i18n::tr!("diagnosticsDialog.hide") } else { absinthe_i18n::tr!("diagnosticsDialog.show") }, Variant::Secondary, true, cx).on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.shown = if this.shown.as_deref() == Some(flipped.as_str()) { None } else { Some(flipped.clone()) };
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .when(open, |s| {
                    s.child(
                        div()
                            .id(SharedString::from(format!("diag-preview-{name}")))
                            .max_h(px(240.))
                            .overflow_y_scroll()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.border)
                            .p_2()
                            .font_family("JetBrains Mono")
                            .text_size(px(11.))
                            .line_height(px(16.5))
                            .whitespace_normal()
                            .child(preview(&f.content)),
                    )
                })
        });
        let ready = self.files.is_some();
        let max_h = window.viewport_size().height * 0.7;
        div().relative().child(div().id("diagnostics").max_h(max_h).overflow_y_scroll().track_scroll(&self.scroll).child(
            v_flex()
                .gap_3()
                .child(div().text_size(px(15.)).line_height(px(22.5)).font_weight(FontWeight::SEMIBOLD).child(absinthe_i18n::tr!("diagnosticsDialog.diagnostic_bundle")))
                .child(small(absinthe_i18n::tr!("diagnosticsDialog.secrets_and_your_user_name").into()))
                .when(!ready && self.status.is_empty(), |s| s.child(small(absinthe_i18n::tr!("diagnosticsDialog.preparing").into())))
                .children(rows)
                // The small size pads the text 8 px across, 2 px down: with these 6 px, the `p-2` of the TSX.
                .child(div().min_h_16().rounded(px(8.)).border_1().border_color(theme.border).py(px(6.)).text_size(px(13.)).child(Textarea::new(&self.note).appearance(false).small()))
                .when(!self.status.is_empty(), |s| s.child(small(self.status.clone())))
                .child(
                    h_flex()
                        .justify_end()
                        .gap(px(6.))
                        .child(button("diag-issue", absinthe_i18n::tr!("diagnosticsDialog.open_an_issue"), Variant::Secondary, true, cx).on_click(|_, _, cx| cx.open_url(ISSUES)))
                        .child(button("diag-save", absinthe_i18n::tr!("diagnosticsDialog.save_zip"), Variant::Primary, true, cx).when(!ready, |b| b.opacity(0.5)).when(ready, |b| b.on_click(cx.listener(|this, _, window, cx| this.write(window, cx))))),
                ),
        ))
        .child(gpui_kit::component::scroll::Scrollbar::vertical(&self.scroll))
    }
}
