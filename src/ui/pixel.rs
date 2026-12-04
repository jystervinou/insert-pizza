//! Cute, appetizing pixel-art sprites (fruits, treats, star, heart, coin).
//!
//! Each sprite is designed on a 32x32 grid of units as a stack of rounded
//! shapes (signed distance functions), then rendered at a real pixel size:
//! 64x64 (two pixels per unit) for the screen, 32x32 for tiny icons. Light
//! comes from the upper left and every pixel snaps to a hand-picked,
//! hue-shifted color ramp, with nine shading steps, glossy highlights,
//! bounce light, cast shadows between parts and colored outlines: crisp
//! pixel art, always shown with whole-pixel nearest-neighbour scaling.

use image::{Rgba, RgbaImage};
use std::f32::consts::{FRAC_PI_2, PI};

/// Main resolution, and the one for small icons.
pub const SIZE: u32 = 64;
pub const SMALL: u32 = 32;
const UNITS: f32 = 32.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sprite {
    Cherry,
    Strawberry,
    Orange,
    Apple,
    Melon,
    Grapes,
    Banana,
    Lemon,
    Peach,
    Donut,
    Pizza,
    Star,
    Heart,
    Coin,
}

impl Sprite {
    pub const ALL: [Sprite; 14] = [
        Sprite::Cherry,
        Sprite::Strawberry,
        Sprite::Orange,
        Sprite::Apple,
        Sprite::Melon,
        Sprite::Grapes,
        Sprite::Banana,
        Sprite::Lemon,
        Sprite::Peach,
        Sprite::Donut,
        Sprite::Pizza,
        Sprite::Star,
        Sprite::Heart,
        Sprite::Coin,
    ];
    /// The treats floating around the menus.
    pub const TREATS: [Sprite; 11] = [
        Sprite::Cherry,
        Sprite::Strawberry,
        Sprite::Orange,
        Sprite::Apple,
        Sprite::Melon,
        Sprite::Grapes,
        Sprite::Banana,
        Sprite::Lemon,
        Sprite::Peach,
        Sprite::Donut,
        Sprite::Pizza,
    ];

    pub fn index(self) -> usize {
        self as usize
    }
}

pub fn draw(sprite: Sprite, resolution: u32) -> RgbaImage {
    art(sprite).render(resolution).0
}

// Colors ------------------------------------------------------------------------------

type Rgb = [u8; 3];
/// Outline, five shades from dark to light, specular highlight.
type Ramp = [Rgb; 7];

const fn rgb(hex: u32) -> Rgb {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8]
}

const fn ramp(hex: [u32; 7]) -> Ramp {
    let mut out = [[0u8; 3]; 7];
    let mut i = 0;
    while i < 7 {
        out[i] = rgb(hex[i]);
        i += 1;
    }
    out
}

const CHERRY: Ramp = ramp([0x3d0a26, 0x6e0c30, 0xa8143c, 0xd8224a, 0xff4a5e, 0xff8a7e, 0xfff0ea]);
const STRAWBERRY: Ramp = ramp([0x4a0c22, 0x8a1430, 0xc81f38, 0xec3540, 0xff5e4e, 0xff9272, 0xfff2e2]);
const LEAF: Ramp = ramp([0x0e3326, 0x165c37, 0x208a40, 0x3db34a, 0x73d45a, 0xb0ec7a, 0xeaffc0]);
const STEM_GREEN: Ramp = ramp([0x1f2e10, 0x3d5418, 0x5a7a1f, 0x7a9a2c, 0x9cba3f, 0xc4d870, 0xeef8c0]);
const STEM: Ramp = ramp([0x2e1a10, 0x5a3418, 0x82501f, 0xa8702e, 0xc99446, 0xe6bd6e, 0xfff0c8]);
const ORANGE: Ramp = ramp([0x4d1a0c, 0x93330f, 0xd0561a, 0xf57d1f, 0xffa133, 0xffc861, 0xfff3d1]);
const APPLE: Ramp = ramp([0x450c1c, 0x7e1430, 0xbb2038, 0xe3343c, 0xff5e48, 0xff9670, 0xfff2e4]);
const RIPE: Ramp = ramp([0x450c1c, 0x8a3a1c, 0xc46a22, 0xe8962e, 0xffbe4a, 0xffdc80, 0xfff4dc]);
const RIND: Ramp = ramp([0x0b2e1c, 0x145230, 0x1f7a3a, 0x2fa04a, 0x52c25e, 0x8ee07c, 0xd8ffc8]);
const PITH: Ramp = ramp([0x2e5a3a, 0x9ccf9a, 0xbfe6b4, 0xdaf5cc, 0xeefde2, 0xf8fff2, 0xffffff]);
const FLESH: Ramp = ramp([0x4d0a24, 0x9a1238, 0xd61f44, 0xf73a56, 0xff616c, 0xff9494, 0xffe0dc]);
const GRAPE: Ramp = ramp([0x1c0c3a, 0x351866, 0x522596, 0x7136c2, 0x9558e6, 0xbf8cff, 0xf0e4ff]);
const GRAPE_RED: Ramp = ramp([0x260c38, 0x4a1764, 0x6e2290, 0x9233b8, 0xb44fd8, 0xd685f0, 0xf8e4ff]);
const BANANA: Ramp = ramp([0x4a3008, 0x8a5d0c, 0xc48c12, 0xebb51c, 0xffd633, 0xffeb73, 0xfffbd6]);
const BANANA_LIGHT: Ramp = ramp([0x4a3008, 0xb07a10, 0xe0aa1a, 0xffcf2e, 0xffe45a, 0xfff294, 0xfffde6]);
const LEMON: Ramp = ramp([0x3f3a08, 0x7d7210, 0xb9a915, 0xe6d421, 0xfff04a, 0xfffb8a, 0xffffe0]);
const PEACH: Ramp = ramp([0x5a2418, 0xa8492b, 0xe0703a, 0xff9450, 0xffb36b, 0xffd194, 0xfff3e0]);
const PEACH_BLUSH: Ramp = ramp([0x5a1a2a, 0xa3313f, 0xdb4a55, 0xf56a6a, 0xff8f80, 0xffb8a3, 0xfff0e6]);
const DOUGH: Ramp = ramp([0x4a2410, 0x864418, 0xb8682a, 0xd98d42, 0xf0b062, 0xffd28e, 0xfff2d6]);
const ICING: Ramp = ramp([0x5a1a46, 0xa3307a, 0xe0559f, 0xff7ab8, 0xff9fcc, 0xffc8e2, 0xffffff]);
const CHEESE: Ramp = ramp([0x5a3008, 0xa8600c, 0xe0921a, 0xffb82e, 0xffd24a, 0xffe880, 0xfffbe0]);
const PEPPERONI: Ramp = ramp([0x4a0c14, 0x8a1a1e, 0xc02a26, 0xe0442e, 0xf06a44, 0xff9a70, 0xffe0d0]);
const GOLD: Ramp = ramp([0x4d2a06, 0x8f5208, 0xcc7f0c, 0xf0a91a, 0xffcc33, 0xffe873, 0xfffbe0]);
const GOLD_DEEP: Ramp = ramp([0x4d2a06, 0x7a4306, 0xa8650a, 0xcc8612, 0xe6a41f, 0xf5c445, 0xfff0b0]);
const HEART: Ramp = ramp([0x4d0c33, 0x8f1a52, 0xcc2a6e, 0xf0438a, 0xff6ea8, 0xffa3c8, 0xfff0f6]);

