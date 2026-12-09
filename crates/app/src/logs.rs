//! The IDE's logs and crash reports (conception phase 6 §7, `src-tauri/src/logs.rs`): `<data>/logs`, rotated, 7 files
//! and 50 MB at most; a panic leaves `crash-<date>.txt` for the next launch. Nothing is ever sent anywhere.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use absinthe_core::logging::{crash_report, tail, RotatingLog};
use tracing::Level;
use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::Layer as _;

/// 0 errors, 1 warnings, 2 information, 3 debug.
static LEVEL: AtomicU8 = AtomicU8::new(2);
static DIR: OnceLock<PathBuf> = OnceLock::new();

fn rank(level: &str) -> u8 {
    match level {
        "error" => 0,
        "warn" => 1,
        "debug" => 3,
        _ => 2,
    }
}

/// « Réglages › Journal »; `ABSINTHE_LOG` wins over the setting.
pub fn set_level(level: &str) {
    let level = std::env::var("ABSINTHE_LOG").unwrap_or_else(|_| level.into());
    LEVEL.store(rank(&level), Ordering::Relaxed);
}

/// Before anything else logs: the files, and the report a panic leaves behind.
pub fn init(dir: PathBuf, level: &str) {
    set_level(level);
    let _ = DIR.set(dir.clone());
    let writer = Mutex::new(RotatingLog::new(dir.clone(), 7, 50 * 1024 * 1024));
    let filter = tracing_subscriber::filter::dynamic_filter_fn(|m, _| {
        let rank = match *m.level() {
            Level::ERROR => 0,
            Level::WARN => 1,
            Level::INFO => 2,
            _ => 3,
        };
        // Libraries speak only of their problems.
        rank <= if m.target().starts_with("absinthe") { LEVEL.load(Ordering::Relaxed) } else { 1 }
    });
    let file = tracing_subscriber::fmt::layer().with_ansi(false).with_writer(writer).with_filter(filter);
    let _ = tracing_subscriber::registry().with(file).try_init();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // The trace first: `crash_report` reads the log, which must not be locked by this thread.
        let trace = std::backtrace::Backtrace::force_capture().to_string();
        let _ = crash_report(&dir, &info.to_string(), &trace, env!("CARGO_PKG_VERSION"));
        previous(info);
    }));
}

pub fn dir() -> Option<PathBuf> {
    DIR.get().cloned()
}

/// « Sortie › Absinthe »: the last 500 lines.
pub fn read() -> String {
    dir().map(|d| tail(&d, 500)).unwrap_or_default()
}

/// « Ouvrir le dossier des journaux » (`logs_open_folder`).
pub fn open_folder(cx: &mut gpui_kit::App) {
    if let Some(dir) = dir() {
        let _ = std::fs::create_dir_all(&dir);
        cx.open_with_system(&dir);
    }
}

fn crashes() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("crash-")) && p.extension().is_some_and(|e| e == "txt"))
        .collect();
    all.sort();
    all
}

/// The last crash not yet acknowledged: its file's name and text.
pub fn last_crash() -> Option<(String, String)> {
    let all = crashes();
    let file = all.last()?;
    if file.with_extension("seen").exists() {
        return None;
    }
    Some((file.file_name()?.to_string_lossy().into_owned(), std::fs::read_to_string(file).ok()?))
}

/// « Ignorer »: said once.
pub fn dismiss_crash() {
    if let Some(file) = crashes().last() {
        let _ = std::fs::write(file.with_extension("seen"), "");
    }
}

/// « Voir le rapport »: the report's file name, its text in a scrolling box (`max-h-96`), « Fermer ».
pub fn show_report(file: String, text: String, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    use crate::ui::{button, modal, Variant};
    use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
    use gpui_kit::*;

    struct Report {
        file: String,
        text: String,
        scroll: ScrollHandle,
    }
    impl Render for Report {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            v_flex()
                .p_6()
                .gap_3()
                .child(div().text_size(px(16.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).child(self.file.clone()))
                .child(
                    div()
                        .id("crash-text")
                        .max_h(px(384.))
                        .overflow_y_scroll()
                        .track_scroll(&self.scroll)
                        .font_family("JetBrains Mono")
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(cx.theme().muted_foreground)
                        .child(self.text.clone()),
                )
                .child(h_flex().justify_end().child(button("crash-close", absinthe_i18n::tr!("crashBanner.close"), Variant::Primary, false, cx).on_click(|_, window, cx| modal::close(window, cx))))
        }
    }
    let view = cx.new(|_| Report { file, text, scroll: ScrollHandle::new() });
    modal::open(view.into(), 640., 16., window, cx);
}
