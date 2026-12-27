//! The design tokens the kit's theme has no slot for (cscl-ui `tokens.css` and `docs/design/jet-01/tokens/absinthe-theme.css`),
//! dark and light, and the file-type badges.
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{rgb, rgba, App, BoxShadow, Hsla, point, px};
use serde_json::Value;

pub struct Tokens {
    /// `--color-accent-muted`: selected rows, active tools.
    pub accent_muted: Hsla,
    pub git_ignored: Hsla,
    pub accent_2: Hsla,
    pub accent_2_muted: Hsla,
    pub danger_muted: Hsla,
    pub surface_raised: Hsla,
    pub swatch_orange: Hsla,
    pub syntax_type: Hsla,
    pub syntax_function: Hsla,
    pub syntax_keyword: Hsla,
    pub syntax_number: Hsla,
    pub syntax_string: Hsla,
    pub syntax_comment: Hsla,
    pub syntax_macro: Hsla,
    dark: bool,
    /// A plugin's theme colours the window.
    themed: bool,
}

/// The colors a plugin's theme sets (name → `#rrggbb`) and whether it is a dark one (its `kind`); empty and `None` when
/// no plugin theme is chosen.
#[derive(Default)]
pub struct PluginTheme(pub std::collections::BTreeMap<String, String>, pub Option<bool>);

impl gpui_kit::Global for PluginTheme {}

/// The cscl-ui colors a plugin's theme may set, with their dark and light values in `assets/themes/absinthe.json`.
pub const DEFAULTS: &[(&str, &str, &str)] = &[
    ("--color-bg", "#000000", "#fafafa"),
    ("--color-surface", "#0a0a0a", "#ffffff"),
    ("--color-surface-raised", "#141414", "#f9fafb"),
    ("--color-surface-hover", "#121212", "#f3f4f6"),
    ("--color-border", "#1f1f1f", "#e5e7eb"),
    ("--color-text", "#f5f5f5", "#111111"),
    ("--color-text-muted", "#8e8e93", "#6b7280"),
    ("--color-accent", "#b4e061", "#4f7a12"),
    ("--color-accent-muted", "#252c18", "#e3f1cf"),
];

/// The other colors a theme may set, each with its places in a theme of `assets/themes/absinthe.json`. Applied after
/// `DEFAULTS`, so they win. The terminal's (`ANSI`) and the warning, danger and git ones of `Tokens` are read where used.
const PLACES: &[(&str, &[&str])] = &[
    ("--color-on-accent", &["/colors/primary.foreground", "/colors/button.primary.foreground", "/colors/danger.foreground", "/colors/warning.foreground", "/colors/success.foreground", "/colors/info.foreground"]),
    ("--color-input-border", &["/colors/input.border", "/colors/switch.background"]),
    ("--color-selection", &["/colors/selection.background"]),
    ("--color-danger", &["/colors/danger.background", "/highlight/error", "/highlight/error.border", "/highlight/deleted"]),
    ("--color-warning", &["/colors/warning.background", "/highlight/warning", "/highlight/warning.border", "/highlight/modified"]),
    ("--color-success", &["/colors/success.background", "/highlight/created"]),
    ("--color-info", &["/colors/info.background", "/highlight/info", "/highlight/info.border"]),
    ("--color-editor-bg", &["/highlight/editor.background"]),
    ("--color-editor-text", &["/highlight/editor.foreground"]),
    ("--color-editor-active-line", &["/highlight/editor.active_line.background"]),
    ("--color-editor-line-number", &["/highlight/editor.line_number", "/highlight/editor.invisible", "/highlight/predictive"]),
    ("--syntax-keyword", &["/highlight/syntax/keyword/color", "/highlight/syntax/tag/color", "/highlight/syntax/title/color", "/highlight/syntax/variable.special/color"]),
    ("--syntax-function", &["/highlight/syntax/function/color", "/highlight/syntax/link_text/color"]),
    ("--syntax-type", &["/highlight/syntax/type/color", "/highlight/syntax/constructor/color", "/highlight/syntax/enum/color", "/highlight/syntax/variant/color", "/highlight/syntax/link_uri/color"]),
    ("--syntax-string", &["/highlight/syntax/string/color", "/highlight/syntax/string.special/color"]),
    ("--syntax-number", &["/highlight/syntax/number/color", "/highlight/syntax/constant/color", "/highlight/syntax/string.escape/color"]),
    ("--syntax-boolean", &["/highlight/syntax/boolean/color"]),
    ("--syntax-macro", &["/highlight/syntax/attribute/color", "/highlight/syntax/preproc/color", "/highlight/syntax/label/color", "/highlight/syntax/punctuation.special/color"]),
    ("--syntax-comment", &["/highlight/syntax/comment/color", "/highlight/syntax/comment.doc/color"]),
    ("--syntax-operator", &["/highlight/syntax/operator/color", "/highlight/syntax/punctuation/color", "/highlight/syntax/punctuation.bracket/color", "/highlight/syntax/punctuation.delimiter/color"]),
    ("--syntax-property", &["/highlight/syntax/property/color"]),
    ("--syntax-variable", &["/highlight/syntax/variable/color", "/highlight/syntax/primary/color"]),
];