const SEED_LIGHT: Rgb = rgb(0xffe48a);
const SEED_DARK: Rgb = rgb(0xd9a040);
const PIP: Rgb = rgb(0x24101e);
const PIP_SHINE: Rgb = rgb(0x7a4660);
const FACE: Rgb = rgb(0x3d1f0a);
const CHEEK: Rgb = rgb(0xff8fa8);
const GLINT: Rgb = rgb(0xfffdf4);
const SPRINKLES: [(Rgb, Rgb); 5] = [
    (rgb(0xfff8f0), rgb(0xd8c8e0)),
    (rgb(0xffe66b), rgb(0xd9b030)),
    (rgb(0x7fe0ff), rgb(0x3fa0d0)),
    (rgb(0x8ff0b0), rgb(0x40b070)),
    (rgb(0xc8a8ff), rgb(0x8a68d0)),
];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let lerp = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    [lerp(a[0], b[0]), lerp(a[1], b[1]), lerp(a[2], b[2])]
}

/// Shading levels: 0..=8 from dark to light (half steps between the five
/// shades), 9 a soft highlight, 10 the specular one.
const SOFT: i32 = 9;
const SPECULAR: i32 = 10;

fn tone(ramp: &Ramp, level: i32) -> Rgb {
    match level {
        SPECULAR.. => ramp[6],
        SOFT => mix(ramp[5], ramp[6], 0.5),
        level => {
            let level = level.clamp(0, 8);
            let base = 1 + (level / 2) as usize;
            if level % 2 == 0 { ramp[base] } else { mix(ramp[base], ramp[base + 1], 0.5) }
        }
    }
}

fn darker(level: i32, by: i32) -> i32 {
    (level.min(8) - by).max(0)
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

/// Ordered 4x4 dither threshold (0..1): clean, regular color transitions.
fn bayer(x: i32, y: i32) -> f32 {
    const MATRIX: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (MATRIX[(y & 3) as usize][(x & 3) as usize] as f32 + 0.5) / 16.0
}

// Shapes (signed distance in units: negative inside) ------------------------------------

fn circle(cx: f32, cy: f32, r: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    move |x, y| (x - cx).hypot(y - cy) - r
}

fn ellipse(cx: f32, cy: f32, a: f32, b: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    move |x, y| (((x - cx) / a).hypot((y - cy) / b) - 1.0) * a.min(b)
}

/// Smooth union: shapes melt into each other over `k` units.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

/// Smooth intersection (cut `b` out with `smax(a, -b)`).
fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

fn to_segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    let (px, py, dx, dy) = (x - a.0, y - a.1, b.0 - a.0, b.1 - a.1);
    let t = ((px * dx + py * dy) / (dx * dx + dy * dy).max(1e-6)).clamp(0.0, 1.0);
    ((px - dx * t).hypot(py - dy * t), t)
}

/// A curved tube from `a` to `b` bent toward `c`, radius going from r0 to r1
/// plus `swell` in the middle (stems, a banana).
fn curve(a: (f32, f32), c: (f32, f32), b: (f32, f32), r0: f32, r1: f32, swell: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    move |x, y| {
        let point = |t: f32| {
            let u = 1.0 - t;
            (u * u * a.0 + 2.0 * u * t * c.0 + t * t * b.0, u * u * a.1 + 2.0 * u * t * c.1 + t * t * b.1)
        };
        const STEPS: usize = 20;
        let mut best = f32::MAX;
        let mut previous = a;
        for step in 1..=STEPS {
            let (t0, t1) = ((step - 1) as f32 / STEPS as f32, step as f32 / STEPS as f32);
            let next = point(t1);
            let (distance, along) = to_segment(x, y, previous, next);
            let t = t0 + (t1 - t0) * along;
            let radius = r0 + (r1 - r0) * t + swell * (PI * t).sin();
            best = best.min(distance - radius);
            previous = next;
        }
        best
    }
}

/// A pointed leaf (two arcs) from its base to its tip.
fn leaf(base: (f32, f32), tip: (f32, f32), half_width: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    let (length, (ux, uy)) = frame(base, tip);
    let w = half_width;
    let radius = (length * length / 4.0 + w * w) / (2.0 * w);
    let offset = radius - w;
    move |x, y| {
        let (px, py) = (x - base.0, y - base.1);
        let (u, v) = (px * ux + py * uy, -px * uy + py * ux);
        let d1 = (u - length / 2.0).hypot(v - offset) - radius;
        let d2 = (u - length / 2.0).hypot(v + offset) - radius;
        d1.max(d2)
    }
}

fn frame(base: (f32, f32), tip: (f32, f32)) -> (f32, (f32, f32)) {
    let (dx, dy) = (tip.0 - base.0, tip.1 - base.1);
    let length = dx.hypot(dy).max(1e-3);
    (length, (dx / length, dy / length))
}

/// The darker middle vein of a leaf.
fn vein(base: (f32, f32), tip: (f32, f32)) -> impl Fn(&Px) -> Option<Ink> {
    let (length, (ux, uy)) = frame(base, tip);
    move |p| {
        let (px, py) = (p.x - base.0, p.y - base.1);
        let (u, v) = (px * ux + py * uy, -px * uy + py * ux);
        (v.abs() < 0.3 && u > 1.0 && u < length - 2.0).then(|| Ink::Level(darker(p.level, 2)))
    }
}

