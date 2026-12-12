//! AbsintheIDE: its windows, drawn with GPUI over the core crates. Opens the folder or file given as argument, else the home window.
// No console window behind the installed app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Callbacks, view state and events are written out where they are used.
#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::large_enum_variant, clippy::wrong_self_convention)]

mod logs;
mod agents;
mod db;
mod debug;
mod lsp_actions;
mod commands;
mod conflicts;
mod editor;
mod icons;
mod media;
mod explorer;
mod help;
mod home;
mod home_dialogs;
mod instance;
mod output;
mod keymap;
mod palette;
mod plugins;
#[cfg(target_os = "macos")]
mod macos;
mod problems;
mod replace;
mod search_panel;
mod secrets;
mod servers;
mod settings;
mod shell;
mod ssh;
mod status;
mod style;
mod ui;
mod updates;
mod welcome;
mod term_complete;
mod terminal;
mod windows;
mod zoom;
mod workbench;

use std::path::PathBuf;

fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ABSINTHE_DATA_DIR") {
        return dir.into();
    }
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        home.join(if cfg!(target_os = "macos") { "Library/Application Support" } else { ".local/share" })
    });
    base.join(absinthe_core::migrate::IDENTIFIER)
}

/// The data of the identifier before `com.seoloon.absinthe`, copied once (never moved), before anything reads the folder.
/// Not for another folder (`ABSINTHE_DATA_DIR`): a verification run must not see the user's data.
fn adopt_old_data(data: &std::path::Path) -> Option<String> {
    if std::env::var_os("ABSINTHE_DATA_DIR").is_some() {
        return None;
    }
    match absinthe_core::migrate::migrate_data_dir(&absinthe_core::migrate::old_dir_of(data), data) {
        Ok(Some(r)) => Some(format!("données de {} copiées ({} fichiers, {} échecs)", r.from.display(), r.copied, r.failed.len())),
        Ok(None) => None,
        Err(e) => Some(format!("migration des données de {} impossible : {e}", data.display())),
    }
}