/// The terminal's 16 named colors a theme may set, in xterm's order.
pub const ANSI: [&str; 16] = [
    "--terminal-black", "--terminal-red", "--terminal-green", "--terminal-yellow", "--terminal-blue", "--terminal-magenta", "--terminal-cyan", "--terminal-white",
    "--terminal-bright-black", "--terminal-bright-red", "--terminal-bright-green", "--terminal-bright-yellow", "--terminal-bright-blue", "--terminal-bright-magenta", "--terminal-bright-cyan", "--terminal-bright-white",
];

/// `#rrggbb` or `#rrggbbaa` as a color.
// shortcut: other CSS color forms (`rgb()`, `#rgb`, names) a plugin theme may use are left out; parse them if a theme needs them.
pub fn hex(text: &str) -> Option<Hsla> {
    let h = text.strip_prefix('#').filter(|h| h.len() == 6 || h.len() == 8)?;
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(if h.len() == 6 { rgb(v).into() } else { rgba(v).into() })
}

const ACCENT_SHADES: &[&str] = &["/colors/primary.hover.background", "/colors/primary.active.background", "/colors/button.primary.hover.background", "/colors/button.primary.active.background", "/colors/link.hover", "/colors/link.active"];

/// `#rrggbb` a step lighter on a dark theme, darker on a light one (what the built-in lime does).
fn shade(color: &str, dark: bool) -> Option<String> {
    let v = u32::from_str_radix(color.strip_prefix('#').filter(|h| h.len() == 6)?, 16).ok()?;
    let step = |c: u32| if dark { c + (255 - c) / 5 } else { c * 84 / 100 };
    Some(format!("#{:02x}{:02x}{:02x}", step(v >> 16), step((v >> 8) & 255), step(v & 255)))
}

/// The dark or light theme of `set` (`absinthe.json`'s text) with the colors of a plugin's theme in it.
pub fn theme_json(set: &str, dark: bool, colors: &std::collections::BTreeMap<String, String>) -> Option<Value> {
    let set: Value = serde_json::from_str(set).ok()?;
    let mode = if dark { "dark" } else { "light" };
    let mut theme = set["themes"].as_array()?.iter().find(|t| t["mode"] == mode)?.clone();
    if colors.is_empty() {
        return Some(theme);
    }
    // Each cscl-ui color the theme sets replaces that color wherever the design uses it, its alpha kept.
    fn replace(v: &mut Value, dark: bool, colors: &std::collections::BTreeMap<String, String>) {
        match v {
            Value::Object(o) => o.values_mut().for_each(|v| replace(v, dark, colors)),
            Value::String(s) => {
                let found = DEFAULTS.iter().find_map(|(name, d, l)| {
                    let alpha = s.strip_prefix(if dark { d } else { l })?;
                    colors.get(*name).filter(|c| c.len() == 7 && hex(c).is_some()).map(|c| format!("{c}{alpha}"))
                });
                if let Some(f) = found {
                    *s = f;
                }
            }
            _ => {}
        }
    }
    replace(&mut theme["colors"], dark, colors);
    replace(&mut theme["highlight"], dark, colors);
    // The hover and pressed shades of the accent have no token of their own: they follow it.
    if let Some(shade) = colors.get("--color-accent").and_then(|c| shade(c, dark)) {
        for place in ACCENT_SHADES {
            if let Some(slot) = theme.pointer_mut(place) {
                *slot = shade.clone().into();
            }
        }
    }
    for (name, places) in PLACES {
        let Some(color) = colors.get(*name).filter(|c| hex(c).is_some()) else { continue };
        for place in *places {
            if let Some(slot) = theme.pointer_mut(place) {
                *slot = color.clone().into();
            }
        }
    }
    Some(theme)
}

