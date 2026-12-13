//! The styles of a [`crate::Div`], named as GPUI's methods are.
use serde::{Deserialize, Serialize};

/// Pixels (`240`), or `"full"`, or a share of the parent (`"50%"`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Length {
    Px(f32),
    Relative(String),
}

impl From<f32> for Length {
    fn from(px: f32) -> Self {
        Length::Px(px)
    }
}

impl From<&str> for Length {
    fn from(s: &str) -> Self {
        Length::Relative(s.into())
    }
}

macro_rules! style {
    ($($(#[$doc:meta])* $field:ident: $type:ty,)*) => {
        /// Every field is optional: what is left out keeps the element's default. Colors are a theme's (`background`,
        /// `surface`, `hover`, `border`, `foreground`, `muted`, `accent`, `on-accent`, `danger`, `success`, `warning`)
        /// or `#rrggbb` / `#rrggbbaa`.
        #[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
        #[serde(deny_unknown_fields)]
        pub struct Style {
            $($(#[$doc])* #[serde(default, skip_serializing_if = "Option::is_none")] pub $field: Option<$type>,)*
        }
    };
}

style! {
    /// `row` or `column` (the default).
    direction: String,
    wrap: bool,
    /// Its share of the space left (GPUI's `flex_1` is 1).
    grow: f32,
    shrink: bool,
    gap: f32,
    padding: f32,
    padding_x: f32,
    padding_y: f32,
    margin: f32,
    margin_x: f32,
    margin_y: f32,
    width: Length,
    height: Length,
    min_width: Length,
    min_height: Length,
    max_width: Length,
    max_height: Length,
    /// Columns of a grid; children then fill them in order.
    columns: u16,
    /// `start`, `center`, `end`, `stretch`.
    align: String,
    /// `start`, `center`, `end`, `between`, `around`.
    justify: String,
    bg: String,
    color: String,
    border: f32,
    border_color: String,
    radius: f32,
    shadow: bool,
    opacity: f32,
    font_size: f32,
    line_height: f32,
    /// 100 to 900.
    weight: f32,
    mono: bool,
    italic: bool,
    underline: bool,
    strikethrough: bool,
    /// One line, cut with an ellipsis.
    truncate: bool,
    /// `scroll` or `hidden`.
    overflow: String,
    /// `absolute`: placed by `top` and `left` in its parent.
    position: String,
    top: f32,
    left: f32,
    right: f32,
    bottom: f32,
    /// `pointer`, `text`, `grab`.
    cursor: String,
}

impl Style {
    pub fn is_empty(&self) -> bool {
        *self == Style::default()
    }
}

macro_rules! setters {
    ($($name:ident($($arg:ident: $type:ty),*) => $field:ident = $value:expr;)*) => {
        $(fn $name(mut self $(, $arg: $type)*) -> Self {
            self.style_mut().$field = Some($value);
            self
        })*
    };
}

/// GPUI's way of styling, for a [`crate::Div`] and for the style it takes on hover.
pub trait Styled: Sized {
    fn style_mut(&mut self) -> &mut Style;

    setters! {
        flex_row() => direction = "row".into();
        flex_col() => direction = "column".into();
        flex_wrap() => wrap = true;
        flex_1() => grow = 1.;
        flex_none() => shrink = false;
        gap(v: f32) => gap = v;
        p(v: f32) => padding = v;
        px(v: f32) => padding_x = v;
        py(v: f32) => padding_y = v;
        m(v: f32) => margin = v;
        mx(v: f32) => margin_x = v;
        my(v: f32) => margin_y = v;
        w(v: impl Into<Length>) => width = v.into();
        h(v: impl Into<Length>) => height = v.into();
        w_full() => width = "full".into();
        h_full() => height = "full".into();
        min_w(v: impl Into<Length>) => min_width = v.into();
        min_h(v: impl Into<Length>) => min_height = v.into();
        max_w(v: impl Into<Length>) => max_width = v.into();
        max_h(v: impl Into<Length>) => max_height = v.into();
        grid_cols(v: u16) => columns = v;
        items_start() => align = "start".into();
        items_center() => align = "center".into();
        items_end() => align = "end".into();
        justify_center() => justify = "center".into();
        justify_end() => justify = "end".into();
        justify_between() => justify = "between".into();
        bg(v: &str) => bg = v.into();
        text_color(v: &str) => color = v.into();
        border_1() => border = 1.;
        border_color(v: &str) => border_color = v.into();
        rounded(v: f32) => radius = v;
        shadow() => shadow = true;
        opacity(v: f32) => opacity = v;
        text_size(v: f32) => font_size = v;
        line_height(v: f32) => line_height = v;
        font_semibold() => weight = 600.;
        font_bold() => weight = 700.;
        font_mono() => mono = true;
        italic() => italic = true;
        underline() => underline = true;
        line_through() => strikethrough = true;
        truncate() => truncate = true;
        overflow_scroll() => overflow = "scroll".into();
        overflow_hidden() => overflow = "hidden".into();
        absolute() => position = "absolute".into();
        top(v: f32) => top = v;
        left(v: f32) => left = v;
        right(v: f32) => right = v;
        bottom(v: f32) => bottom = v;
        cursor_pointer() => cursor = "pointer".into();
    }

    fn size_full(self) -> Self {
        self.w_full().h_full()
    }
}

impl Styled for Style {
    fn style_mut(&mut self) -> &mut Style {
        self
    }
}

impl Styled for crate::Div {
    fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }
}
