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

pub fn tokens(cx: &App) -> Tokens {
    let dark = cx.theme().mode.is_dark();
    let c = |d: u32, l: u32| -> Hsla { rgb(if dark { d } else { l }).into() };
    Tokens {
        accent_muted: c(0x252c18, 0xe3f1cf),
        git_ignored: c(0xb8977a, 0xa4703f),
        accent_2: c(0xfbbf24, 0xd97706),
        accent_2_muted: c(0x4a3510, 0xfef3c7),
        danger_muted: c(0x3f1d1d, 0xfee2e2),
        surface_raised: c(0x141414, 0xf9fafb),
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

/// A file-type badge of `width` px: mono 10 px semibold, centered. JetBrains Mono has no `⚙`: the webview draws it with
/// Segoe UI Symbol (GPUI's fallback was a larger emoji font).
pub fn badge(label: &'static str, color: Hsla, width: f32) -> gpui_kit::Div {
    use gpui_kit::{div, px, FontWeight, ParentElement as _, Styled as _};
    let font = if label.is_ascii() { "JetBrains Mono" } else { "Segoe UI Symbol" };
    div().w(px(width)).flex_shrink_0().text_center().font_family(font).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(color).child(label)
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