/// A color of the chosen plugin theme, `None` when it does not set it.
pub fn plugin_color(cx: &App, name: &str) -> Option<Hsla> {
    cx.try_global::<PluginTheme>().and_then(|t| t.0.get(name)).and_then(|v| hex(v))
}

pub fn tokens(cx: &App) -> Tokens {
    let dark = cx.theme().mode.is_dark();
    let c = |d: u32, l: u32| -> Hsla { rgb(if dark { d } else { l }).into() };
    let plugin = |name: &str, or: Hsla| plugin_color(cx, name).unwrap_or(or);
    Tokens {
        accent_muted: plugin("--color-accent-muted", c(0x252c18, 0xe3f1cf)),
        git_ignored: plugin("--color-git-ignored", c(0xb8977a, 0xa4703f)),
        accent_2: plugin("--color-warning", c(0xfbbf24, 0xd97706)),
        accent_2_muted: plugin("--color-warning-muted", c(0x4a3510, 0xfef3c7)),
        danger_muted: plugin("--color-danger-muted", c(0x3f1d1d, 0xfee2e2)),
        surface_raised: plugin("--color-surface-raised", c(0x141414, 0xf9fafb)),
        swatch_orange: c(0xfb923c, 0xfb923c),
        syntax_type: plugin("--syntax-type", c(0x7dd3fc, 0x0369a1)),
        syntax_function: plugin("--syntax-function", c(0xf5d77a, 0xa16207)),
        syntax_keyword: plugin("--syntax-keyword", c(0xc4a7ff, 0x7c3aed)),
        syntax_number: plugin("--syntax-number", c(0xfdba74, 0xc2410c)),
        syntax_string: plugin("--syntax-string", c(0xa7e08a, 0x3f6212)),
        syntax_comment: plugin("--syntax-comment", c(0x6e6e74, 0x6b7280)),
        syntax_macro: plugin("--syntax-macro", c(0xf9a8d4, 0xbe185d)),
        dark,
        themed: cx.try_global::<PluginTheme>().is_some_and(|t| !t.0.is_empty()),
    }
}

impl Tokens {
    /// `--shadow-float`, under the title row's islands and the activity bar.
    pub fn shadow_float(&self) -> Vec<BoxShadow> {
        // The design's dark shadow is made for a black window, where it barely shows: on a theme's coloured
        // background it is a heavy halo.
        let (a, b) = match (self.dark, self.themed) {
            (true, false) => (0.55, 0.65),
            (true, true) => (0.2, 0.22),
            (false, _) => (0.08, 0.12),
        };
        let black = |a: f32| Hsla { h: 0., s: 0., l: 0., a };
        vec![
            BoxShadow { color: black(a), offset: point(px(0.), px(8.)), blur_radius: px(16.), spread_radius: px(-4.), inset: false },
            BoxShadow { color: black(b), offset: point(px(0.), px(24.)), blur_radius: px(48.), spread_radius: px(-12.), inset: false },
        ]
    }
}

/// A file's icon (`file_type`) centered in a box of `width` px; `""`: the box only.
pub fn badge(icon: &'static str, color: Hsla, width: f32) -> gpui_kit::Div {
    use gpui_kit::{IntoElement as _, div, img, px, svg, ParentElement as _, Styled as _};
    let slot = div().w(px(width)).flex_shrink_0().flex().items_center().justify_center();
    if icon.is_empty() {
        return slot;
    }
    // An extension's icon keeps its own colors, unless it asks to be tinted (`currentColor`).
    let id = icon.strip_prefix("plugin-icons/").and_then(|n| n.strip_suffix(".svg"));
    let colored = id.and_then(crate::plugins::plugin_icon_svg).is_some_and(|s| !tinted(s));
    slot.child(match colored {
        true => img(icon).size(px(14.)).flex_shrink_0().into_any_element(),
        false => svg().path(icon).size(px(14.)).flex_shrink_0().text_color(color).into_any_element(),
    })
}

/// Whether an SVG is drawn in the text's color.
fn tinted(svg: &[u8]) -> bool {
    svg.windows(12).any(|w| w.eq_ignore_ascii_case(b"currentColor"))
}

