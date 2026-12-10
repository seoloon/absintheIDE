//! The design tokens the kit's theme has no slot for (cscl-ui `tokens.css` and `docs/design/jet-01/tokens/absinthe-theme.css`),
//! dark and light, and the file-type badges of the Tauri app (`ui/src/lib/fileType.ts`).
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{rgb, App, BoxShadow, Hsla, point, px};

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
}

/// The colors a plugin's theme sets (`--color-…` → `#rrggbb`), none when no plugin theme is chosen.
#[derive(Default)]
pub struct PluginTheme(pub std::collections::BTreeMap<String, String>);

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

/// `#rrggbb` as a color.
// shortcut: other CSS color forms (`rgb()`, `#rgb`, names) a plugin theme may use are left out; parse them if a theme needs them.
pub fn hex(text: &str) -> Option<Hsla> {
    let h = text.strip_prefix('#').filter(|h| h.len() == 6)?;
    u32::from_str_radix(h, 16).ok().map(|v| rgb(v).into())
}

pub fn tokens(cx: &App) -> Tokens {
    let dark = cx.theme().mode.is_dark();
    let c = |d: u32, l: u32| -> Hsla { rgb(if dark { d } else { l }).into() };
    let plugin = |name: &str, or: Hsla| cx.try_global::<PluginTheme>().and_then(|t| t.0.get(name)).and_then(|v| hex(v)).unwrap_or(or);
    Tokens {
        accent_muted: plugin("--color-accent-muted", c(0x252c18, 0xe3f1cf)),
        git_ignored: c(0xb8977a, 0xa4703f),
        accent_2: c(0xfbbf24, 0xd97706),
        accent_2_muted: c(0x4a3510, 0xfef3c7),
        danger_muted: c(0x3f1d1d, 0xfee2e2),
        surface_raised: plugin("--color-surface-raised", c(0x141414, 0xf9fafb)),
        swatch_orange: c(0xfb923c, 0xfb923c),
        syntax_type: c(0x7dd3fc, 0x0369a1),
        syntax_function: c(0xf5d77a, 0xa16207),
        syntax_keyword: c(0xc4a7ff, 0x7c3aed),
        syntax_number: c(0xfdba74, 0xc2410c),
        syntax_string: c(0xa7e08a, 0x3f6212),
        syntax_comment: c(0x6e6e74, 0x6b7280),
        syntax_macro: c(0xf9a8d4, 0xbe185d),
        dark,
    }
}

impl Tokens {
    /// `--shadow-card`, under every panel.
    pub fn shadow_card(&self) -> Vec<BoxShadow> {
        let (a, b) = if self.dark { (0.4, 0.5) } else { (0.06, 0.08) };
        let black = |a: f32| Hsla { h: 0., s: 0., l: 0., a };
        vec![
            BoxShadow { color: black(a), offset: point(px(0.), px(1.)), blur_radius: px(2.), spread_radius: px(0.), inset: false },
            BoxShadow { color: black(b), offset: point(px(0.), px(4.)), blur_radius: px(12.), spread_radius: px(-4.), inset: false },
        ]
    }

    /// `--shadow-float`, under the title row's islands and the activity bar.
    pub fn shadow_float(&self) -> Vec<BoxShadow> {
        let (a, b) = if self.dark { (0.55, 0.65) } else { (0.08, 0.12) };
        let black = |a: f32| Hsla { h: 0., s: 0., l: 0., a };
        vec![
            BoxShadow { color: black(a), offset: point(px(0.), px(8.)), blur_radius: px(16.), spread_radius: px(-4.), inset: false },
            BoxShadow { color: black(b), offset: point(px(0.), px(24.)), blur_radius: px(48.), spread_radius: px(-12.), inset: false },
        ]
    }
}

/// A file-type badge of `width` px: mono 10 px semibold, centered; a longer label (`jsx`) overflows on one line, as
/// the webview does with an unbreakable word. JetBrains Mono has no `⚙`: the webview draws it with
/// Segoe UI Symbol (GPUI's fallback was a larger emoji font).
pub fn badge(label: &'static str, color: Hsla, width: f32) -> gpui_kit::Div {
    use gpui_kit::{div, px, FontWeight, ParentElement as _, Styled as _};
    let font = if label.is_ascii() { "JetBrains Mono" } else { "Segoe UI Symbol" };
    // CSS start-aligns a line too long for its box (JetBrains Mono 10 px: 6 px a character).
    let wide = label.chars().count() as f32 * 6. > width;
    let badge = div().w(px(width)).flex_shrink_0().whitespace_nowrap();
    let badge = if wide { badge.text_left() } else { badge.text_center() };
    badge.font_family(font).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(label)
}

/// The badge before a file name (tree, tabs): its short label and color, or none (a plain file icon).
pub fn file_type(name: &str, t: &Tokens, muted: Hsla, accent: Hsla) -> Option<(&'static str, Hsla)> {
    let ext = name.rsplit_once('.')?.1.to_lowercase();
    Some(match ext.as_str() {
        "rs" => ("rs", t.swatch_orange),
        "ts" => ("ts", t.syntax_type),
        "tsx" => ("tsx", t.syntax_type),
        "js" | "mjs" => ("js", t.syntax_function),
        "jsx" => ("jsx", t.syntax_function),
        "json" => ("{}", t.syntax_type),
        "toml" => ("⚙", muted),
        "yaml" | "yml" => ("yml", muted),
        "md" => ("md", muted),
        "css" => ("css", t.syntax_keyword),
        "html" => ("<>", t.syntax_number),
        "slint" => ("sl", accent),
        _ => return None,
    })
}
