//! CPU drawing for layers that never change between frames (backdrop, panel
//! frames, monitor bezel, scanlines). They are painted once per display size
//! into an image and uploaded as a single texture, so each frame only draws
//! what moves. Coordinates are logical (1280x720) and scaled to the output.

use image::{Rgba, RgbaImage};

#[derive(Clone, Copy)]
pub struct Paint(pub u8, pub u8, pub u8, pub u8);

impl Paint {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self(r, g, b, 255)
    }

    pub const fn alpha(self, alpha: u8) -> Self {
        Self(self.0, self.1, self.2, alpha)
    }

    pub fn mix(self, other: Self, t: f32) -> Self {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        Self(
            lerp(self.0, other.0),
            lerp(self.1, other.1),
            lerp(self.2, other.2),
            lerp(self.3, other.3),
        )
    }
}

/// Piecewise linear gradient through (position, color) stops.
pub fn ramp(stops: &[(f32, Paint)], t: f32) -> Paint {
    let t = t.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let ((a, from), (b, to)) = (pair[0], pair[1]);
        if t <= b {
            return from.mix(to, if b > a { (t - a) / (b - a) } else { 1.0 });
        }
    }
    stops.last().map_or(Paint(0, 0, 0, 0), |stop| stop.1)
}

pub struct Bake {
    pub image: RgbaImage,
    pub scale: f32,
}

impl Bake {
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        Self {
            image: RgbaImage::new(
                (width * scale).round().max(1.0) as u32,
                (height * scale).round().max(1.0) as u32,
            ),
            scale,
        }
    }

    fn span(&self, x: f32, y: f32, w: f32, h: f32) -> (u32, u32, u32, u32) {
        let s = self.scale;
        let x0 = (x * s).round().clamp(0.0, self.image.width() as f32) as u32;
        let y0 = (y * s).round().clamp(0.0, self.image.height() as f32) as u32;
        let x1 = ((x + w) * s).round().clamp(0.0, self.image.width() as f32) as u32;
        let y1 = ((y + h) * s).round().clamp(0.0, self.image.height() as f32) as u32;
        (x0, y0, x1, y1)
    }

    #[inline]
    pub fn blend(&mut self, px: u32, py: u32, paint: Paint) {
        if paint.3 == 0 || px >= self.image.width() || py >= self.image.height() {
            return;
        }
        let pixel = self.image.get_pixel_mut(px, py);
        let a = f32::from(paint.3) / 255.0;
        let da = f32::from(pixel.0[3]) / 255.0;
        let out = a + da * (1.0 - a);
        if out <= 0.0 {
            return;
        }
        let channel = |s: u8, d: u8| {
            ((f32::from(s) * a + f32::from(d) * da * (1.0 - a)) / out).round() as u8
        };
        *pixel = Rgba([
            channel(paint.0, pixel.0[0]),
            channel(paint.1, pixel.0[1]),
            channel(paint.2, pixel.0[2]),
            (out * 255.0).round() as u8,
        ]);
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, paint: Paint) {
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        for py in y0..y1 {
            for px in x0..x1 {
                self.blend(px, py, paint);
            }
        }
    }

    /// Rectangle with 45-degree cut corners (pixel-art rounded corners).
    pub fn chamfer(&mut self, x: f32, y: f32, w: f32, h: f32, cut: f32, paint: Paint) {
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        let cut = cut * self.scale;
        for py in y0..y1 {
            let dy = (py as f32 + 0.5 - y0 as f32).min(y1 as f32 - py as f32 - 0.5);
            let inset = (cut - dy).max(0.0).round() as u32;
            for px in (x0 + inset)..x1.saturating_sub(inset) {
                self.blend(px, py, paint);
            }
        }
    }

    pub fn vertical(&mut self, x: f32, y: f32, w: f32, h: f32, stops: &[(f32, Paint)]) {
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        let height = (y1 - y0).max(1) as f32;
        for py in y0..y1 {
            let paint = ramp(stops, (py - y0) as f32 / height);
            for px in x0..x1 {
                self.blend(px, py, paint);
            }
        }
    }

    pub fn horizontal(&mut self, x: f32, y: f32, w: f32, h: f32, stops: &[(f32, Paint)]) {
        let (x0, y0, x1, y1) = self.span(x, y, w, h);
        let width = (x1 - x0).max(1) as f32;
        for px in x0..x1 {
            let paint = ramp(stops, (px - x0) as f32 / width);
            for py in y0..y1 {
                self.blend(px, py, paint);
            }
        }
    }

    /// Outline of `thickness` with a soft neon glow of `radius` on both sides.
    pub fn neon(&mut self, x: f32, y: f32, w: f32, h: f32, thickness: f32, radius: f32, paint: Paint) {
        let s = self.scale;
        let (gx0, gy0, gx1, gy1) = self.span(x - radius, y - radius, w + radius * 2.0, h + radius * 2.0);
        let (left, top, right, bottom) = (x * s, y * s, (x + w) * s, (y + h) * s);
        let half = thickness * s / 2.0;
        let reach = radius * s;
        for py in gy0..gy1 {
            for px in gx0..gx1 {
                let (fx, fy) = (px as f32 + 0.5, py as f32 + 0.5);
                // Distance to the rectangle outline.
                let inside = fx > left && fx < right && fy > top && fy < bottom;
                let dx = (left - fx).max(fx - right).max(0.0);
                let dy = (top - fy).max(fy - bottom).max(0.0);
                let distance = if inside {
                    (fx - left).min(right - fx).min(fy - top).min(bottom - fy)
                } else {
                    dx.hypot(dy)
                };
                let alpha = if distance <= half {
                    1.0
                } else {
                    let t = ((distance - half) / reach).min(1.0);
                    (1.0 - t).powi(3) * 0.55
                };
                if alpha > 0.004 {
                    let core = distance <= half;
                    let color = if core { Paint(255, 255, 255, 255).mix(paint, 0.55) } else { paint };
                    self.blend(px, py, color.alpha((alpha * f32::from(paint.3)) as u8));
                }
            }
        }
    }

    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, paint: impl Fn(f32, f32) -> Paint) {
        let (x0, y0, x1, y1) = self.span(cx - radius, cy - radius, radius * 2.0, radius * 2.0);
        let s = self.scale;
        for py in y0..y1 {
            for px in x0..x1 {
                let dx = (px as f32 + 0.5) / s - cx;
                let dy = (py as f32 + 0.5) / s - cy;
                let distance = dx.hypot(dy);
                if distance <= radius + 0.5 / s {
                    let coverage = ((radius - distance) * s + 0.5).clamp(0.0, 1.0);
                    let color = paint(dx / radius, dy / radius);
                    self.blend(px, py, color.alpha((f32::from(color.3) * coverage) as u8));
                }
            }
        }
    }
}

/// A standalone RGBA image painted by a function of normalized coordinates.
pub fn sprite(width: u32, height: u32, paint: impl Fn(f32, f32) -> Paint) -> RgbaImage {
    RgbaImage::from_fn(width, height, |x, y| {
        let color = paint(
            (x as f32 + 0.5) / width as f32,
            (y as f32 + 0.5) / height as f32,
        );
        Rgba([color.0, color.1, color.2, color.3])
    })
}
