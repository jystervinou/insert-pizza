//! Drawing primitives. Everything is drawn in logical 1280x720 coordinates;
//! text and sprites are rasterized at the display's real pixel density so the
//! pixel font stays crisp on a laptop, a 4K TV or a Raspberry Pi.
//!
//! Speed: text is one textured triangle list per string from a glyph atlas,
//! gradients are colored vertices, glows are tiny sprites stretched by the
//! GPU, game pictures are decoded on a worker thread. Nothing is rasterized
//! on the CPU while browsing.

use super::bake::{self, Paint, ramp};
use super::pixel::{self, Sprite};
use crate::i18n::{Lang, lookup};
use anyhow::{Result, anyhow};
use fontdue::{Font, FontSettings};
use image::RgbaImage;
use sdl3::{
    pixels::{Color, FColor, PixelFormat},
    render::{BlendMode, FPoint, FRect, ScaleMode, Texture, TextureCreator, Vertex, VertexIndices, WindowCanvas},
    video::WindowContext,
};
use std::{collections::HashMap, f32::consts::TAU, path::Path};

pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

// The background family: one dark, warm hue in several depths.
// THEME START
pub const INK: Color = Color::RGB(28, 15, 12);
pub const NIGHT: Color = Color::RGB(48, 27, 22);
pub const PLUM: Color = Color::RGB(100, 58, 44);
pub const LILAC: Color = Color::RGB(255, 216, 184);
pub const MUTED: Color = Color::RGB(216, 170, 138);
/// Panels: a flat card with a chunky border and a drop shadow.
pub const CARD: Color = Color::RGB(60, 34, 27);
pub const SHADOW: Color = Color::RGB(12, 5, 3);
/// The lighter squares of the scrolling checkerboard.
pub const CHECKER: Color = Color::RGB(39, 22, 18);
/// The TV's frame.
pub const BEZEL: Color = Color::RGB(126, 74, 54);
/// Darkest shade, for veils and text shadows (used with alpha).
pub const DEEP: Color = Color::RGB(12, 4, 2);
/// The TV's static when there is no picture (used with alpha).
pub const STATIC: Color = Color::RGB(204, 154, 122);
// THEME END
pub const PINK: Color = Color::RGB(255, 102, 170);
pub const HOT: Color = Color::RGB(255, 160, 206);
pub const CYAN: Color = Color::RGB(110, 214, 255);
pub const YELLOW: Color = Color::RGB(255, 222, 92);
pub const ORANGE: Color = Color::RGB(255, 160, 72);
pub const WHITE: Color = Color::RGB(255, 248, 240);
pub const MINT: Color = Color::RGB(124, 240, 172);
pub const BLACK: Color = Color::RGB(0, 0, 0);

pub type Stops = [(f32, Color)];
// Two-tone titles, split like 8-bit arcade lettering.
pub const CHROME: &Stops = &[
    (0.0, Color::RGB(255, 248, 240)),
    (0.5, Color::RGB(255, 248, 240)),
    (0.5, Color::RGB(255, 196, 224)),
    (1.0, Color::RGB(255, 196, 224)),
];
pub const SUNSET: &Stops = &[(0.0, YELLOW), (0.5, YELLOW), (0.5, ORANGE), (1.0, ORANGE)];
pub const ICE: &Stops = &[(0.0, WHITE), (0.5, WHITE), (0.5, CYAN), (1.0, CYAN)];
pub const CANDY: &Stops = &[(0.0, WHITE), (0.5, WHITE), (0.5, HOT), (1.0, HOT)];

#[derive(Clone, Copy)]
pub enum Fill<'s> {
    Solid(Color),
    Stops(&'s Stops),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Clickable areas, registered while drawing so they always match the screen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hit {
    Row(usize),
    Shelf(usize),
    Play,
    Favorite,
    Search,
    Random,
    Options,
    OptionItem(usize),
    OptionStep(usize, i32),
    Close,
    ToggleWindow,
    Quit,
    FreeGames,
    AddGames,
    ScrollUp,
    ScrollDown,
    /// The plate's MODDED chip: the game's mods.
    Mods,
    /// A mod's SHARE button: the mod in a file to send.
    Share(usize),
    /// The "already in your games" question: 0 replace, 1 keep, 2 the box.
    Ask(usize),
}

/// Size of [`Painter::panel_buttons`].
pub const PANEL: (f32, f32) = (25.0, 16.0);

pub fn rect(x: f32, y: f32, w: f32, h: f32) -> FRect {
    FRect::new(x, y, w, h)
}

pub fn alpha(color: Color, a: u8) -> Color {
    Color::RGBA(color.r, color.g, color.b, ((u16::from(color.a) * u16::from(a)) / 255) as u8)
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t) as u8;
    Color::RGBA(lerp(a.r, b.r), lerp(a.g, b.g), lerp(a.b, b.b), lerp(a.a, b.a))
}

/// Rainbow color cycling with time, for the selection and blinking texts.
pub fn rainbow(t: f32) -> Color {
    let stops = [PINK, ORANGE, YELLOW, MINT, CYAN, LILAC, PINK];
    let t = t.rem_euclid(1.0) * 6.0;
    let index = t.floor() as usize;
    mix(stops[index], stops[index + 1], t.fract())
}

fn fcolor(color: Color) -> FColor {
    FColor {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: f32::from(color.a) / 255.0,
    }
}

fn color_at(stops: &Stops, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let ((a, from), (b, to)) = (pair[0], pair[1]);
        if t <= b {
            return mix(from, to, if b > a { (t - a) / (b - a) } else { 1.0 });
        }
    }
    stops.last().map_or(WHITE, |stop| stop.1)
}

struct Glyph {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

struct Atlas<'a> {
    texture: Texture<'a>,
    glyphs: HashMap<char, Glyph>,
    advance: f32,
    size: (u32, u32),
    /// Where the next glyph goes: x, y, height of the current row.
    cursor: (u32, u32, u32),
}