fn polygon(points: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let mut distance = f32::MAX;
    let mut inside = false;
    let mut previous = points[points.len() - 1];
    for &point in points {
        distance = distance.min(to_segment(x, y, previous, point).0);
        if (point.1 > y) != (previous.1 > y)
            && x < (previous.0 - point.0) * (y - point.1) / (previous.1 - point.1) + point.0
        {
            inside = !inside;
        }
        previous = point;
    }
    if inside { -distance } else { distance }
}

fn star(cx: f32, cy: f32, outer: f32, inner: f32, round: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    let mut points = [(0.0f32, 0.0f32); 10];
    for (i, point) in points.iter_mut().enumerate() {
        let angle = -FRAC_PI_2 + i as f32 * PI / 5.0;
        let r = if i % 2 == 0 { outer } else { inner };
        *point = (cx + angle.cos() * r, cy + angle.sin() * r);
    }
    move |x, y| polygon(&points, x, y) - round
}

/// A heart with its point at (cx, bottom), `size` units tall (Inigo Quilez's shape).
fn heart(cx: f32, bottom: f32, size: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    move |x, y| {
        let scale = size / 1.05;
        let (px, py) = (((x - cx) / scale).abs(), (bottom - y) / scale);
        let squared = |a: f32, b: f32| a * a + b * b;
        let distance = if px + py > 1.0 {
            squared(px - 0.25, py - 0.75).sqrt() - std::f32::consts::SQRT_2 / 4.0
        } else {
            let t = 0.5 * (px + py).max(0.0);
            squared(px, py - 1.0).min(squared(px - t, py - t)).sqrt() * (px - py).signum()
        };
        distance * scale
    }
}

/// A pie slice: from `apex`, pointing along `angle`, `half` radians each side.
fn sector(apex: (f32, f32), angle: f32, half: f32, radius: f32) -> impl Fn(f32, f32) -> f32 + Copy {
    let axis = (angle.cos(), angle.sin());
    let outward = |edge: f32| {
        let n = (edge.sin(), -edge.cos());
        if n.0 * axis.0 + n.1 * axis.1 > 0.0 { (-n.0, -n.1) } else { n }
    };
    let (n1, n2) = (outward(angle + half), outward(angle - half));
    move |x, y| {
        let (px, py) = (x - apex.0, y - apex.1);
        (px.hypot(py) - radius).max(px * n1.0 + py * n1.1).max(px * n2.0 + py * n2.1)
    }
}

// Painting ----------------------------------------------------------------------------

/// The pixel a detail is asked about: its center in units, its grid
/// position, and the shading level it would get.
struct Px {
    x: f32,
    y: f32,
    ix: i32,
    iy: i32,
    level: i32,
}

enum Ink {
    /// Another level of the layer's own ramp.
    Level(i32),
    /// A level of another ramp (blush, ripeness).
    Ramp(&'static Ramp, i32),
    Color(Rgb),
}

type Shape = Box<dyn Fn(f32, f32) -> f32>;
type Detail = Box<dyn Fn(&Px) -> Option<Ink>>;

struct Layer {
    shape: Shape,
    ramp: &'static Ramp,
    /// How round: depth (units) over which the surface curves away.
    bulge: f32,
    gloss: f32,
    /// Highlight tightness: high is glossy, low is velvety.
    shine: f32,
    /// A surface painted on the layer behind (melon flesh, coin face): no
    /// outline between them, no cast shadow.
    flat: bool,
    detail: Option<Detail>,
}

#[derive(Default)]
struct Art {
    layers: Vec<Layer>,
}

impl Art {
    fn add(mut self, shape: impl Fn(f32, f32) -> f32 + 'static, ramp: &'static Ramp, bulge: f32, gloss: f32) -> Self {
        self.layers.push(Layer { shape: Box::new(shape), ramp, bulge, gloss, shine: 20.0, flat: false, detail: None });
        self
    }

    fn flat(mut self) -> Self {
        if let Some(layer) = self.layers.last_mut() {
            layer.flat = true;
        }
        self
    }

    fn shine(mut self, shine: f32) -> Self {
        if let Some(layer) = self.layers.last_mut() {
            layer.shine = shine;
        }
        self
    }

    fn detail(mut self, detail: impl Fn(&Px) -> Option<Ink> + 'static) -> Self {
        if let Some(layer) = self.layers.last_mut() {
            layer.detail = Some(Box::new(detail));
        }
        self
    }

