//! A plugin's `chart`, drawn by the library's charts in the app's colors.

use absinthe_plugins::view::{ChartKind, Series};
use gpui_kit::component::{
    ActiveTheme as _,
    chart::{AreaChart, BarChart, PieChart},
    h_flex, v_flex,
};
use gpui_kit::*;

/// What series and slices take, in order: told apart in the dark and the light theme.
const PALETTE: [&str; 8] = ["accent", "#3b82f6", "#d97706", "#a855f7", "#ef4444", "#0d9488", "#db2777", "#64748b"];

fn series_color(i: usize, own: Option<&str>) -> &str {
    own.unwrap_or(PALETTE[i % PALETTE.len()])
}

/// `v` on an axis or in a tooltip: two decimals (four under 1), none to spare, the language's mark.
fn amount(v: f64, french: bool) -> String {
    let places = if v.abs() < 1. { 4 } else { 2 };
    let s = format!("{v:.places$}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    let s = if s == "-0" { "0" } else { s };
    if french { s.replace('.', ",") } else { s.to_string() }
}

/// A bar's place is its rank: two bars may carry the same label.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Band(usize, SharedString);

impl From<Band> for SharedString {
    fn from(b: Band) -> Self {
        b.1
    }
}

/// `color`: a name as the plugin writes it, told in the theme's colors.
#[allow(clippy::too_many_arguments)]
pub(super) fn chart(kind: ChartKind, labels: &[String], series: &[Series], height: Option<f32>, description: Option<&str>, key: SharedString, color: impl Fn(&str) -> Option<Hsla>, cx: &App) -> Div {
    let french = absinthe_i18n::language() == "fr";
    let theme = cx.theme();
    let slices = matches!(kind, ChartKind::Pie | ChartKind::Donut);
    let tint = |i: usize, own: Option<&str>| color(series_color(i, own)).unwrap_or(theme.primary);
    let spoken: SharedString = match description {
        Some(d) => d.to_string().into(),
        None => series.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ").into(),
    };
    let id = ElementId::Name(key);
    // About ten labels under the axis, however many there are.
    let every = labels.len().div_ceil(10).max(1);
    // Nothing to draw is an empty box of the chart's size.
    let drawn: Option<AnyElement> = match kind {
        _ if labels.is_empty() || series.is_empty() => None,
        ChartKind::Line | ChartKind::Area => {
            let values: Vec<Vec<f64>> = series.iter().map(|s| s.values.clone()).collect();
            let data = labels.iter().enumerate().map(|(i, label)| (SharedString::from(label.clone()), values.iter().map(|v| v.get(i).copied().unwrap_or(0.)).collect::<Vec<f64>>()));
            let mut chart = AreaChart::new(data)
                .id(id)
                .accessibility_label(spoken)
                .x(|d: &(SharedString, Vec<f64>)| d.0.clone())
                .y_axis(true)
                .y_tick_format(move |v| amount(v, french))
                .tooltip_value(move |_, _, v| amount(v, french).into())
                .tick_margin(every);
            for (i, one) in series.iter().enumerate() {
                let stroke = tint(i, one.color.as_deref());
                // A line is an area that fills nothing: the library's line chart takes one series.
                let fill = if kind == ChartKind::Area { stroke.opacity(0.18) } else { stroke.opacity(0.) };
                chart = chart.y(move |d| d.1[i]).stroke(stroke).fill(fill).linear().name(one.name.clone());
            }
            Some(chart.into_any_element())
        }
        ChartKind::Bar => {
            let one = &series[0];
            let fill = tint(0, one.color.as_deref());
            let data: Vec<(Band, f64)> = labels.iter().zip(&one.values).enumerate().map(|(i, (l, v))| (Band(i, l.clone().into()), *v)).collect();
            Some(
                BarChart::new(data)
                    .id(id)
                    .accessibility_label(spoken)
                    .band(|d: &(Band, f64)| d.0.clone())
                    .value(|d| d.1)
                    .name(one.name.clone())
                    .fill(move |_, _, _, _| fill)
                    .value_axis(true)
                    .value_tick_format(move |v| amount(v, french))
                    .tooltip_value(move |_, v| amount(v, french).into())
                    .tick_margin(every)
                    .into_any_element(),
            )
        }
        ChartKind::Pie | ChartKind::Donut => {
            let one = &series[0];
            let data: Vec<(SharedString, f32, Hsla)> = labels.iter().zip(&one.values).enumerate().map(|(i, (l, v))| (l.clone().into(), *v as f32, tint(i, None))).collect();
            (data.iter().any(|d| d.1 > 0.)).then(|| {
                let pie = PieChart::new(data)
                    .id(id)
                    .accessibility_label(spoken)
                    .value(|d: &(SharedString, f32, Hsla)| d.1)
                    .color(|d| d.2)
                    .tooltip_name(|d| d.0.clone())
                    .tooltip_value(move |_, v, _| amount(v as f64, french).into());
                if kind == ChartKind::Donut { pie.inner_radius_ratio(0.6) } else { pie }.into_any_element()
            })
        }
    };
    let names: Vec<(&str, Option<&str>)> = if slices { labels.iter().map(|l| (l.as_str(), None)).collect() } else { series.iter().map(|s| (s.name.as_str(), s.color.as_deref())).collect() };
    let legend = (drawn.is_some() && (slices || names.len() > 1)).then(|| {
        h_flex().flex_wrap().gap_x_3().gap_y_1().text_size(px(11.)).text_color(theme.muted_foreground).children(names.into_iter().enumerate().map(|(i, (name, own))| {
            h_flex().gap_1().items_center().child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(tint(i, own))).child(name.to_string())
        }))
    });
    v_flex().w_full().flex_shrink_0().gap_2().child(div().w_full().h(px(height.unwrap_or(200.))).children(drawn)).children(legend)
}

#[cfg(test)]
mod tests {
    use super::{amount, series_color};

    #[test]
    fn a_number_is_written_short_in_the_language() {
        assert_eq!(amount(3., false), "3");
        assert_eq!(amount(0.1 + 0.2, false), "0.3");
        assert_eq!(amount(-1234.5678, false), "-1234.57");
        assert_eq!(amount(0.0042, true), "0,0042");
        assert_eq!(amount(-0.000001, false), "0");
        assert_eq!(amount(2.5, true), "2,5");
    }

    #[test]
    fn each_series_has_a_color() {
        assert_eq!(series_color(0, None), "accent");
        assert_eq!(series_color(1, Some("danger")), "danger");
        assert_ne!(series_color(1, None), series_color(2, None));
        // Slices go on past the palette.
        assert_eq!(series_color(8, None), series_color(0, None));
    }
}