pub struct Sprites<'a> {
    pub glow: Texture<'a>,
    pub line: Texture<'a>,
    pub sun: Texture<'a>,
    pub noise: Vec<Texture<'a>>,
    pub vignette: Texture<'a>,
    pub sparkle: Texture<'a>,
    pub mascot: Vec<Texture<'a>>,
    pub shine: Texture<'a>,
    /// Fruits, treats, star, heart and coin (see `pixel::Sprite`), at the
    /// main resolution and the small one for tiny icons.
    pub pixels: Vec<Texture<'a>>,
    pub small: Vec<Texture<'a>>,
}

enum Art<'a> {
    Pending,
    Missing,
    Ready(Texture<'a>, u64),
}

pub struct Painter<'a> {
    creator: &'a TextureCreator<WindowContext>,
    font: Font,
    /// Japanese and anything else the arcade font lacks.
    fallback: Font,
    /// Interface language: English strings drawn are translated.
    pub lang: Lang,
    pub scale: f32,
    atlases: HashMap<u32, Atlas<'a>>,
    pub sprites: Sprites<'a>,
    scanlines: Option<(u32, Texture<'a>)>,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    pub hits: Vec<(FRect, Hit)>,
    art: HashMap<String, Art<'a>>,
    frame: u64,
}

pub fn texture<'a>(creator: &'a TextureCreator<WindowContext>, bitmap: &RgbaImage) -> Result<Texture<'a>> {
    let mut texture = creator.create_texture_static(PixelFormat::RGBA32, bitmap.width().max(1), bitmap.height().max(1))?;
    texture.update(None, bitmap.as_raw(), bitmap.width() as usize * 4)?;
    texture.set_blend_mode(BlendMode::Blend);
    texture.set_scale_mode(ScaleMode::Linear);
    Ok(texture)
}

fn pixel_texture<'a>(creator: &'a TextureCreator<WindowContext>, rows: &[&str], color: Paint) -> Result<Texture<'a>> {
    let height = rows.len() as u32;
    let width = rows.iter().map(|row| row.len()).max().unwrap_or(1) as u32;
    let bitmap = RgbaImage::from_fn(width, height, |x, y| {
        let lit = rows[y as usize].as_bytes().get(x as usize).is_some_and(|&c| c == b'#');
        let shade = rows[y as usize].as_bytes().get(x as usize).is_some_and(|&c| c == b'+');
        if lit {
            image::Rgba([color.0, color.1, color.2, 255])
        } else if shade {
            image::Rgba([255, 255, 255, 255])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    });
    let mut texture = texture(creator, &bitmap)?;
    texture.set_scale_mode(ScaleMode::Nearest);
    Ok(texture)
}

/// Peppi, the cabinet's mascot (a pizza slice, see pixel::mascot): 0 idle,
/// 1 blink, 2 happy, 3 wow, 4 asleep.
fn mascot(mood: usize) -> RgbaImage {
    pixel::mascot(mood, pixel::SIZE)
}