    /// The image, and which layer owns each pixel (outline excluded).
    fn render(&self, resolution: u32) -> (RgbaImage, Vec<Option<usize>>) {
        let n = resolution as usize;
        let unit = UNITS / resolution as f32;
        let light = normalize([-0.5, -0.7, 0.52]);
        let half = normalize([light[0], light[1], light[2] + 1.0]);
        let bounce = normalize([0.55, 0.8, 0.1]);
        let mut owner: Vec<Option<usize>> = vec![None; n * n];
        let mut pixels: Vec<Rgb> = vec![[0; 3]; n * n];
        for y in 0..n {
            for x in 0..n {
                let (px, py) = ((x as f32 + 0.5) * unit, (y as f32 + 0.5) * unit);
                let Some(index) = (0..self.layers.len()).rev().find(|&i| (self.layers[i].shape)(px, py) < 0.0) else {
                    continue;
                };
                let layer = &self.layers[index];
                let shape = &layer.shape;
                let depth = -shape(px, py);
                let e = 0.25;
                let (mut gx, mut gy) = (shape(px + e, py) - shape(px - e, py), shape(px, py + e) - shape(px, py - e));
                let length = gx.hypot(gy);
                if length > 1e-5 {
                    gx /= length;
                    gy /= length;
                } else {
                    (gx, gy) = (0.0, 0.0);
                }
                // A rounded edge: the surface faces sideways at the rim and
                // the viewer `bulge` units in.
                let s = (1.0 - depth / layer.bulge).clamp(0.0, 1.0);
                let normal = [gx * s, gy * s, (1.0 - s * s).max(0.0).sqrt()];
                let diffuse = dot(normal, light).max(0.0);
                let rim = dot(normal, bounce).max(0.0).powi(2);
                let shadowed = self.layers[index + 1..]
                    .iter()
                    .any(|front| !front.flat && (front.shape)(px + light[0] * 2.0, py + light[1] * 2.0) < 0.0);
                let mut value = 0.06 + 0.95 * diffuse + 0.16 * rim;
                if shadowed {
                    value *= 0.55;
                }
                let mut level = (value.clamp(0.0, 0.999) * 9.0) as i32;
                let spec = dot(normal, half).max(0.0).powf(layer.shine) * layer.gloss;
                if !shadowed && spec > 0.6 {
                    level = SPECULAR;
                } else if !shadowed && spec > 0.3 {
                    level = level.max(SOFT);
                }
                let pixel = Px { x: px, y: py, ix: x as i32, iy: y as i32, level };
                let color = match layer.detail.as_ref().and_then(|detail| detail(&pixel)) {
                    Some(Ink::Level(other)) => tone(layer.ramp, other),
                    Some(Ink::Ramp(other, level)) => tone(other, level),
                    Some(Ink::Color(color)) => color,
                    None => tone(layer.ramp, level),
                };
                owner[y * n + x] = Some(index);
                pixels[y * n + x] = color;
            }
        }
        // Outlines, in each part's own darkest color.
        let mut image = RgbaImage::new(resolution, resolution);
        for y in 0..n {
            for x in 0..n {
                let at = |dx: i32, dy: i32| {
                    let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                    if (0..n as i32).contains(&nx) && (0..n as i32).contains(&ny) {
                        owner[ny as usize * n + nx as usize]
                    } else {
                        None
                    }
                };
                let around = [at(-1, 0), at(1, 0), at(0, -1), at(0, 1)];
                let color = match owner[y * n + x] {
                    None => {
                        let Some(front) = around.iter().flatten().max().copied() else { continue };
                        let ramp = self.layers[front].ramp;
                        // Softer on the lit (upper left) side.
                        let lit = (around[1].is_some() || around[3].is_some()) && around[0].is_none() && around[2].is_none();
                        if lit { mix(ramp[0], ramp[1], 0.5) } else { ramp[0] }
                    }
                    Some(here) => {
                        let front = around.iter().flatten().filter(|&&other| other > here && !self.layers[other].flat).max();
                        match front {
                            Some(&front) => self.layers[front].ramp[0],
                            None => pixels[y * n + x],
                        }
                    }
                };
                image.put_pixel(x as u32, y as u32, Rgba([color[0], color[1], color[2], 255]));
            }
        }
        (image, owner)
    }
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / length, v[1] / length, v[2] / length]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Little darker pores here and there (citrus peel).
fn pores(every: u32) -> impl Fn(&Px) -> Option<Ink> {
    move |p| ((2..=8).contains(&p.level) && hash(p.ix, p.iy) % every == 0).then(|| Ink::Level(darker(p.level, 2)))
}

/// A small dent where a stem goes in.
fn dent(cx: f32, cy: f32, radius: f32) -> impl Fn(&Px) -> Option<Ink> {
    move |p| ((p.x - cx).hypot(p.y - cy) < radius).then(|| Ink::Level(darker(p.level, 3)))
}

/// Rotate a point around a center (y down, positive is clockwise).
fn turn(x: f32, y: f32, center: (f32, f32), angle: f32) -> (f32, f32) {
    let (s, c) = angle.sin_cos();
    let (dx, dy) = (x - center.0, y - center.1);
    (dx * c + dy * s, -dx * s + dy * c)
}

// The sprites ---------------------------------------------------------------------------

/// Peppi, the cabinet's mascot: a pizza slice with a face, little crust
/// arms and red shoes. Moods: 0 idle, 1 blink, 2 happy, 3 wow, 4 asleep.
pub fn mascot(mood: usize, resolution: u32) -> RgbaImage {
    mascot_art(mood).render(resolution).0
}

fn mascot_art(mood: usize) -> Art {
    const INK: Rgb = rgb(0x3a1208);
    const TONGUE: Rgb = rgb(0xff6f8e);
    let slice = [(3.4, 8.0), (28.6, 8.0), (16.0, 27.4)];
    let drips = [circle(7.0, 15.6, 1.45), circle(25.3, 12.6, 1.3)];
    let hanging = move |x: f32, y: f32| to_segment(x, y, (10.4, 18.4), (9.6, 21.6)).0 - 0.95;
    let body = move |x: f32, y: f32| {
        let cheese = polygon(&slice, x, y) - 1.0;
        let melted = drips[0](x, y).min(drips[1](x, y)).min(hanging(x, y));
        smin(cheese, melted, 1.3)
    };
    // Arms up when happy or amazed, down otherwise.
    let up = matches!(mood, 2 | 3);
    let arm = |from: (f32, f32), to: (f32, f32)| move |x: f32, y: f32| to_segment(x, y, from, to).0 - 0.95;
    let left_hand = if up { (2.7, 13.9) } else { (4.4, 20.2) };
    let right_hand = if up { (29.3, 13.9) } else { (27.6, 20.2) };
    let left = move |x: f32, y: f32| arm((8.4, 16.6), left_hand)(x, y).min(circle(left_hand.0, left_hand.1, 1.35)(x, y));
    let right = move |x: f32, y: f32| arm((23.6, 16.6), right_hand)(x, y).min(circle(right_hand.0, right_hand.1, 1.35)(x, y));
    let face = move |p: &Px| -> Option<Ink> {
        // Eyes.
        for ex in [12.3f32, 19.7] {
            let (ox, oy) = (p.x - ex, p.y - 13.4);
            let ink = match mood {
                1 => ox.abs() < 1.25 && oy.abs() < 0.42,
                4 => ox.abs() < 1.3 && (oy - 0.45 + ox * ox * 0.3).abs() < 0.42,
                2 => ox.abs() < 1.35 && (oy + 0.05 - (1.0 - ox.abs()) * 0.9).abs() < 0.45 && oy < 1.0,
                3 => (ox / 1.55).hypot(oy / 2.1) < 1.0,
                _ => (ox / 1.2).hypot(oy / 1.9) < 1.0,
            };
            if ink {
                let glint = matches!(mood, 0 | 3) && (ox + 0.4).hypot(oy + 0.65) < if mood == 3 { 0.62 } else { 0.5 };
                return Some(Ink::Color(if glint { GLINT } else { INK }));
            }
        }
        // Blush.
        for bx in [9.9f32, 22.1] {
            if ((p.x - bx) / 1.35).hypot((p.y - 16.0) / 0.7) < 1.0 {
                return Some(Ink::Color(CHEEK));
            }
        }
        // Mouth.
        let (mx, my) = (p.x - 16.0, p.y - 16.6);
        let mouth = match mood {
            2 => my > -0.4 && (mx / 1.9).hypot((my + 0.4) / 1.9) < 1.0,
            3 => (mx / 0.95).hypot(my / 1.2) < 1.0,
            4 => mx.abs() < 0.6 && my.abs() < 0.4,
            // A small cat smile, "w".
            _ => mx.abs() < 1.6 && (my - (mx.abs() - 0.8).abs() * 0.55).abs() < 0.42,
        };
        if mouth {
            let tongue = match mood {
                2 => my > 0.75,
                3 => my > 0.35,
                _ => false,
            };
            return Some(Ink::Color(if tongue { TONGUE } else { INK }));
        }
        None
    };
    Art::default()
        .add(ellipse(13.4, 29.4, 2.0, 1.25), &PEPPERONI, 1.6, 0.8)
        .add(ellipse(18.6, 29.4, 2.0, 1.25), &PEPPERONI, 1.6, 0.8)
        .add(left, &DOUGH, 1.2, 0.3)
        .add(right, &DOUGH, 1.2, 0.3)
        .add(body, &CHEESE, 2.6, 0.5)
        .detail(move |p| {
            face(p).or_else(|| ((2..=6).contains(&p.level) && hash(p.ix, p.iy) % 13 == 0).then(|| Ink::Level(p.level + 2)))
        })
        .add(circle(7.6, 11.0, 1.75), &PEPPERONI, 1.8, 0.6)
        .add(circle(24.4, 11.0, 1.75), &PEPPERONI, 1.8, 0.6)
        .add(circle(16.0, 22.2, 2.0), &PEPPERONI, 2.0, 0.6)
        .detail(|p| ((1..=6).contains(&p.level) && hash(p.ix, p.iy) % 7 == 0).then(|| Ink::Level(darker(p.level, 2))))
        .add(leaf((18.2, 24.6), (21.0, 21.6), 0.95), &LEAF, 1.2, 0.3)
        .add(curve((4.6, 8.7), (16.0, 3.4), (27.4, 8.7), 2.1, 2.1, 0.7), &DOUGH, 2.5, 0.35)
        .detail(|p| ((2..=6).contains(&p.level) && hash(p.ix, p.iy) % 6 == 0).then(|| Ink::Level(darker(p.level, 2))))
}

fn art(sprite: Sprite) -> Art {
    match sprite {
        Sprite::Cherry => Art::default()
            .add(curve((10.0, 16.5), (11.0, 8.5), (19.5, 4.8), 0.6, 0.55, 0.0), &STEM_GREEN, 1.0, 0.2)
            .add(curve((22.0, 14.5), (21.5, 8.5), (19.5, 4.8), 0.6, 0.55, 0.0), &STEM_GREEN, 1.0, 0.2)
            .add(circle(10.0, 22.5, 7.0), &CHERRY, 7.0, 1.0)
            .shine(28.0)
            .detail(dent(10.0, 16.2, 0.9))
            .add(circle(22.0, 21.0, 7.0), &CHERRY, 7.0, 1.0)
            .shine(28.0)
            .detail(dent(22.0, 14.6, 0.9))
            .add(leaf((19.5, 4.8), (29.0, 6.0), 3.0), &LEAF, 2.5, 0.3)
            .detail(vein((19.5, 4.8), (29.0, 6.0))),
        Sprite::Strawberry => {
            // Round shoulders, a soft rounded tip.
            let body = |x: f32, y: f32| {
                let t = ((y - 9.0) / 20.0).clamp(0.0, 1.0);
                let squeeze = 1.0 - 0.4 * t * t;
                ellipse(0.0, 0.0, 11.8, 11.6)((x - 16.0) / squeeze, y - 17.2) * squeeze.max(0.6)
            };
            let mut seeds = Vec::new();
            for row in 0..7 {
                let y = 10.6 + row as f32 * 2.9;
                let offset = if row % 2 == 0 { 0.0 } else { 1.7 };
                for column in 0..9 {
                    let x = 2.8 + offset + column as f32 * 3.4;
                    if body(x, y) < -1.1 {
                        seeds.push((x, y));
                    }
                }
            }
            let sepals = [
                leaf((16.0, 7.6), (5.0, 9.0), 1.9),
                leaf((16.0, 7.6), (8.5, 12.6), 1.8),
                leaf((16.0, 7.6), (15.0, 13.4), 1.7),
                leaf((16.0, 7.6), (22.5, 12.8), 1.8),
                leaf((16.0, 7.6), (27.0, 9.2), 1.9),
                leaf((16.0, 7.6), (11.0, 4.6), 1.4),
                leaf((16.0, 7.6), (21.5, 4.8), 1.4),
            ];
            Art::default()
                .add(body, &STRAWBERRY, 9.0, 0.9)
                .shine(22.0)
                .detail(move |p| {
                    for &(sx, sy) in &seeds {
                        let (dx, dy) = (p.x - sx, p.y - sy);
                        if (dx / 0.5).hypot(dy / 0.75) < 1.0 {
                            return Some(Ink::Color(if p.level >= 4 { SEED_LIGHT } else { SEED_DARK }));
                        }
                        if (dx + 0.5).hypot(dy + 0.6) < 0.8 {
                            return Some(Ink::Level(darker(p.level, 2)));
                        }
                    }
                    None
                })
                .add(move |x, y| sepals.iter().map(|sepal| sepal(x, y)).fold(f32::MAX, f32::min), &LEAF, 1.6, 0.3)
                .add(curve((16.0, 8.0), (16.0, 4.0), (18.2, 1.8), 0.85, 0.7, 0.0), &STEM_GREEN, 1.2, 0.2)
        }
        Sprite::Orange => Art::default()
            .add(circle(16.0, 17.5, 12.0), &ORANGE, 12.0, 0.6)
            .shine(16.0)
            .detail(pores(6))
            .add(circle(16.0, 6.4, 1.3), &STEM_GREEN, 1.3, 0.2)
            .add(leaf((16.8, 5.8), (27.0, 3.2), 2.8), &LEAF, 2.5, 0.3)
            .detail(vein((16.8, 5.8), (27.0, 3.2))),
        Sprite::Apple => {
            let (base, left, right, notch) =
                (circle(16.0, 18.6, 11.0), circle(11.4, 14.2, 7.6), circle(20.6, 14.2, 7.6), circle(16.0, 5.0, 3.4));
            Art::default()
                .add(move |x, y| smax(smin(smin(left(x, y), right(x, y), 2.0), base(x, y), 3.0), -notch(x, y), 2.5), &APPLE, 10.0, 0.9)
                .shine(24.0)
                .detail(|p| {
                    // Sunny around the stem, fine streaks and freckles.
                    let ripe = (p.x - 16.0).hypot((p.y - 9.0) * 1.4);
                    if p.level < SOFT && ripe < 3.6 {
                        return Some(Ink::Ramp(&RIPE, p.level));
                    }
                    let streak = ((p.x - 16.0).atan2(p.y - 30.0) * 26.0).sin();
                    if p.level < SOFT && p.y < 20.0 && streak > 0.75 {
                        return Some(Ink::Level((p.level + 1).min(8)));
                    }
                    ((2..=6).contains(&p.level) && hash(p.ix, p.iy) % 37 == 0).then(|| Ink::Ramp(&RIPE, p.level + 2))
                })
                .add(curve((16.0, 9.8), (15.4, 5.0), (17.8, 2.2), 0.75, 0.6, 0.0), &STEM, 1.0, 0.2)
                .add(leaf((17.2, 5.4), (26.8, 3.2), 2.8), &LEAF, 2.5, 0.3)
                .detail(vein((17.2, 5.4), (26.8, 3.2)))
        }
        Sprite::Melon => {
            // An upright wedge: rind at the bottom, the tip on top.
            let (apex, angle, half) = ((16.0, 3.2), FRAC_PI_2, 0.5);
            let slice = move |r: f32| sector(apex, angle, half, r);
            let mut pips = Vec::new();
            for (radius, offsets) in [(9.5, &[-0.17, 0.17][..]), (14.5, &[-0.3, 0.0, 0.3][..]), (19.5, &[-0.36, -0.12, 0.12, 0.36][..])] {
                for &offset in offsets {
                    let a = angle + offset;
                    pips.push((apex.0 + a.cos() * radius, apex.1 + a.sin() * radius, a));
                }
            }
            Art::default()
                .add(slice(26.0), &RIND, 2.2, 0.3)
                .detail(move |p| {
                    let a = (p.y - apex.1).atan2(p.x - apex.0) - angle;
                    ((a * 24.0).sin() > 0.35).then(|| Ink::Level(darker(p.level, 2)))
                })
                .add(slice(24.1), &PITH, 1.5, 0.0)
                .flat()
                .add(slice(23.0), &FLESH, 3.5, 0.5)
                .flat()
                .detail(move |p| {
                    for &(sx, sy, a) in &pips {
                        let (dx, dy) = (p.x - sx, p.y - sy);
                        let (along, across) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
                        if (along / 1.05).hypot(across / 0.6) < 1.0 {
                            return Some(Ink::Color(if along < -0.2 && across < 0.15 { PIP_SHINE } else { PIP }));
                        }
                    }
                    ((3..=7).contains(&p.level) && hash(p.ix, p.iy) % 19 == 0).then(|| Ink::Level(p.level + 2))
                })
        }
        Sprite::Grapes => {
            let rows: [(f32, &[f32]); 4] = [(26.0, &[16.0]), (21.0, &[12.5, 19.5]), (15.5, &[9.0, 16.0, 23.0]), (10.0, &[6.0, 12.5, 19.5, 26.0])];
            let mut art = Art::default();
            let mut count = 0;
            for (y, xs) in rows {
                for &x in xs {
                    let ramp = if hash(count, 7) % 3 == 0 { &GRAPE_RED } else { &GRAPE };
                    art = art.add(circle(x, y, 3.9), ramp, 3.9, 0.8).shine(24.0);
                    count += 1;
                }
            }
            art.add(curve((16.0, 7.0), (16.0, 3.5), (19.0, 2.0), 0.8, 0.65, 0.0), &STEM, 1.0, 0.2)
                .add(leaf((18.0, 4.5), (27.0, 2.8), 2.4), &LEAF, 2.5, 0.3)
                .detail(vein((18.0, 4.5), (27.0, 2.8)))
        }
        Sprite::Banana => {
            // Diagonal, stem up right, belly down right, tip down left.
            let body = curve((24.0, 6.0), (28.5, 24.5), (5.0, 26.5), 1.5, 0.9, 4.5);
            let top = curve((23.0, 5.2), (27.2, 23.3), (4.5, 25.2), 0.8, 0.4, 2.6);
            Art::default()
                .add(body, &BANANA, 4.5, 0.5)
                .detail(|p| ((p.x - 5.2).hypot(p.y - 26.4) < 1.4).then(|| Ink::Ramp(&STEM, darker(p.level, 2))))
                .add(move |x, y| top(x, y).max(body(x, y) + 0.7), &BANANA_LIGHT, 2.0, 0.7)
                .flat()
                .add(curve((24.2, 7.0), (24.8, 3.8), (26.8, 1.9), 1.15, 0.95, 0.0), &STEM_GREEN, 1.1, 0.2)
                .detail(|p| ((p.x - 26.8).hypot(p.y - 1.9) < 1.0).then(|| Ink::Ramp(&STEM, darker(p.level, 2))))
        }
        Sprite::Lemon => {
            let angle = f32::to_radians(-40.0);
            let (body, tip_a, tip_b) = (ellipse(0.0, 0.0, 11.0, 8.6), circle(-11.9, 0.0, 1.9), circle(11.9, 0.0, 1.9));
            let stem_end = (16.0 + 13.0 * angle.cos(), 17.5 + 13.0 * angle.sin());
            Art::default()
                .add(
                    move |x, y| {
                        let (u, v) = turn(x, y, (16.0, 17.5), angle);
                        smin(body(u, v), tip_a(u, v).min(tip_b(u, v)), 2.5)
                    },
                    &LEMON,
                    8.6,
                    0.6,
                )
                .shine(16.0)
                .detail(pores(7))
                .add(leaf((stem_end.0 - 1.5, stem_end.1 - 0.5), (17.0, 3.5), 2.4), &LEAF, 2.5, 0.3)
                .detail(vein((stem_end.0 - 1.5, stem_end.1 - 0.5), (17.0, 3.5)))
        }
        Sprite::Peach => {
            let leaves = (leaf((16.5, 7.0), (8.0, 3.6), 2.4), leaf((16.5, 7.0), (25.5, 4.0), 2.4));
            let crease = curve((16.6, 7.5), (13.0, 14.0), (12.6, 24.0), 0.35, 0.2, 0.0);
            Art::default()
                .add(circle(16.0, 18.0, 11.6), &PEACH, 11.6, 0.35)
                .shine(6.0)
                .detail(move |p| {
                    if crease(p.x, p.y) < 0.0 {
                        return Some(Ink::Level(darker(p.level, 2)));
                    }
                    if crease(p.x - 0.7, p.y) < 0.0 {
                        return Some(Ink::Level((p.level + 1).min(8)));
                    }
                    let blush = (p.x - 16.0 + (p.y - 15.0) * 0.4) / 3.0;
                    (p.level < SOFT && blush > bayer(p.ix, p.iy)).then_some(Ink::Ramp(&PEACH_BLUSH, p.level))
                })
                .add(curve((16.5, 8.0), (16.5, 5.5), (17.0, 4.0), 0.8, 0.7, 0.0), &STEM, 1.0, 0.2)
                .add(move |x, y| leaves.0(x, y).min(leaves.1(x, y)), &LEAF, 2.5, 0.3)
        }
        Sprite::Donut => {
            let (outer, hole) = (circle(16.0, 17.0, 12.8), circle(16.0, 17.0, 4.2));
            let icing = |x: f32, y: f32| {
                let (dx, dy) = (x - 16.0, y - 16.2);
                let (distance, angle) = (dx.hypot(dy), dy.atan2(dx));
                let edge = 10.6 + 1.1 * (angle * 7.0).sin() + 0.5 * (angle * 3.0 + 1.0).sin();
                (distance - edge).max(5.8 - distance)
            };
            let mut sprinkles = Vec::new();
            for k in 0..16 {
                let angle = k as f32 * 2.4;
                let radius = 7.3 + (k % 3) as f32 * 1.1;
                let (x, y) = (16.0 + angle.cos() * radius, 16.2 + angle.sin() * radius);
                let turn = k as f32 * 1.7;
                let (a, b) = ((x - turn.cos() * 0.8, y - turn.sin() * 0.8), (x + turn.cos() * 0.8, y + turn.sin() * 0.8));
                if icing(a.0, a.1) < -0.6 && icing(b.0, b.1) < -0.6 {
                    sprinkles.push((a, b, SPRINKLES[k % SPRINKLES.len()]));
                }
            }
            Art::default()
                .add(move |x, y| outer(x, y).max(-hole(x, y)), &DOUGH, 6.0, 0.2)
                .add(icing, &ICING, 3.5, 0.9)
                .detail(move |p| {
                    sprinkles
                        .iter()
                        .find(|(a, b, _)| to_segment(p.x, p.y, *a, *b).0 < 0.45)
                        .map(|(_, _, (bright, dim))| Ink::Color(if p.level >= 4 { *bright } else { *dim }))
                })
        }
        Sprite::Pizza => {
            let slice = [(5.0, 8.0), (27.0, 8.0), (16.0, 29.0)];
            let (drip_a, drip_b) = (circle(9.0, 18.5, 1.7), circle(23.5, 16.0, 1.5));
            let mut art = Art::default()
                .add(move |x, y| smin(polygon(&slice, x, y) - 0.8, drip_a(x, y).min(drip_b(x, y)), 1.5), &CHEESE, 2.5, 0.5)
                .detail(|p| ((2..=6).contains(&p.level) && hash(p.ix, p.iy) % 11 == 0).then(|| Ink::Level(p.level + 2)));
            for (x, y) in [(11.5, 12.5), (20.5, 12.0), (16.0, 19.5)] {
                art = art
                    .add(circle(x, y, 2.9), &PEPPERONI, 2.9, 0.6)
                    .detail(|p| ((1..=6).contains(&p.level) && hash(p.ix, p.iy) % 7 == 0).then(|| Ink::Level(darker(p.level, 2))));
            }
            art.add(leaf((19.5, 22.5), (23.5, 18.5), 1.4), &LEAF, 1.5, 0.3)
                .add(curve((4.8, 8.4), (16.0, 3.6), (27.2, 8.4), 2.3, 2.3, 0.0), &DOUGH, 2.4, 0.3)
                .detail(|p| ((2..=6).contains(&p.level) && hash(p.ix, p.iy) % 6 == 0).then(|| Ink::Level(darker(p.level, 2))))
        }
        Sprite::Star => Art::default().add(star(16.0, 17.0, 13.0, 6.0, 1.0), &GOLD, 5.0, 0.9).detail(|p| {
            for eye in [12.8, 19.2] {
                if ((p.x - eye) / 0.65).hypot((p.y - 16.0) / 1.15) < 1.0 {
                    return Some(Ink::Color(if (p.x - eye + 0.2).hypot(p.y - 15.5) < 0.4 { GLINT } else { FACE }));
                }
            }
            for cheek in [10.8, 21.2] {
                if ((p.x - cheek) / 1.2).hypot((p.y - 18.7) / 0.6) < 1.0 {
                    return Some(Ink::Color(CHEEK));
                }
            }
            (((p.x - 16.0).hypot(p.y - 17.3) - 1.2).abs() < 0.35 && p.y > 17.7).then_some(Ink::Color(FACE))
        }),
        Sprite::Heart => Art::default().add(heart(16.0, 28.5, 22.5), &HEART, 5.5, 1.0).shine(26.0),
        Sprite::Coin => {
            let face = circle(16.0, 16.0, 10.0);
            Art::default()
                .add(circle(16.0, 16.0, 13.0), &GOLD, 3.5, 0.7)
                .add(face, &GOLD_DEEP, 1.0, 0.0)
                .flat()
                .detail(move |p| {
                    // A sunken face: shadowed under the upper left rim, lit at the lower right.
                    (face(p.x, p.y) > -1.2).then(|| if p.x + p.y < 32.0 { Ink::Level(0) } else { Ink::Level(p.level.max(8)) })
                })
                .add(star(16.0, 16.5, 6.6, 2.9, 0.6), &GOLD, 2.2, 0.6)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sprite_is_solid_and_fits_with_its_outline() {
        for resolution in [SIZE, SMALL] {
            let n = resolution as usize;
            for sprite in Sprite::ALL {
                let (image, owner) = art(sprite).render(resolution);
                let filled = owner.iter().filter(|cell| cell.is_some()).count();
                assert!(filled > n * n / 7, "{sprite:?} has only {filled} pixels");
                for i in 0..n {
                    for (x, y) in [(i, 0), (i, n - 1), (0, i), (n - 1, i)] {
                        assert!(owner[y * n + x].is_none(), "{sprite:?} touches the edge at {x},{y}");
                    }
                }
                assert!(image.pixels().filter(|pixel| pixel[3] > 0).count() > filled);
            }
        }
    }
}

#[cfg(test)]
mod preview {
    use super::*;

    /// `INSERT_PIZZA_SPRITES=sheet.png cargo test sprite_sheet -- --ignored`
    /// draws them all: 3x, then actual size (64 and 32).
    #[test]
    #[ignore]
    fn sprite_sheet() {
        let Some(path) = crate::env_var("SPRITES") else { return };
        let (columns, scale) = (7u32, 3u32);
        let cell = SIZE * scale + 12;
        let rows = (Sprite::ALL.len() as u32).div_ceil(columns);
        let mut sheet = RgbaImage::from_pixel(cell * columns + 12, cell * rows + SIZE * 2 + 40, Rgba([22, 15, 46, 255]));
        let blit = |sheet: &mut RgbaImage, image: &RgbaImage, left: u32, top: u32, scale: u32| {
            for (x, y, pixel) in image.enumerate_pixels() {
                if pixel[3] == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        sheet.put_pixel(left + x * scale + dx, top + y * scale + dy, *pixel);
                    }
                }
            }
        };
        for (index, sprite) in Sprite::ALL.into_iter().enumerate() {
            let (column, row) = (index as u32 % columns, index as u32 / columns);
            blit(&mut sheet, &draw(sprite, SIZE), 12 + column * cell, 12 + row * cell, scale);
            blit(&mut sheet, &draw(sprite, SIZE), 12 + index as u32 * (SIZE + 6), cell * rows + 12, 1);
            blit(&mut sheet, &draw(sprite, SMALL), 12 + index as u32 * (SIZE + 6) + 16, cell * rows + SIZE + 24, 1);
        }
        sheet.save(path).unwrap();
    }

    /// `INSERT_PIZZA_MASCOT=sheet.png cargo test mascot_sheet -- --ignored`:
    /// the five moods, enlarged, on the menu's background.
    #[test]
    #[ignore]
    fn mascot_sheet() {
        let Some(path) = crate::env_var("MASCOT") else { return };
        let scale = 6;
        let cell = SIZE * scale + 16;
        let mut sheet = RgbaImage::from_pixel(cell * 5 + 16, cell + 16 + SIZE + 16, Rgba([43, 26, 22, 255]));
        for mood in 0..5 {
            let image = mascot(mood, SIZE);
            for (x, y, pixel) in image.enumerate_pixels() {
                if pixel[3] == 0 {
                    continue;
                }
                for dy in 0..scale {
                    for dx in 0..scale {
                        sheet.put_pixel(16 + mood as u32 * cell + x * scale + dx, 16 + y * scale + dy, *pixel);
                    }
                }
                sheet.put_pixel(16 + mood as u32 * cell + x, cell + 16 + y, *pixel);
            }
        }
        sheet.save(path).unwrap();
    }

    /// `INSERT_PIZZA_ICON=icon.png cargo test app_icon -- --ignored`: the
    /// 1024px macOS app icon (scripts/make-icon.sh turns it into
    /// InsertPizza.icns): Peppi, happy, big and crisp on a warm pink squircle.
    /// Nothing else.
    #[test]
    #[ignore]
    fn app_icon() {
        let Some(path) = crate::env_var("ICON") else { return };
        const N: u32 = 1024;
        let (center, half) = (512.0f32, 412.0f32);
        // macOS icon body: a squircle 824px wide, with a soft shadow below.
        let squircle = |x: f32, y: f32| (((x - center).abs() / half).powf(5.0) + ((y - center).abs() / half).powf(5.0)).powf(0.2);
        let peppi = mascot(2, SIZE);
        // Centered on what is drawn, not on the 64px square.
        let (mut x0, mut y0, mut x1, mut y1) = (SIZE, SIZE, 0, 0);
        for (x, y, pixel) in peppi.enumerate_pixels() {
            if pixel[3] > 0 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
        let scale = 11i32;
        let left = (N as i32 - (x1 - x0 + 1) as i32 * scale) / 2 - x0 as i32 * scale;
        let top = (N as i32 - (y1 - y0 + 1) as i32 * scale) / 2 - y0 as i32 * scale;
        let art = |x: i32, y: i32| -> Option<Rgba<u8>> {
            let (sx, sy) = ((x - left).div_euclid(scale), (y - top).div_euclid(scale));
            if (0..SIZE as i32).contains(&sx) && (0..SIZE as i32).contains(&sy) {
                let pixel = *peppi.get_pixel(sx as u32, sy as u32);
                (pixel[3] > 0).then_some(pixel)
            } else {
                None
            }
        };
        let (top_color, bottom_color) = ([255, 128, 186], [236, 58, 138]);
        let mut icon = RgbaImage::new(N, N);
        for y in 0..N {
            for x in 0..N {
                let mut cover = 0.0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                        if squircle(px, py) <= 1.0 {
                            cover += 1.0 / 16.0;
                        }
                    }
                }
                let mut color = mix(top_color, bottom_color, ((y as f32 - 100.0) / 824.0).clamp(0.0, 1.0));
                // A soft light behind the slice.
                let glow = (1.0 - ((x as f32 - 512.0).hypot(y as f32 - 470.0) / 420.0)).clamp(0.0, 1.0);
                color = mix(color, [255, 196, 222], glow * glow * 0.55);
                // The slice's own pixel-art shadow, then the slice.
                if art(x as i32 - scale, y as i32 - 2 * scale).is_some() {
                    color = mix(color, [120, 16, 64], 0.45);
                }
                if let Some(pixel) = art(x as i32, y as i32) {
                    color = [pixel[0], pixel[1], pixel[2]];
                }
                let outside = (squircle(x as f32 + 0.5, y as f32 + 0.5 - 14.0) - 1.0) * half;
                let shadow = if outside > 0.0 { 0.3 * (-(outside / 24.0).powi(2)).exp() } else { 0.3 };
                let alpha = cover + shadow * (1.0 - cover);
                if alpha <= 0.002 {
                    continue;
                }
                let rgb = color.map(|channel| (channel as f32 * cover / alpha).round() as u8);
                icon.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], (alpha * 255.0).round() as u8]));
            }
        }
        icon.save(path).unwrap();
    }
}