/// The icon before a file name (tree, tabs), a Tabler one (`tabler/<icon>.svg`, for `badge`), and its tint; `None`: the
/// plain file icon.
pub fn file_type(name: &str, t: &Tokens, muted: Hsla, accent: Hsla) -> Option<(&'static str, Hsla)> {
    let lower = name.to_lowercase();
    // By name first: these have no extension, or the dot comes first.
    match lower.as_str() {
        "license" | "licence" | "copying" | "unlicense" | "notice" => return Some(("tabler/license.svg", t.syntax_function)),
        ".gitignore" | ".gitattributes" | ".gitmodules" | ".gitkeep" | ".mailmap" => return Some(("tabler/brand-git.svg", t.syntax_number)),
        "dockerfile" | ".dockerignore" => return Some(("tabler/brand-docker.svg", t.syntax_type)),
        n if n.starts_with("license.") || n.starts_with("licence.") => return Some(("tabler/license.svg", t.syntax_function)),
        n if n == ".env" || n.starts_with(".env.") || n.ends_with(".env") => return Some(("tabler/key.svg", t.syntax_function)),
        "package.json" | "package-lock.json" | ".npmrc" => return Some(("tabler/brand-npm.svg", t.syntax_number)),
        "pnpm-lock.yaml" | "pnpm-workspace.yaml" => return Some(("tabler/brand-pnpm.svg", t.swatch_orange)),
        "yarn.lock" | ".yarnrc" | ".yarnrc.yml" => return Some(("tabler/brand-yarn.svg", t.syntax_type)),
        "cargo.toml" | "cargo.lock" => return Some(("tabler/brand-rust.svg", muted)),
        n if n.starts_with("docker-compose.") || n == "compose.yaml" || n == "compose.yml" => return Some(("tabler/brand-docker.svg", t.syntax_type)),
        n if n.starts_with("vite.config.") => return Some(("tabler/brand-vite.svg", t.syntax_keyword)),
        n if n.starts_with("next.config.") => return Some(("tabler/brand-nextjs.svg", muted)),
        n if n.starts_with("tailwind.config.") => return Some(("tabler/brand-tailwind.svg", t.syntax_type)),
        _ => {}
    }
    let ext = lower.rsplit_once('.')?.1;
    // An extension that draws this kind of file itself comes before the built-in icon.
    if let Some(icon) = crate::plugins::icon_of_ext(ext).filter(|i| i.starts_with("plugin-icons/")) {
        return Some((icon, accent));
    }
    Some(match ext {
        "rs" => ("tabler/brand-rust.svg", t.swatch_orange),
        "ts" | "mts" | "cts" => ("tabler/brand-typescript.svg", t.syntax_type),
        "tsx" => ("tabler/brand-react.svg", t.syntax_type),
        "js" | "mjs" | "cjs" => ("tabler/brand-javascript.svg", t.syntax_function),
        "jsx" => ("tabler/brand-react.svg", t.syntax_function),
        "json" | "jsonc" => ("tabler/json.svg", t.syntax_type),
        "toml" => ("tabler/toml.svg", muted),
        "yaml" | "yml" => ("tabler/file-settings.svg", muted),
        "md" | "mdx" => ("tabler/markdown.svg", muted),
        "css" => ("tabler/brand-css3.svg", t.syntax_keyword),
        "scss" | "sass" => ("tabler/brand-sass.svg", t.syntax_keyword),
        "less" => ("tabler/file-type-css.svg", t.syntax_keyword),
        "html" | "htm" => ("tabler/brand-html5.svg", t.syntax_number),
        "sh" | "bash" | "zsh" | "fish" => ("tabler/terminal-2.svg", t.syntax_function),
        "ps1" | "psm1" | "psd1" => ("tabler/brand-powershell.svg", t.syntax_type),
        "bat" | "cmd" => ("tabler/brand-windows.svg", muted),
        "sql" => ("tabler/file-type-sql.svg", t.syntax_keyword),
        "svg" => ("tabler/file-type-svg.svg", t.syntax_number),
        "png" => ("tabler/file-type-png.svg", t.syntax_number),
        "jpg" | "jpeg" => ("tabler/file-type-jpg.svg", t.syntax_number),
        "bmp" => ("tabler/file-type-bmp.svg", t.syntax_number),
        "gif" | "webp" | "ico" | "icns" | "tif" | "tiff" | "avif" => ("tabler/photo.svg", t.syntax_number),
        "mp4" | "webm" | "mov" | "mkv" | "avi" | "m4v" => ("tabler/movie.svg", t.syntax_number),
        "txt" | "log" => ("tabler/file-type-txt.svg", muted),
        "xml" => ("tabler/file-type-xml.svg", t.syntax_number),
        "csv" => ("tabler/file-type-csv.svg", muted),
        "pdf" => ("tabler/file-type-pdf.svg", t.syntax_number),
        "zip" | "gz" | "tgz" | "tar" | "7z" | "xz" => ("tabler/file-zip.svg", muted),
        "vue" => ("tabler/brand-vue.svg", accent),
        "php" => ("tabler/brand-php.svg", t.syntax_type),
        "py" => ("tabler/brand-python.svg", t.syntax_type),
        "go" => ("tabler/brand-golang.svg", t.syntax_type),
        "svelte" => ("tabler/brand-svelte.svg", t.swatch_orange),
        "astro" => ("tabler/brand-astro.svg", t.swatch_orange),
        "kt" | "kts" => ("tabler/brand-kotlin.svg", t.syntax_keyword),
        "swift" => ("tabler/brand-swift.svg", t.swatch_orange),
        "cpp" | "cc" | "cxx" | "hpp" => ("tabler/brand-cpp.svg", t.syntax_type),
        "cs" => ("tabler/brand-c-sharp.svg", t.syntax_keyword),
        "tf" | "tfvars" => ("tabler/brand-terraform.svg", t.syntax_keyword),
        "lock" => ("tabler/lock.svg", muted),
        "slint" => ("tabler/file-code.svg", accent),
        _ => return crate::plugins::icon_of_ext(ext).map(|icon| (icon, accent)),
    })
}