impl<'a> Painter<'a> {
    pub fn new(creator: &'a TextureCreator<WindowContext>, scale: f32) -> Result<Self> {
        let font = Font::from_bytes(
            include_bytes!("../../assets/PressStart2P-Regular.ttf").as_slice(),
            FontSettings::default(),
        )
        .map_err(|error| anyhow!(error))?;
        let fallback = Font::from_bytes(
            include_bytes!("../../assets/DotGothic16-Regular.ttf").as_slice(),
            FontSettings::default(),
        )
        .map_err(|error| anyhow!(error))?;
        let mut glow = texture(
            creator,
            &bake::sprite(128, 128, |x, y| {
                let d = ((x - 0.5).hypot(y - 0.5) * 2.0).min(1.0);
                Paint(255, 255, 255, ((1.0 - d).powf(2.2) * 255.0) as u8)
            }),
        )?;
        glow.set_blend_mode(BlendMode::Add);
        let mut line = texture(
            creator,
            &bake::sprite(4, 64, |_, y| {
                let d = ((y - 0.5) * 2.0).abs();
                Paint(255, 255, 255, ((1.0 - d).powf(2.5) * 255.0) as u8)
            }),
        )?;
        line.set_blend_mode(BlendMode::Add);
        let sun = texture(
            creator,
            &bake::sprite(384, 384, |x, y| {
                let d = (x - 0.5).hypot(y - 0.5);
                if d > 0.5 {
                    return Paint(0, 0, 0, 0);
                }
                let coverage = ((0.5 - d) * 384.0).clamp(0.0, 1.0);
                let color = ramp(
                    &[
                        (0.0, Paint::rgb(255, 245, 120)),
                        (0.45, Paint::rgb(255, 160, 40)),
                        (1.0, Paint::rgb(255, 40, 150)),
                    ],
                    y,
                );
                color.alpha((coverage * 255.0) as u8)
            }),
        )?;
        let mut seed = 0x2545_f491_u32;
        let mut noise = Vec::new();
        for _ in 0..4 {
            let bitmap = RgbaImage::from_fn(160, 120, |_, _| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let v = (seed >> 24) as u8;
                image::Rgba([v, v, v.saturating_add(20), 255])
            });
            let mut frame = texture(creator, &bitmap)?;
            frame.set_scale_mode(ScaleMode::Nearest);
            noise.push(frame);
        }
        let vignette = texture(
            creator,
            &bake::sprite(320, 180, |x, y| {
                let dx = (x - 0.5) * 2.0;
                let dy = (y - 0.5) * 2.0;
                let d = (dx * dx * 0.6 + dy * dy * 0.8).sqrt();
                Paint(0, 0, 10, ((d - 0.55).max(0.0) * 210.0).min(200.0) as u8)
            }),
        )?;
        let (mut pixels, mut small) = (Vec::new(), Vec::new());
        for sprite in Sprite::ALL {
            for (resolution, set) in [(pixel::SIZE, &mut pixels), (pixel::SMALL, &mut small)] {
                let mut art = texture(creator, &pixel::draw(sprite, resolution))?;
                art.set_scale_mode(ScaleMode::Nearest);
                set.push(art);
            }
        }
        let mut sparkle = texture(
            creator,
            &bake::sprite(64, 64, |x, y| {
                let (dx, dy) = ((x - 0.5).abs() * 2.0, (y - 0.5).abs() * 2.0);
                let star = (1.0 - (dx.sqrt() + dy.sqrt())).max(0.0) * 2.4;
                let core = (1.0 - (dx * dx + dy * dy).sqrt() * 3.0).max(0.0);
                Paint(255, 255, 255, ((star + core).min(1.0) * 255.0) as u8)
            }),
        )?;
        sparkle.set_blend_mode(BlendMode::Add);
        let mascot = (0..5)
            .map(|mood| {
                let mut texture = texture(creator, &mascot(mood))?;
                texture.set_scale_mode(ScaleMode::Nearest);
                Ok(texture)
            })
            .collect::<Result<Vec<_>>>()?;
        let mut shine = texture(
            creator,
            &bake::sprite(64, 64, |x, y| {
                let band = ((x + y * 0.6) * 1.0 - 0.35).abs();
                let v = (1.0 - band * 6.0).max(0.0) * 0.35 * (1.0 - y);
                Paint(255, 255, 255, (v * 255.0) as u8)
            }),
        )?;
        shine.set_blend_mode(BlendMode::Add);
        Ok(Self {
            creator,
            font,
            fallback,
            lang: Lang::En,
            scale,
            atlases: HashMap::new(),
            sprites: Sprites {
                glow,
                line,
                sun,
                noise,
                vignette,
                sparkle,
                mascot,
                shine,
                pixels,
                small,
            },
            scanlines: None,
            vertices: Vec::with_capacity(4096),
            indices: Vec::with_capacity(8192),
            hits: Vec::new(),
            art: HashMap::new(),
            frame: 0,
        })
    }

    pub fn begin(&mut self, scale: f32) {
        if (scale - self.scale).abs() > 0.01 {
            // The display changed: rebuild crisp text at the new density.
            self.atlases.clear();
            self.scanlines = None;
            self.scale = scale;
        }
        self.hits.clear();
        self.frame += 1;
    }

    pub fn hit(&mut self, area: FRect, hit: Hit) {
        self.hits.push((area, hit));
    }

    /// A window on top of everything: what is under it can no longer be clicked.
    pub fn clear_hits(&mut self) {
        self.hits.clear();
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(area, _)| x >= area.x && x < area.x + area.w && y >= area.y && y < area.y + area.h)
            .map(|(_, hit)| *hit)
    }

    // Text -------------------------------------------------------------------

    /// Glyph atlas for a text size, built at the screen's real pixel size.
    /// Characters the pixel font lacks (Japanese, rare accents) come from
    /// the fallback font and are added the first time they are drawn.
    fn atlas(&mut self, size: f32, text: &str) -> Result<&Atlas<'a>> {
        let px = (size * self.scale).round().max(6.0);
        let key = px as u32;
        if !self.atlases.contains_key(&key) {
            let chars: Vec<char> = if px > 90.0 {
                "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789#?!.:-+ ".chars().collect()
            } else {
                (32u8..=126)
                    .map(char::from)
                    .chain((0xA0u32..=0xFF).filter_map(char::from_u32))
                    .chain(['’', '‘', '“', '”', '—', '–', '…', '•'])
                    .filter(|&c| c == ' ' || self.font.lookup_glyph_index(c) != 0)
                    .collect()
            };
            let atlas = self.build_atlas(px, &chars)?;
            self.atlases.insert(key, atlas);
        }
        let missing: Vec<char> = {
            let atlas = &self.atlases[&key];
            let mut missing: Vec<char> = text
                .chars()
                .filter(|&c| c != ' ' && !atlas.glyphs.contains_key(&c) && !atlas.glyphs.contains_key(&c.to_ascii_uppercase()))
                .collect();
            missing.sort_unstable();
            missing.dedup();
            missing
        };
        if !missing.is_empty() && !self.add_glyphs(key, &missing)? {
            // Out of room: build the atlas again, bigger, with everything.
            let mut chars: Vec<char> = self.atlases[&key].glyphs.keys().copied().collect();
            chars.extend(missing);
            let atlas = self.build_atlas(px, &chars)?;
            self.atlases.insert(key, atlas);
        }
        self.atlases.get(&key).ok_or_else(|| anyhow!("atlas"))
    }

    /// Rasterize a character from the pixel font, or the fallback font.
    fn rasterize(&self, c: char, px: f32) -> Option<(fontdue::Metrics, Vec<u8>, bool)> {
        if let Some(accented) = self.capital_with_accent(c, px) {
            return Some((accented.0, accented.1, false));
        }
        if self.font.lookup_glyph_index(c) == 0 && c != ' ' && self.fallback.lookup_glyph_index(c) != 0 {
            // Japanese: crisp pixels, a little bolder, to sit with the arcade font.
            let (metrics, coverage) = self.fallback.rasterize(c, px);
            let grow = (px / 16.0).round().max(1.0) as usize;
            let width = metrics.width + grow;
            let mut bold = vec![0u8; width * metrics.height];
            for row in 0..metrics.height {
                for column in 0..metrics.width {
                    if coverage[row * metrics.width + column] > 90 {
                        for extra in 0..=grow {
                            bold[row * width + column + extra] = 255;
                        }
                    }
                }
            }
            let metrics = fontdue::Metrics { width, ..metrics };
            return Some((metrics, bold, true));
        }
        if self.font.lookup_glyph_index(c) != 0 || c == ' ' {
            let (metrics, bitmap) = self.font.rasterize(c, px);
            Some((metrics, bitmap, false))
        } else if self.fallback.lookup_glyph_index(c) != 0 {
            let (metrics, bitmap) = self.fallback.rasterize(c, px);
            Some((metrics, bitmap, true))
        } else {
            None
        }
    }

    /// The pixel font draws accented capitals squashed, like small letters.
    /// Build them from the capital and the accent of the small letter:
    /// É = E + the accent of é, Ç = C + the cedilla of ç.
    fn capital_with_accent(&self, c: char, px: f32) -> Option<(fontdue::Metrics, Vec<u8>)> {
        const BASES: &[(char, char)] = &[
            ('À', 'A'), ('Á', 'A'), ('Â', 'A'), ('Ä', 'A'), ('Ã', 'A'), ('Ç', 'C'), ('È', 'E'), ('É', 'E'), ('Ê', 'E'),
            ('Ë', 'E'), ('Ì', 'I'), ('Í', 'I'), ('Î', 'I'), ('Ï', 'I'), ('Ñ', 'N'), ('Ò', 'O'), ('Ó', 'O'), ('Ô', 'O'),
            ('Ö', 'O'), ('Õ', 'O'), ('Ù', 'U'), ('Ú', 'U'), ('Û', 'U'), ('Ü', 'U'), ('Ý', 'Y'),
        ];
        let base = BASES.iter().find(|(accented, _)| *accented == c)?.1;
        let small = c.to_lowercase().next()?;
        let small_base = base.to_ascii_lowercase();
        if self.font.lookup_glyph_index(small) == 0 {
            return None;
        }
        let (capital, capital_bitmap) = self.font.rasterize(base, px);
        let (marked, marked_bitmap) = self.font.rasterize(small, px);
        let (plain, _) = self.font.rasterize(small_base, px);
        // Rows of the small accented letter above / below its plain twin.
        let top = |m: &fontdue::Metrics| m.ymin + m.height as i32;
        let above = (top(&marked) - top(&plain)).max(0) as usize;
        let below = (plain.ymin - marked.ymin).max(0) as usize;
        let gap = (px / 8.0).round() as usize;
        let xmin = capital.xmin.min(marked.xmin);
        let width = ((capital.xmin + capital.width as i32).max(marked.xmin + marked.width as i32) - xmin) as usize;
        let height = above + if above > 0 { gap } else { 0 } + capital.height + below;
        let mut bitmap = vec![0u8; width * height];
        let mut copy = |source: &[u8], source_width: usize, rows: std::ops::Range<usize>, x: i32, y: usize| {
            for (offset, row) in rows.enumerate() {
                for column in 0..source_width {
                    let value = source[row * source_width + column];
                    let target = (y + offset) * width + (x - xmin) as usize + column;
                    if let Some(pixel) = bitmap.get_mut(target) {
                        *pixel = (*pixel).max(value);
                    }
                }
            }
        };
        let capital_y = above + if above > 0 { gap } else { 0 };
        copy(&marked_bitmap, marked.width, 0..above, marked.xmin, 0);
        copy(&capital_bitmap, capital.width, 0..capital.height, capital.xmin, capital_y);
        copy(&marked_bitmap, marked.width, marked.height - below..marked.height, marked.xmin, capital_y + capital.height);
        let metrics = fontdue::Metrics {
            xmin,
            ymin: capital.ymin - below as i32,
            width,
            height,
            ..capital
        };
        Some((metrics, bitmap))
    }

    fn glyph(&self, metrics: &fontdue::Metrics, fallback: bool, at: (u32, u32), size: (u32, u32), px: f32) -> Glyph {
        let ascent = self.font.horizontal_line_metrics(px).map_or(px, |metrics| metrics.ascent);
        let advance = self.font.metrics('A', px).advance_width;
        let (gx, gy) = at;
        let (width, height) = size;
        Glyph {
            u0: gx as f32 / width as f32,
            v0: gy as f32 / height as f32,
            u1: (gx + metrics.width as u32) as f32 / width as f32,
            v1: (gy + metrics.height as u32) as f32 / height as f32,
            // Fallback glyphs are centered in the square pixel-font cell.
            x: if fallback { ((advance - metrics.width as f32) / 2.0).max(0.0) } else { metrics.xmin as f32 },
            y: if fallback {
                ascent * 0.94 - (metrics.height as f32 + metrics.ymin as f32)
            } else {
                ascent - (metrics.height as f32 + metrics.ymin as f32)
            },
            w: metrics.width as f32,
            h: metrics.height as f32,
        }
    }

    fn build_atlas(&self, px: f32, chars: &[char]) -> Result<Atlas<'a>> {
        let rendered: Vec<(char, fontdue::Metrics, Vec<u8>, bool)> = chars
            .iter()
            .filter_map(|&c| self.rasterize(c, px).map(|(metrics, bitmap, fallback)| (c, metrics, bitmap, fallback)))
            .collect();
        let width: u32 = if px > 40.0 { 2048 } else { 1024 };
        let (mut x, mut y, mut row) = (1u32, 1u32, 0u32);
        let mut places = Vec::new();
        for (_, metrics, _, _) in &rendered {
            let (w, h) = (metrics.width as u32, metrics.height as u32);
            if x + w + 2 > width {
                x = 1;
                y += row + 2;
                row = 0;
            }
            places.push((x, y));
            x += w + 2;
            row = row.max(h);
        }
        // Room for a few more rows of characters added later.
        let spare = (px as u32 + 4) * 4;
        let height = (y + row + 2 + spare).next_power_of_two().min(4096);
        let mut bitmap = RgbaImage::new(width, height);
        let mut glyphs = HashMap::new();
        for ((c, metrics, coverage, fallback), &(gx, gy)) in rendered.iter().zip(&places) {
            for row in 0..metrics.height {
                for column in 0..metrics.width {
                    let (px_x, px_y) = (gx + column as u32, gy + row as u32);
                    if px_x < width && px_y < height {
                        bitmap.put_pixel(px_x, px_y, image::Rgba([255, 255, 255, coverage[row * metrics.width + column]]));
                    }
                }
            }
            glyphs.insert(*c, self.glyph(metrics, *fallback, (gx, gy), (width, height), px));
        }
        let advance = self.font.metrics('A', px).advance_width;
        let mut texture = texture(self.creator, &bitmap)?;
        texture.set_scale_mode(ScaleMode::Nearest);
        Ok(Atlas { texture, glyphs, advance, size: (width, height), cursor: (x, y, row) })
    }

    /// Add characters to an atlas in place. False when it is full.
    fn add_glyphs(&mut self, key: u32, chars: &[char]) -> Result<bool> {
        let px = key as f32;
        for &c in chars {
            let Some((metrics, coverage, fallback)) = self.rasterize(c, px) else {
                // Nothing can draw it: remember it as a blank.
                let atlas = self.atlases.get_mut(&key).ok_or_else(|| anyhow!("atlas"))?;
                atlas.glyphs.insert(c, Glyph { u0: 0.0, v0: 0.0, u1: 0.0, v1: 0.0, x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
                continue;
            };
            let (width, height) = self.atlases[&key].size;
            let (mut x, mut y, mut row) = self.atlases[&key].cursor;
            let (w, h) = (metrics.width as u32, metrics.height as u32);
            if x + w + 2 > width {
                x = 1;
                y += row + 2;
                row = 0;
            }
            if y + h + 2 > height {
                return Ok(false);
            }
            let glyph = self.glyph(&metrics, fallback, (x, y), (width, height), px);
            if w > 0 && h > 0 {
                let mut pixels = Vec::with_capacity((w * h * 4) as usize);
                for value in coverage {
                    pixels.extend_from_slice(&[255, 255, 255, value]);
                }
                let atlas = self.atlases.get_mut(&key).ok_or_else(|| anyhow!("atlas"))?;
                atlas.texture.update(Some(sdl3::rect::Rect::new(x as i32, y as i32, w, h)), &pixels, w as usize * 4)?;
            }
            let atlas = self.atlases.get_mut(&key).ok_or_else(|| anyhow!("atlas"))?;
            atlas.glyphs.insert(c, glyph);
            atlas.cursor = (x + w + 2, y, row.max(h));
        }
        Ok(true)
    }

    /// Width of a string in logical pixels.
    pub fn measure(&self, text: &str, size: f32) -> f32 {
        let text = lookup(self.lang, text);
        let px = (size * self.scale).round().max(6.0);
        text.chars().count() as f32 * px / self.scale
    }

    /// Cut a string to fit `width`, ending with "..".
    pub fn fit(&self, text: &str, size: f32, width: f32) -> String {
        let text = lookup(self.lang, text);
        let px = (size * self.scale).round().max(6.0) / self.scale;
        let max = (width / px).floor().max(2.0) as usize;
        if text.chars().count() <= max {
            text.into_owned()
        } else {
            let mut cut: String = text.chars().take(max.saturating_sub(2)).collect();
            cut = cut.trim_end().to_owned();
            cut.push_str("..");
            cut
        }
    }

    /// Draw text with its top-left (or center/right) at x, y. Returns its width.
    pub fn text(
        &mut self,
        canvas: &mut WindowCanvas,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: Fill<'_>,
        align: Align,
    ) -> Result<f32> {
        let scale = self.scale;
        let text = lookup(self.lang, text);
        let text = text.as_ref();
        let mut vertices = std::mem::take(&mut self.vertices);
        let mut indices = std::mem::take(&mut self.indices);
        vertices.clear();
        indices.clear();
        let atlas = self.atlas(size, text)?;
        let advance = atlas.advance / scale;
        let count = text.chars().count();
        let width = count as f32 * advance;
        let left = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let box_height = size * 0.875;
        for (index, c) in text.chars().enumerate() {
            let c = match c {
                'à' | 'â' | 'ä' if !atlas.glyphs.contains_key(&c) => 'a',
                other => other,
            };
            let glyph = atlas
                .glyphs
                .get(&c)
                .or_else(|| atlas.glyphs.get(&c.to_ascii_uppercase()))
                .or_else(|| atlas.glyphs.get(&'?'));
            let Some(glyph) = glyph else { continue };
            if glyph.w <= 0.0 {
                continue;
            }
            let x0 = left + index as f32 * advance + glyph.x / scale;
            let y0 = y + glyph.y / scale;
            let (x1, y1) = (x0 + glyph.w / scale, y0 + glyph.h / scale);
            push_quad(
                &mut vertices,
                &mut indices,
                (x0, y0, x1, y1),
                Some((glyph.u0, glyph.v0, glyph.u1, glyph.v1)),
                fill,
                (y, box_height),
            );
        }
        let result = if vertices.is_empty() {
            Ok(())
        } else {
            canvas.render_geometry(&vertices, Some(&atlas.texture), VertexIndices::U32(&indices))
        };
        self.vertices = vertices;
        self.indices = indices;
        result?;
        Ok(width)
    }

    /// Text with a hard drop shadow, like an arcade title.
    pub fn label(
        &mut self,
        canvas: &mut WindowCanvas,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: Fill<'_>,
        align: Align,
    ) -> Result<f32> {
        let offset = (size / 8.0).max(1.0);
        self.text(canvas, text, x + offset, y + offset, size, Fill::Solid(alpha(DEEP, 220)), align)?;
        self.text(canvas, text, x, y, size, fill, align)
    }

    // Shapes -----------------------------------------------------------------

    pub fn fill(&mut self, canvas: &mut WindowCanvas, area: FRect, color: Color) -> Result<()> {
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.set_draw_color(color);
        canvas.fill_rect(area)?;
        Ok(())
    }

    /// A tiny arcade panel, two rows of three buttons with one lit: how the
    /// screen points at an unlabelled button on a cabinet.
    pub fn panel_buttons(&mut self, canvas: &mut WindowCanvas, x: f32, y: f32, lit: usize, on: Color, off: Color) -> Result<()> {
        for index in 0..6 {
            let left = x + (index % 3) as f32 * 9.0;
            let top = y + (index / 3) as f32 * 9.0;
            let color = if index == lit { on } else { off };
            self.fill(canvas, rect(left + 1.0, top, 5.0, 7.0), color)?;
            self.fill(canvas, rect(left, top + 1.0, 7.0, 5.0), color)?;
        }
        Ok(())
    }

    /// Vertical gradient.
    pub fn gradient(&mut self, canvas: &mut WindowCanvas, area: FRect, stops: &Stops) -> Result<()> {
        let mut vertices = std::mem::take(&mut self.vertices);
        let mut indices = std::mem::take(&mut self.indices);
        vertices.clear();
        indices.clear();
        push_quad(
            &mut vertices,
            &mut indices,
            (area.x, area.y, area.x + area.w, area.y + area.h),
            None,
            Fill::Stops(stops),
            (area.y, area.h),
        );
        canvas.set_blend_mode(BlendMode::Blend);
        let result = canvas.render_geometry(&vertices, None, VertexIndices::U32(&indices));
        self.vertices = vertices;
        self.indices = indices;
        result?;
        Ok(())
    }

    /// Horizontal gradient between two colors.
    pub fn sweep(&mut self, canvas: &mut WindowCanvas, area: FRect, left: Color, right: Color) -> Result<()> {
        let (x0, y0, x1, y1) = (area.x, area.y, area.x + area.w, area.y + area.h);
        let vertex = |x: f32, y: f32, color: Color| Vertex {
            position: FPoint::new(x, y),
            color: fcolor(color),
            tex_coord: FPoint::new(0.0, 0.0),
        };
        let vertices = [
            vertex(x0, y0, left),
            vertex(x1, y0, right),
            vertex(x1, y1, right),
            vertex(x0, y1, left),
        ];
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.render_geometry(&vertices, None, VertexIndices::U32(&[0, 1, 2, 0, 2, 3]))?;
        Ok(())
    }

    /// Filled triangle (arrows, cursors).
    pub fn triangle(&mut self, canvas: &mut WindowCanvas, points: [(f32, f32); 3], color: Color) -> Result<()> {
        let vertices = points.map(|(x, y)| Vertex {
            position: FPoint::new(x, y),
            color: fcolor(color),
            tex_coord: FPoint::new(0.0, 0.0),
        });
        canvas.set_blend_mode(BlendMode::Blend);
        canvas.render_geometry(&vertices, None, VertexIndices::Sequential)?;
        Ok(())
    }

    /// Many small colored rectangles in one draw call (stars, grid, confetti).
    pub fn batch(&mut self, canvas: &mut WindowCanvas, quads: &[(FRect, Color)], blend: BlendMode) -> Result<()> {
        if quads.is_empty() {
            return Ok(());
        }
        let mut vertices = std::mem::take(&mut self.vertices);
        let mut indices = std::mem::take(&mut self.indices);
        vertices.clear();
        indices.clear();
        for (area, color) in quads {
            push_quad(
                &mut vertices,
                &mut indices,
                (area.x, area.y, area.x + area.w, area.y + area.h),
                None,
                Fill::Solid(*color),
                (area.y, area.h),
            );
        }
        canvas.set_blend_mode(blend);
        let result = canvas.render_geometry(&vertices, None, VertexIndices::U32(&indices));
        canvas.set_blend_mode(BlendMode::Blend);
        self.vertices = vertices;
        self.indices = indices;
        result?;
        Ok(())
    }

    /// Thin lines as quads, in one draw call.
    pub fn lines(&mut self, canvas: &mut WindowCanvas, lines: &[((f32, f32), (f32, f32), f32, Color)]) -> Result<()> {
        let mut vertices = std::mem::take(&mut self.vertices);
        let mut indices = std::mem::take(&mut self.indices);
        vertices.clear();
        indices.clear();
        for &((x0, y0), (x1, y1), width, color) in lines {
            let (dx, dy) = (x1 - x0, y1 - y0);
            let length = dx.hypot(dy).max(0.001);
            let (nx, ny) = (-dy / length * width / 2.0, dx / length * width / 2.0);
            let base = vertices.len() as u32;
            for (x, y) in [(x0 + nx, y0 + ny), (x1 + nx, y1 + ny), (x1 - nx, y1 - ny), (x0 - nx, y0 - ny)] {
                vertices.push(Vertex {
                    position: FPoint::new(x, y),
                    color: fcolor(color),
                    tex_coord: FPoint::new(0.0, 0.0),
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        canvas.set_blend_mode(BlendMode::Blend);
        let result = canvas.render_geometry(&vertices, None, VertexIndices::U32(&indices));
        self.vertices = vertices;
        self.indices = indices;
        result?;
        Ok(())
    }

    /// Chunky 8-bit frame: a thick border with notched corners. `glow`
    /// (kept from the neon days) adds an outer ring for active elements.
    pub fn neon(&mut self, canvas: &mut WindowCanvas, area: FRect, color: Color, glow: f32) -> Result<()> {
        let mut quads = Vec::with_capacity(8);
        frame_quads(&mut quads, area, 3.0, color);
        if glow >= 10.0 {
            let ring = rect(area.x - 5.0, area.y - 5.0, area.w + 10.0, area.h + 10.0);
            frame_quads(&mut quads, ring, 2.0, alpha(color, 110));
        }
        self.batch(canvas, &quads, BlendMode::Blend)
    }

    /// A card: drop shadow, flat fill, chunky border.
    pub fn card(&mut self, canvas: &mut WindowCanvas, area: FRect, fill: Color, border: Color) -> Result<()> {
        let notch = 3.0;
        let shadow = rect(area.x + 6.0, area.y + 6.0, area.w, area.h);
        self.batch(
            canvas,
            &[
                (rect(shadow.x + notch, shadow.y, shadow.w - notch * 2.0, shadow.h), alpha(SHADOW, 170)),
                (rect(shadow.x, shadow.y + notch, notch, shadow.h - notch * 2.0), alpha(SHADOW, 170)),
                (rect(shadow.x + shadow.w - notch, shadow.y + notch, notch, shadow.h - notch * 2.0), alpha(SHADOW, 170)),
                (rect(area.x + notch, area.y + notch, area.w - notch * 2.0, area.h - notch * 2.0), fill),
            ],
            BlendMode::Blend,
        )?;
        self.neon(canvas, area, border, 0.0)
    }

    /// A pixel sprite (fruit, star, heart, coin) centered on cx, cy.
    pub fn sprite(&mut self, canvas: &mut WindowCanvas, which: Sprite, cx: f32, cy: f32, size: f32, alpha_mod: u8) -> Result<()> {
        // Whole screen pixels per sprite pixel keep the art crisp; tiny
        // icons use the small version rather than skipping pixels.
        let physical = size * self.scale;
        let (set, resolution) = if physical >= pixel::SIZE as f32 * 0.85 {
            (&mut self.sprites.pixels, pixel::SIZE)
        } else {
            (&mut self.sprites.small, pixel::SMALL)
        };
        let unit = (physical / resolution as f32).round().max(1.0) / self.scale;
        let size = unit * resolution as f32;
        let texture = &mut set[which.index()];
        texture.set_alpha_mod(alpha_mod);
        let x = ((cx - size / 2.0) * self.scale).round() / self.scale;
        let y = ((cy - size / 2.0) * self.scale).round() / self.scale;
        canvas.copy(texture, None, rect(x, y, size, size))?;
        Ok(())
    }

    /// Soft round light (sun halo, sparkles, button glow).
    pub fn glow(&mut self, canvas: &mut WindowCanvas, cx: f32, cy: f32, rx: f32, ry: f32, color: Color) -> Result<()> {
        let texture = &mut self.sprites.glow;
        texture.set_color_mod(color.r, color.g, color.b);
        texture.set_alpha_mod(color.a);
        canvas.copy(texture, None, rect(cx - rx, cy - ry, rx * 2.0, ry * 2.0))?;
        Ok(())
    }

    pub fn sparkle(&mut self, canvas: &mut WindowCanvas, cx: f32, cy: f32, size: f32, color: Color) -> Result<()> {
        let texture = &mut self.sprites.sparkle;
        texture.set_color_mod(color.r, color.g, color.b);
        texture.set_alpha_mod(color.a);
        canvas.copy(texture, None, rect(cx - size / 2.0, cy - size / 2.0, size, size))?;
        Ok(())
    }

    pub fn icon(&mut self, canvas: &mut WindowCanvas, which: Icon, x: f32, y: f32, size: f32, alpha_mod: u8) -> Result<()> {
        let sprite = match which {
            Icon::Heart => Sprite::Heart,
            Icon::Star => Sprite::Star,
        };
        self.sprite(canvas, sprite, x + size / 2.0, y + size / 2.0, size, alpha_mod)
    }

    /// Peppi standing on (cx, cy), about `size` tall, squashed for hops.
    pub fn mascot(&mut self, canvas: &mut WindowCanvas, mood: usize, cx: f32, cy: f32, size: f32, squash: f32) -> Result<()> {
        // Whole screen pixels per art pixel, as for the fruits: crisp.
        let physical = size * self.scale;
        let unit = (physical / pixel::SIZE as f32).round().max(1.0) / self.scale;
        let size = unit * pixel::SIZE as f32;
        let texture = &mut self.sprites.mascot[mood.min(4)];
        let (w, h) = (size * (1.0 + squash), size * (1.0 - squash));
        let snap = |value: f32| (value * self.scale).round() / self.scale;
        canvas.copy(texture, None, rect(snap(cx - w / 2.0), snap(cy - h), snap(w), snap(h)))?;
        Ok(())
    }

    pub fn noise(&mut self, canvas: &mut WindowCanvas, area: FRect, time: f32, tint: Color) -> Result<()> {
        let index = ((time * 20.0) as usize) % self.sprites.noise.len();
        let texture = &mut self.sprites.noise[index];
        texture.set_color_mod(tint.r, tint.g, tint.b);
        texture.set_alpha_mod(tint.a);
        canvas.copy(texture, None, area)?;
        Ok(())
    }

    pub fn sun(&mut self, canvas: &mut WindowCanvas, area: FRect) -> Result<()> {
        canvas.copy(&self.sprites.sun, None, area)?;
        Ok(())
    }

    pub fn shine(&mut self, canvas: &mut WindowCanvas, area: FRect) -> Result<()> {
        canvas.copy(&self.sprites.shine, None, area)?;
        Ok(())
    }

    pub fn vignette(&mut self, canvas: &mut WindowCanvas, area: FRect) -> Result<()> {
        canvas.copy(&self.sprites.vignette, None, area)?;
        Ok(())
    }

    /// CRT scanlines over the whole screen: one stretched texture.
    pub fn scanlines(&mut self, canvas: &mut WindowCanvas, strength: u8) -> Result<()> {
        let rows = (H * self.scale).round().max(1.0) as u32;
        if self.scanlines.as_ref().is_none_or(|(height, _)| *height != rows) {
            let period = if self.scale >= 2.5 { 4 } else if self.scale >= 1.4 { 3 } else { 2 };
            let bitmap = RgbaImage::from_fn(1, rows, |_, y| {
                image::Rgba([0, 0, 0, if y % period == period - 1 { 255 } else { 0 }])
            });
            let mut texture = texture(self.creator, &bitmap)?;
            texture.set_scale_mode(ScaleMode::Nearest);
            self.scanlines = Some((rows, texture));
        }
        if let Some((_, texture)) = &mut self.scanlines {
            texture.set_alpha_mod(strength);
            canvas.copy(texture, None, rect(0.0, 0.0, W, H))?;
        }
        Ok(())
    }

    // Game pictures ----------------------------------------------------------

    /// Whether a picture is known, missing, or must be requested.
    pub fn art_state(&self, name: &str) -> ArtState {
        match self.art.get(name) {
            None => ArtState::Unknown,
            Some(Art::Pending) => ArtState::Loading,
            Some(Art::Missing) => ArtState::Missing,
            Some(Art::Ready(..)) => ArtState::Ready,
        }
    }

    pub fn art_requested(&mut self, name: &str) {
        self.art.insert(name.to_owned(), Art::Pending);
    }

    pub fn art_forget(&mut self, name: &str) {
        self.art.remove(name);
    }

    pub fn art_loaded(&mut self, loaded: super::art::Loaded) -> Result<()> {
        match loaded {
            super::art::Loaded::Picture(name, bitmap) => {
                let texture = texture(self.creator, &bitmap)?;
                self.art.insert(name, Art::Ready(texture, self.frame));
                // Keep memory bounded: drop the least recently shown pictures.
                let ready = self.art.values().filter(|art| matches!(art, Art::Ready(..))).count();
                if ready > 48 {
                    let mut ages: Vec<(u64, String)> = self
                        .art
                        .iter()
                        .filter_map(|(name, art)| match art {
                            Art::Ready(_, used) => Some((*used, name.clone())),
                            _ => None,
                        })
                        .collect();
                    ages.sort();
                    for (_, name) in ages.into_iter().take(ready - 40) {
                        self.art.remove(&name);
                    }
                }
            }
            super::art::Loaded::Missing(name) => {
                self.art.insert(name, Art::Missing);
            }
            super::art::Loaded::Skipped(name) => {
                self.art.remove(&name);
            }
        }
        Ok(())
    }

    /// Draw a game's picture fitted inside `area` (letterboxed), optionally
    /// zoomed for the attract mode. Returns false when it is not loaded.
    pub fn art(&mut self, canvas: &mut WindowCanvas, name: &str, area: FRect, zoom: f32, pan: (f32, f32), alpha_mod: u8) -> Result<bool> {
        let frame = self.frame;
        let Some(Art::Ready(texture, used)) = self.art.get_mut(name) else {
            return Ok(false);
        };
        *used = frame;
        let query = texture.query();
        let (tw, th) = (query.width as f32, query.height as f32);
        // Arcade pictures are 4:3 (or 3:4) displays stored at odd pixel sizes.
        let aspect = if th > tw { 3.0 / 4.0 } else { 4.0 / 3.0 };
        let (mut w, mut h) = if area.w / area.h > aspect {
            (area.h * aspect, area.h)
        } else {
            (area.w, area.w / aspect)
        };
        w *= zoom;
        h *= zoom;
        let x = area.x + (area.w - w) / 2.0 + pan.0 * (w - area.w).max(0.0) / 2.0;
        let y = area.y + (area.h - h) / 2.0 + pan.1 * (h - area.h).max(0.0) / 2.0;
        texture.set_alpha_mod(alpha_mod);
        // Clip to the area by cropping the source rectangle.
        let (cx0, cy0) = (x.max(area.x), y.max(area.y));
        let (cx1, cy1) = ((x + w).min(area.x + area.w), (y + h).min(area.y + area.h));
        if cx1 <= cx0 || cy1 <= cy0 {
            return Ok(true);
        }
        let source = rect(
            (cx0 - x) / w * tw,
            (cy0 - y) / h * th,
            (cx1 - cx0) / w * tw,
            (cy1 - cy0) / h * th,
        );
        canvas.copy(texture, source, rect(cx0, cy0, cx1 - cx0, cy1 - cy0))?;
        Ok(true)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ArtState {
    Unknown,
    Loading,
    Missing,
    Ready,
}

#[derive(Clone, Copy)]
pub enum Icon {
    Heart,
    Star,
}

/// Border quads of a frame `t` thick, corners left out (the 8-bit notch).
fn frame_quads(quads: &mut Vec<(FRect, Color)>, area: FRect, t: f32, color: Color) {
    let (x0, y0, x1, y1) = (area.x, area.y, area.x + area.w, area.y + area.h);
    quads.push((rect(x0 + t, y0, x1 - x0 - t * 2.0, t), color));
    quads.push((rect(x0 + t, y1 - t, x1 - x0 - t * 2.0, t), color));
    quads.push((rect(x0, y0 + t, t, y1 - y0 - t * 2.0), color));
    quads.push((rect(x1 - t, y0 + t, t, y1 - y0 - t * 2.0), color));
}

/// Push a rectangle, split in horizontal bands where the gradient has stops,
/// with optional texture coordinates.
fn push_quad(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    (x0, y0, x1, y1): (f32, f32, f32, f32),
    uv: Option<(f32, f32, f32, f32)>,
    fill: Fill<'_>,
    (box_top, box_height): (f32, f32),
) {
    let (u0, v0, u1, v1) = uv.unwrap_or((0.0, 0.0, 0.0, 0.0));
    let mut rows: Vec<(f32, Color)> = Vec::with_capacity(6);
    match fill {
        Fill::Solid(color) => {
            rows.push((y0, color));
            rows.push((y1, color));
        }
        Fill::Stops(stops) => {
            let t = |y: f32| (y - box_top) / box_height.max(0.001);
            let (t0, t1) = (t(y0), t(y1));
            rows.push((y0, color_at(stops, t0)));
            for &(position, color) in stops {
                if position > t0 && position < t1 {
                    rows.push((box_top + position * box_height, color));
                }
            }
            rows.push((y1, color_at(stops, t1)));
        }
    }
    let v_at = |y: f32| if y1 > y0 { v0 + (y - y0) / (y1 - y0) * (v1 - v0) } else { v0 };
    for pair in rows.windows(2) {
        let ((ya, ca), (yb, cb)) = (pair[0], pair[1]);
        if yb - ya <= 0.0 {
            continue;
        }
        let base = vertices.len() as u32;
        for (x, y, u, color) in [(x0, ya, u0, ca), (x1, ya, u1, ca), (x1, yb, u1, cb), (x0, yb, u0, cb)] {
            vertices.push(Vertex {
                position: FPoint::new(x, y),
                color: fcolor(color),
                tex_coord: FPoint::new(u, v_at(y)),
            });
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

pub fn snapshot(canvas: &WindowCanvas, path: &Path) -> Result<()> {
    let surface = canvas.read_pixels(None)?.convert_format(PixelFormat::RGBA32)?;
    let (width, height) = surface.size();
    let row = width as usize * 4;
    let pitch = surface.pitch() as usize;
    let pixels: Vec<u8> = surface.with_lock(|bytes| {
        bytes
            .chunks_exact(pitch)
            .take(height as usize)
            .flat_map(|line| &line[..row])
            .copied()
            .collect()
    });
    image::save_buffer(path, &pixels, width, height, image::ColorType::Rgba8)?;
    Ok(())
}

/// Deterministic pseudo-random numbers for decoration.
pub fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 65535.0
}

pub fn wave(time: f32, speed: f32) -> f32 {
    (time * speed * TAU).sin()
}