/// The design: its fonts (Sora, JetBrains Mono: SIL OFL, `assets/fonts`) and its colors (`assets/themes`, from the jet 01 tokens), dark
/// or light as the settings say. The system font drew `(` and `)` as `*` and `+`.
fn design(theme: absinthe_core::settings::Theme, cx: &mut gpui_kit::App) {
    let files: [&'static [u8]; 5] = [
        include_bytes!("../assets/fonts/Sora-Regular.ttf"),
        include_bytes!("../assets/fonts/Sora-Medium.ttf"),
        include_bytes!("../assets/fonts/Sora-SemiBold.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
        include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf"),
    ];
    // Without the fonts, or the theme file, the library's own look stays.
    if cx.text_system().add_fonts(files.into_iter().map(std::borrow::Cow::Borrowed).collect()).is_err() {
        return;
    }
    apply_theme(theme, cx);
}

/// The dark or light colors (`Réglages › Thème`, « Système » follows the computer), applied to every window.
pub fn apply_theme(theme: absinthe_core::settings::Theme, cx: &mut gpui_kit::App) {
    use gpui_kit::component::{Theme, ThemeConfig, ThemeSet};
    let Ok(set) = serde_json::from_str::<ThemeSet>(include_str!("../assets/themes/absinthe.json")) else { return };
    let dark = match theme {
        absinthe_core::settings::Theme::Dark => true,
        absinthe_core::settings::Theme::Light => false,
        absinthe_core::settings::Theme::System => !matches!(cx.window_appearance(), gpui_kit::WindowAppearance::Light),
    };
    let Some(mut config) = set.themes.into_iter().find(|t: &ThemeConfig| t.mode.is_dark() == dark) else { return };
    // A plugin's theme (`applyPluginTheme`): each cscl-ui color it sets replaces that color wherever the design uses it.
    let tokens = cx.try_global::<style::PluginTheme>().map(|t| t.0.clone()).unwrap_or_default();
    if !tokens.is_empty() {
        let mut colors = serde_json::to_value(&config.colors).unwrap_or_default();
        if let Some(map) = colors.as_object_mut() {
            for value in map.values_mut() {
                let Some(v) = value.as_str().map(str::to_lowercase) else { continue };
                let found = style::DEFAULTS.iter().find_map(|(name, d, l)| {
                    let default = if dark { d } else { l };
                    let alpha = v.strip_prefix(default)?;
                    tokens.get(*name).filter(|t| style::hex(t).is_some()).map(|t| format!("{t}{alpha}"))
                });
                if let Some(f) = found {
                    *value = f.into();
                }
            }
        }
        if let Ok(c) = serde_json::from_value(colors) {
            config.colors = c;
        }
    }
    Theme::update(cx, |t| {
        t.apply_config(&std::rc::Rc::new(config));
        // Always shown, thin, in the border color (the design).
        t.scrollbar_mode = gpui_kit::component::scroll::ScrollbarMode::Always;
    });
}

/// `applyPluginTheme`: the colors of the theme chosen in « Réglages › Plugins », if its plugin is active, then the theme again.
pub fn apply_plugin_theme(shell: &shell::Shell, cx: &mut gpui_kit::App) {
    let settings = settings::current(shell, cx);
    let merged = shell.plugins_merged(None);
    let tokens = settings.plugin_theme.and_then(|id| merged.themes.iter().find(|t| t.id == id).map(|t| t.tokens.clone())).unwrap_or_default();
    if cx.try_global::<style::PluginTheme>().map(|t| &t.0) == Some(&tokens) {
        return;
    }
    cx.set_global(style::PluginTheme(tokens));
    apply_theme(settings.theme, cx);
    cx.refresh_windows();
}

/// The icons: Tabler's (`icons.rs`) in place of the kit's Lucide ones, which stay for an icon not chosen yet; the brand's
/// sign, split in two shapes so the drop takes the accent.
struct Assets;

/// A Tabler icon drawn with `stroke` (it comes with 2).
fn stroked(svg: &'static [u8], stroke: &str) -> std::borrow::Cow<'static, [u8]> {
    if stroke == "2" {
        return svg.into();
    }
    String::from_utf8_lossy(svg).replace("stroke-width=\"2\"", &format!("stroke-width=\"{stroke}\"")).into_bytes().into()
}

impl gpui_kit::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        // As the design draws Lucide: a 1.75 stroke; `icons-2/` keeps 2 (window buttons), `icons-3/` 3 (cscl-ui's check).
        fn base(n: &str) -> &str {
            n.strip_suffix(".svg").unwrap_or(n)
        }
        let tabler = match path.split_once('/') {
            Some(("icons", n)) => icons::for_lucide(base(n)).map(|s| stroked(s, "1.75")),
            Some(("icons-2", n)) => icons::for_lucide(base(n)).map(|s| stroked(s, "2")),
            Some(("icons-3", n)) => icons::for_lucide(base(n)).map(|s| stroked(s, "3")),
            Some(("brand", n)) => icons::for_brand(base(n)).map(|s| stroked(s, "1.75")),
            Some(("tabler", n)) => icons::tabler(base(n)).map(|s| stroked(s, "1.75")),
            Some(("plugin-icons", n)) => plugins::plugin_icon_svg(base(n)).map(Into::into),
            _ => None,
        };
        if let Some(svg) = tabler {
            return Ok(Some(svg));
        }
        match path {
            "brand/mark-lines.svg" => Ok(Some(include_bytes!("../assets/brand/mark-lines.svg").as_slice().into())),
            "brand/mark-drop.svg" => Ok(Some(include_bytes!("../assets/brand/mark-drop.svg").as_slice().into())),
            "brand/wordmark-text.svg" => Ok(Some(include_bytes!("../assets/brand/wordmark-text.svg").as_slice().into())),
            "brand/wordmark-drop.svg" => Ok(Some(include_bytes!("../assets/brand/wordmark-drop.svg").as_slice().into())),
            "brand/breakpoint.svg" => Ok(Some(include_bytes!("../assets/brand/breakpoint.svg").as_slice().into())),
            "brand/breakpoint-unverified.svg" => Ok(Some(include_bytes!("../assets/brand/breakpoint-unverified.svg").as_slice().into())),
            "brand/breakpoint-condition.svg" => Ok(Some(include_bytes!("../assets/brand/breakpoint-condition.svg").as_slice().into())),
            "brand/debug-here.svg" => Ok(Some(include_bytes!("../assets/brand/debug-here.svg").as_slice().into())),
            // Lucide as the design draws it: a 1.75 stroke; `icons-2/` keeps the original 2 (window buttons).
            // `icons-3/`: the heavy stroke of cscl-ui's check (`strokeWidth: 3`).
            _ if path.starts_with("icons-3/") => Ok(gpui_kit::assets::AllAssets
                .load(&path.replacen("icons-3/", "icons/", 1))?
                .map(|svg| String::from_utf8_lossy(&svg).replace("stroke-width=\"2\"", "stroke-width=\"3\"").into_bytes().into())),
            _ => match path.strip_prefix("icons-2/") {
                Some(name) => gpui_kit::assets::AllAssets.load(&format!("icons/{name}")),
                None => Ok(gpui_kit::assets::AllAssets.load(path)?.map(|svg| match path.starts_with("icons/") {
                    true => String::from_utf8_lossy(&svg).replace("stroke-width=\"2\"", "stroke-width=\"1.75\"").into_bytes().into(),
                    false => svg,
                })),
            },
        }
    }

    fn list(&self, path: &str) -> gpui_kit::Result<Vec<gpui_kit::SharedString>> {
        gpui_kit::assets::AllAssets.list(path)
    }
}

