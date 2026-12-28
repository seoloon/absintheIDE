//! The dotted background and its light, which travels under the active column then stops: no frame at rest.
use std::time::Instant;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

const TRIP: f32 = 0.32;

/// The light's place, as fractions of the window.
pub struct Dots {
    from: (f32, f32),
    to: (f32, f32),
    start: Instant,
}

impl Dots {
    pub fn new() -> Self {
        Self { from: (0.125, 0.82), to: (0.125, 0.82), start: Instant::now() }
    }

    pub fn aim(&mut self, to: (f32, f32), cx: &mut Context<Self>) {
        if to != self.to {
            self.from = if cx.reduce_motion() { to } else { self.spot() };
            self.to = to;
            self.start = Instant::now();
            cx.notify();
        }
    }

    fn spot(&self) -> (f32, f32) {
        let e = bezier(0.76, 0.24, (self.start.elapsed().as_secs_f32() / TRIP).min(1.));
        (self.from.0 + (self.to.0 - self.from.0) * e, self.from.1 + (self.to.1 - self.from.1) * e)
    }
}

/// The y of the CSS `cubic-bezier(x1, 0, x2, 1)` at `x`.
fn bezier(x1: f32, x2: f32, x: f32) -> f32 {
    let curve = |t: f32, a: f32, b: f32| 3. * a * t * (1. - t).powi(2) + 3. * b * t * t * (1. - t) + t.powi(3);
    let (mut lo, mut hi) = (0f32, 1f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.;
        if curve(mid, x1, x2) < x { lo = mid } else { hi = mid }
    }
    curve((lo + hi) / 2., 0., 1.)
}

impl Render for Dots {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.from != self.to && self.start.elapsed().as_secs_f32() < TRIP {
            window.request_animation_frame();
        }
        let spot = self.spot();
        let color = cx.theme().foreground;
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                const STEP: f32 = 24.;
                const REACH: f32 = 330.;
                let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                let light = (w * spot.0, h * spot.1);
                let first = |c: f32| c - (c / STEP).floor() * STEP;
                let mut y = first(h / 2.);
                while y < h {
                    let mut x = first(w / 2.);
                    while x < w {
                        let d = ((x - light.0).powi(2) + (y - light.1).powi(2)).sqrt();
                        let alpha = 0.15 + (0.42 - 0.15) * (1. - d / REACH).max(0.);
                        let at = bounds.origin + point(px(x - 1.3), px(y - 1.3));
                        window.paint_quad(fill(Bounds::new(at, size(px(2.6), px(2.6))), color.opacity(alpha)).corner_radii(px(1.3)));
                        x += STEP;
                    }
                    y += STEP;
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// The activity: one leaning stroke (14°) a day, over 246 × 62 px.
pub fn slots(colors: Vec<Hsla>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let lean = 62. * 14f32.to_radians().tan();
            let gap = (f32::from(bounds.size.width) - 16. - 4.) / (colors.len() - 1) as f32;
            for (i, color) in colors.iter().enumerate() {
                let x = 10. + i as f32 * gap;
                let mut path = PathBuilder::stroke(px(4.));
                path.move_to(bounds.origin + point(px(x - lean / 2.), bounds.size.height));
                path.line_to(bounds.origin + point(px(x + lean / 2.), px(0.)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, *color);
                }
            }
        },
    )
    .w_full()
    .h(px(62.))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_easing_keeps_its_ends() {
        assert!(super::bezier(0.76, 0.24, 0.).abs() < 1e-3);
        assert!((super::bezier(0.76, 0.24, 1.) - 1.).abs() < 1e-3);
        assert!((super::bezier(0.76, 0.24, 0.5) - 0.5).abs() < 1e-2);
    }
}
