//! The cscl-ui primitives the Tauri app is built from (`@coresys/cscl-ui`, `ui/src/lib`), drawn with GPUI: same sizes, radii,
//! colors and states, so a screen ported from a TSX file reads one for one.
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, ActiveTheme as _, Icon};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::style;

pub mod dialog;
pub mod menu;

/// A Lucide icon at `size` px (the Tauri app's `size={…} strokeWidth={1.75}`).
pub fn icon(name: IconName, size: f32) -> Icon {
    Icon::new(name).size(px(size))
}

/// A keycap (`Kbd`): 20 px high, 5 px inside, mono 11 px, a 2 px bottom border.
pub fn kbd(key: impl Into<SharedString>, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .h_5()
        .min_w_5()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_b_2()
        .border_color(theme.border)
        .bg(style::tokens(cx).surface_raised)
        .px(px(5.))
        .font_family("JetBrains Mono")
        .text_size(px(11.))
        .line_height(px(11.))
        .text_color(theme.muted_foreground)
        .child(key.into())
}

/// A shortcut's label as keycaps, 3 px apart (`Keys`): « Ctrl+K » → `Ctrl` `K`.
pub fn keys(label: &str, cx: &App) -> Div {
    h_flex().flex_shrink_0().gap(px(3.)).children(label.split('+').map(|k| kbd(k.to_string(), cx)))
}

/// The tooltip of the Tauri app: the label, then the shortcut in the muted color.
pub fn tip(label: impl Into<SharedString>, shortcut: Option<impl Into<SharedString>>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let label: SharedString = label.into();
    let shortcut: Option<SharedString> = shortcut.map(Into::into);
    move |window, cx| {
        let (label, shortcut) = (label.clone(), shortcut.clone());
        Tooltip::element(move |_, cx| {
            h_flex().gap_2().child(label.clone()).when_some(shortcut.clone(), |s, k| s.child(div().text_color(cx.theme().muted_foreground).child(k)))
        })
        .build(window, cx)
    }
}

/// `IconButton` ghost: `size` px square, 8 px radius, the icon muted, the hover tint.
pub fn icon_button(id: impl Into<ElementId>, name: IconName, size: f32, icon_size: f32, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let hover = theme.list_hover;
    let fg = theme.foreground;
    div()
        .id(id)
        .flex()
        .flex_shrink_0()
        .size(px(size))
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .text_color(theme.muted_foreground)
        .hover(move |s| s.bg(hover).text_color(fg))
        .child(icon(name, icon_size))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Primary,
    Secondary,
    Ghost,
    Destructive,
    Warning,
}

/// `Button`: `sm` is 32 px high, 12 px inside, 12 px text; `md` 36 px, 16 px inside, 14 px text. Medium weight, 8 px radius.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, variant: Variant, small: bool, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let t = style::tokens(cx);
    let base = h_flex()
        .id(id)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap_2()
        .whitespace_nowrap()
        .rounded(px(8.))
        .font_weight(FontWeight::MEDIUM)
        .map(|s| if small { s.h_8().px_3().text_size(px(12.)) } else { s.h_9().px_4().text_size(px(14.)) })
        .child(label.into());
    let (hover_bg, fg) = (theme.list_hover, theme.foreground);
    match variant {
        Variant::Primary => {
            let (bg, hover) = (theme.primary, theme.primary_hover);
            base.bg(bg).text_color(theme.title_bar).hover(move |s| s.bg(hover))
        }
        Variant::Secondary => base.border_1().border_color(theme.border).bg(t.surface_raised).text_color(fg).hover(move |s| s.bg(hover_bg)),
        Variant::Ghost => base.text_color(theme.muted_foreground).hover(move |s| s.bg(hover_bg).text_color(fg)),
        Variant::Destructive => {
            let d = theme.danger;
            base.border_1().border_color(d.opacity(0.4)).bg(d.opacity(0.1)).text_color(d).hover(move |s| s.bg(d.opacity(0.2)))
        }
        Variant::Warning => {
            let w = t.accent_2;
            base.border_1().border_color(w.opacity(0.4)).bg(t.accent_2_muted).text_color(w).hover(move |s| s.bg(w.opacity(0.2)))
        }
    }
}

/// The thin rule between groups of a bar (20 × 1 px vertical, or `len` × 1 px).
pub fn rule_h(len: f32, cx: &App) -> Div {
    div().flex_shrink_0().h(px(1.)).w(px(len)).bg(cx.theme().border)
}

pub fn rule_v(len: f32, cx: &App) -> Div {
    div().flex_shrink_0().w(px(1.)).h(px(len)).bg(cx.theme().border)
}

/// A count on an icon (activity bar): 14 px high pill, 9 px semibold text on `color`, top right.
pub fn badge_dot(n: usize, color: Hsla, cx: &App) -> Div {
    let text = if n > 99 { "99+".to_string() } else { n.to_string() };
    h_flex()
        .absolute()
        .top(px(3.))
        .right(px(3.))
        .h(px(14.))
        .min_w(px(14.))
        .px(px(3.))
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color)
        .text_size(px(9.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(cx.theme().title_bar)
        .child(text)
}