/// Every key binding: the panels' own keys, then the shortcuts with the user's (`keybindings.json`). Run again when
/// that file changes (`keymap::reload`).
pub fn bind_all(cx: &mut gpui_kit::App) {
    editor::bind_keys(cx);
    workbench::diff_panel::bind_keys(cx);
    workbench::history_bind_keys(cx);
    workbench::bind_keys(cx);
    palette::bind_keys(cx);
    home::bind_keys(cx);
    ui::menu::bind_keys(cx);
    ui::dialog::bind_keys(cx);
    ui::modal::bind_keys(cx);
    ui::picker::bind_keys(cx);
    explorer::bind_keys(cx);
    db::bind_keys(cx);
    search_panel::bind_keys(cx);
    keymap::bind(cx);
    // Last: the menus show the keys in use.
    #[cfg(target_os = "macos")]
    macos::menus(cx);
}

fn main() {
    // First: changing the environment is only sound while there is no other thread.
    #[cfg(target_os = "macos")]
    macos::adopt_login_path();
    let data = data_dir();
    let adopted = adopt_old_data(&data);
    let path = std::env::args_os().nth(1).map(|p| std::path::absolute(&p).unwrap_or_else(|_| p.into()));
    if !instance::claim(&data, path.as_deref()) {
        return;
    }
    let shell = shell::Shell::new(data);
    let settings = shell.store.load_settings();
    logs::init(shell.store.data_dir().join("logs"), &settings.log_level);
    if let Some(report) = adopted {
        tracing::warn!("{report}");
    }
    absinthe_i18n::set_language(&settings.language);
    // gpui-component's own words (the editor's search, its menus) follow the app's language.
    gpui_kit::component::set_locale(absinthe_i18n::language());
    let app = gpui_kit::application().with_assets(Assets);
    #[cfg(target_os = "macos")]
    let mut opened = macos::opened(&app, &shell);
    app.run(move |cx| {
        gpui_kit::init(cx);
        design(settings.theme, cx);
        apply_plugin_theme(&shell, cx);
        keymap::read_user(shell.store.data_dir());
        bind_all(cx);
        keymap::watch(shell.store.data_dir().to_path_buf(), cx);
        workbench::group::install(cx);
        workbench::tab_menu::install(cx);
        workbench::init(cx);
        updates::start(&shell, cx);
        // Closing the last window quits, except on macOS (the core's rule).
        if absinthe_core::app::quits_when_no_window(absinthe_core::app::Platform::current()) {
            let shell = shell.clone();
            cx.on_window_closed(move |cx, _| {
                if cx.windows().is_empty() {
                    // The IDE started meanwhile is on its own: this one stops what it ran, then ends.
                    #[cfg(windows)]
                    instance::release();
                    let stopped = shell.stop_all();
                    cx.spawn(async move |cx| {
                        stopped.await;
                        cx.update(|cx| cx.quit());
                    })
                    .detach();
                }
            })
            .detach();
        }
        #[cfg(windows)]
        zoom::set(settings.ui_scale, cx);
        instance::listen(&shell, cx);
        #[cfg(target_os = "macos")]
        {
            use futures::StreamExt as _;
            macos::install(&shell, cx);
            // Started by « Ouvrir avec »: its files are already here, in place of the home.
            let asked: Vec<PathBuf> = std::iter::from_fn(|| opened.try_recv().ok()).collect();
            let started = !asked.is_empty();
            asked.into_iter().for_each(|p| windows::open_asked(&shell, Some(p), cx));
            let later = shell.clone();
            cx.spawn(async move |cx| {
                while let Some(p) = opened.next().await {
                    cx.update(|cx| windows::open_asked(&later, Some(p), cx));
                }
            })
            .detach();
            if started {
                return;
            }
        }
        windows::open_asked(&shell, path, cx);
    });
}
