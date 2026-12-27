//! Where a canvas with `zoom` is looked at: a drawing's point `d` shows at `x, y` + `d` × the scale.

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Zoom {
    pub x: f32,
    pub y: f32,
    k: f32,
    /// The drawing's size it was fitted for: another one is fitted again.
    pub fitted: (f32, f32),
}

impl Zoom {
    pub fn scale(self) -> f32 {
        if self.k > 0. { self.k } else { 1. }
    }

    /// The whole drawing, centred, never enlarged.
    pub fn fit(drawing: (f32, f32), frame: (f32, f32)) -> Self {
        let k = (frame.0 / drawing.0).min(frame.1 / drawing.1).clamp(0.1, 1.);
        Self { x: (frame.0 - drawing.0 * k) / 2., y: ((frame.1 - drawing.1 * k) / 2.).max(0.), k, fitted: drawing }
    }

    /// `turned` pixels of wheel, positive away from the user: the point under `cursor` stays there.
    pub fn wheel(self, turned: f32, cursor: (f32, f32)) -> Self {
        let k = (self.scale() * (turned.clamp(-160., 160.) * 0.003).exp()).clamp(0.1, 4.);
        let (dx, dy) = self.drawing(cursor);
        Self { x: cursor.0 - dx * k, y: cursor.1 - dy * k, k, ..self }
    }

    pub fn pan(self, x: f32, y: f32) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self }
    }

    /// The drawing's point shown at `seen`.
    pub fn drawing(self, seen: (f32, f32)) -> (f32, f32) {
        ((seen.0 - self.x) / self.scale(), (seen.1 - self.y) / self.scale())
    }
}

#[cfg(test)]
mod tests {
    use super::Zoom;

    #[test]
    fn fits_then_zooms_about_the_cursor() {
        let fitted = Zoom::fit((2000., 500.), (1000., 500.));
        assert_eq!((fitted.scale(), fitted.x, fitted.y), (0.5, 0., 125.));
        let closer = fitted.wheel(100., (300., 200.));
        assert!(closer.scale() > 0.5);
        let (before, after) = (fitted.drawing((300., 200.)), closer.drawing((300., 200.)));
        assert!((before.0 - after.0).abs() < 0.01 && (before.1 - after.1).abs() < 0.01);
        assert_eq!(Zoom::fit((10., 10.), (100., 100.)).scale(), 1.);
    }
}