#[cfg(test)]
mod theme_tests {
    use super::{theme_json, DEFAULTS, PLACES};

    const SET: &str = include_str!("../assets/themes/absinthe.json");

    fn colors(list: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
        list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn every_file_icon_is_one_that_ships() {
        let t = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/style.rs")).unwrap();
        for path in t.split("\"tabler/").skip(1).filter_map(|s| s.split_once(".svg\"")).map(|(n, _)| n).filter(|n| !n.contains(['{', ' '])) {
            assert!(crate::icons::tabler(path).is_some(), "{path}");
        }
    }

    #[test]
    fn only_an_icon_that_asks_for_it_is_tinted() {
        assert!(super::tinted(br#"<svg fill="currentColor"/>"#));
        assert!(!super::tinted(br##"<svg fill="#00ADD8"/>"##));
    }

    #[test]
    fn every_place_exists_and_the_recolored_theme_still_loads() {
        for dark in [true, false] {
            // A distinct color per name, so each one is seen where it lands.
            let all: Vec<(String, String)> = PLACES.iter().enumerate().map(|(i, (name, _))| (name.to_string(), format!("#0000{:02x}", i + 1))).collect();
            let theme = theme_json(SET, dark, &all.iter().cloned().collect()).unwrap();
            for ((name, places), (_, color)) in PLACES.iter().zip(&all) {
                for place in *places {
                    assert_eq!(theme.pointer(place).and_then(|v| v.as_str()), Some(color.as_str()), "{name} {place}");
                }
            }
            assert!(serde_json::from_value::<gpui_kit::component::ThemeConfig>(theme).is_ok());
        }
    }

    #[test]
    fn a_base_color_reaches_the_editor_and_a_precise_one_wins() {
        let surface = DEFAULTS.iter().find(|d| d.0 == "--color-surface").unwrap().1;
        assert_eq!(surface, "#0a0a0a");
        let theme = theme_json(SET, true, &colors(&[("--color-surface", "#1e1e2e"), ("--color-accent", "#cba6f7")])).unwrap();
        assert_eq!(theme["highlight"]["editor.background"], "#1e1e2e");
        assert_eq!(theme["colors"]["selection.background"], "#cba6f740", "the alpha stays");
        let theme = theme_json(SET, true, &colors(&[("--color-surface", "#1e1e2e"), ("--color-editor-bg", "#000001")])).unwrap();
        assert_eq!(theme["highlight"]["editor.background"], "#000001");
        assert_eq!(theme["colors"]["background"], "#1e1e2e");
    }
}

#[cfg(test)]
mod shade_tests {
    #[test]
    fn the_accent_s_shade_is_the_built_in_one() {
        assert_eq!(super::shade("#b4e061", true).as_deref(), Some("#c3e680"));
        assert_eq!(super::shade("#4f7a12", false).as_deref(), Some("#42660f"));
        assert_eq!(super::shade("red", true), None);
    }
}
