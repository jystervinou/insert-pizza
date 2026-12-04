//! Game mods: changes the owner's AI makes inside a game (texts, colours,
//! graphics, values in memory), kept per game and applied at every launch.
//! The ROM files are never touched: MAME applies the changes in memory while
//! the game runs, so switching a mod off gives the original game back.
//!
//! Mods live in the settings database, so setups and the power-cut copies
//! keep them like everything else.

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, params};
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_MODS: usize = 20;
/// "rgb": "rainbow": twelve hues, all bright.
const RAINBOW: [u32; 12] = [
    0xff0000, 0xff7f00, 0xffd000, 0xc8ff00, 0x40ff40, 0x00ffa0, 0x00e0ff, 0x0080ff, 0x4040ff, 0xa040ff, 0xff40ff, 0xff0090,
];
const MAX_CHANGES: usize = 256;
const MAX_BYTES: usize = 65536;

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    /// Replace every occurrence of `find` in a memory region (ROM, graphics,
    /// colour PROMs) with `replace`.
    Replace { region: String, find: Vec<u8>, replace: Vec<u8> },
    /// Write `bytes` at `offset` in a region; `was`, when given, must be
    /// there first (another version of the game is left alone).
    Write { region: String, offset: u64, bytes: Vec<u8>, was: Option<Vec<u8>> },
    /// Write `bytes` at `address` in a CPU's address space (work RAM...),
    /// once or at every frame.
    Poke { cpu: String, space: String, address: u64, bytes: Vec<u8>, every_frame: bool },
    /// Whenever the game writes at `address` (8-bit CPUs), write `bytes`
    /// instead; with `when`, only when the game writes those values. Changes
    /// what the game decides at every frame: a sprite's colour, a speed...
    Intercept { cpu: String, space: String, address: u64, bytes: Vec<u8>, when: Option<Vec<u8>> },
    /// Point a pen at another entry of the palette's colour table, to give
    /// something its own colours (see `Color` with indirect false).
    PenLink { palette: String, pen: u32, entry: u32 },
    /// Change one colour of a palette: an entry of its colour table
    /// (`indirect`, what most 80s boards use) or a pen. None: the table when
    /// the palette has one. Several colours take turns, `frames` frames each
    /// (a rainbow).
    Color { palette: String, index: u32, indirect: Option<bool>, colors: Vec<u32>, frames: u32 },
    /// A picture over the game (a portrait, a logo...): `png` holds one
    /// pixel per block. `x`, `y` and `width` are fractions of the game's
    /// screen. Shown all the time, or for `seconds` each time `when` fires.
    Sticker { png: Vec<u8>, x: f64, y: f64, width: f64, when: Option<Trigger>, seconds: f64 },
    /// A voice line (a WAV made by media::speak with `voice`), played when
    /// `when` fires.
    Say { text: String, voice: String, wav: Vec<u8>, when: Trigger },
    /// Pixels painted into graphics in a memory region (sprites, tiles,
    /// letters), laid out as `layout` says, from `offset` bytes in: `rows`
    /// of pens from (x, y) of tile `tile`, None keeps a pixel.
    Draw { region: String, offset: u64, layout: Layout, tile: u64, x: u32, y: u32, rows: Vec<Vec<Option<u8>>> },
}

/// Where the pixels of graphics are in memory, as MAME's gfx_layout says
/// it: bit offsets, bit 0 being the top bit of the first byte. A pixel's
/// pen has one bit per plane, plane 0 the top one; pixel (x, y) of tile n
/// starts at n * increment + xs[x] + ys[y], plus each plane's offset.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    pub planes: Vec<Offset>,
    pub xs: Vec<u64>,
    pub ys: Vec<u64>,
    pub increment: u64,
}

/// A plane offset: in bits, or a fraction of the region (RGN_FRAC).
#[derive(Debug, Clone, PartialEq)]
pub enum Offset {
    Bits(u64),
    Fraction { numerator: u64, denominator: u64, plus: u64 },
}

fn parse_offset(value: &Value) -> Result<Offset> {
    if let Some(bits) = value.as_u64() {
        return Ok(Offset::Bits(bits));
    }
    let text: String = value.as_str().context("plane offsets are numbers or \"RGN_FRAC(1,3)\"")?.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(rest) = text.strip_prefix("RGN_FRAC(") {
        let (fraction, plus) = rest.split_once(')').context("RGN_FRAC(a,b)")?;
        let (numerator, denominator) = fraction.split_once(',').context("RGN_FRAC(a,b)")?;
        let plus = match plus.strip_prefix('+') {
            Some(plus) => number(&json!(plus), "plane offset")?,
            None if plus.is_empty() => 0,
            None => bail!("plane offsets look like RGN_FRAC(1,3) or RGN_FRAC(1,2)+4"),
        };
        let (numerator, denominator): (u64, u64) = (numerator.parse()?, denominator.parse()?);
        ensure!(denominator > 0 && numerator < denominator, "RGN_FRAC(a,b): a smaller than b");
        return Ok(Offset::Fraction { numerator, denominator, plus });
    }
    Ok(Offset::Bits(number(&json!(text), "plane offset")?))
}

fn offset_json(offset: &Offset) -> Value {
    match offset {
        Offset::Bits(bits) => json!(bits),
        Offset::Fraction { numerator, denominator, plus: 0 } => json!(format!("RGN_FRAC({numerator},{denominator})")),
        Offset::Fraction { numerator, denominator, plus } => json!(format!("RGN_FRAC({numerator},{denominator})+{plus}")),
    }
}

/// A layout as the AI gives it: {layout: {width, height, planes, x, y,
/// increment}} copied from a gfx_layout of MAME's source, or {packed:
/// {bpp, width, height, row_bytes?, word_bytes?, byte_order?}} for pixels
/// side by side, top pixel first in each word.
pub fn parse_layout(value: &Value) -> Result<Layout> {
    let count = |values: &Value, what: &str| -> Result<Vec<u64>> {
        values
            .as_array()
            .with_context(|| format!("{what} is a list of bit offsets"))?
            .iter()
            .map(|value| number(value, what))
            .collect()
    };
    if let Some(layout) = value.get("layout").filter(|layout| !layout.is_null()) {
        let field = |key: &str| layout.get(key).with_context(|| format!("layout.{key} is required"));
        let planes: Vec<Offset> = field("planes")?
            .as_array()
            .context("layout.planes is a list of bit offsets")?
            .iter()
            .map(parse_offset)
            .collect::<Result<_>>()?;
        let xs = count(field("x")?, "layout.x")?;
        let ys = count(field("y")?, "layout.y")?;
        let width = layout.get("width").and_then(Value::as_u64).unwrap_or(xs.len() as u64) as u32;
        let height = layout.get("height").and_then(Value::as_u64).unwrap_or(ys.len() as u64) as u32;
        ensure!((1..=8).contains(&planes.len()), "layout.planes: 1 to 8 planes");
        ensure!(xs.len() == width as usize && ys.len() == height as usize, "layout.x and layout.y need one offset per pixel column and row");
        ensure!((1..=1024).contains(&width) && (1..=1024).contains(&height), "1 to 1024 pixels across and down");
        let increment = number(field("increment")?, "layout.increment")?;
        return Ok(Layout { width, height, planes, xs, ys, increment });
    }
    let packed = value.get("packed").context("Give layout (like MAME's gfx_layout) or packed")?;
    let get = |key: &str| packed.get(key).and_then(Value::as_u64);
    let bpp = get("bpp").context("packed.bpp is required")?;
    ensure!([1, 2, 4, 8].contains(&bpp), "packed.bpp: 1, 2, 4 or 8");
    let width = get("width").context("packed.width is required")?;
    let height = get("height").context("packed.height is required")?;
    ensure!((1..=1024).contains(&width) && (1..=1024).contains(&height), "1 to 1024 pixels across and down");
    let word = get("word_bytes").unwrap_or(1);
    ensure!([1, 2, 4, 8].contains(&word), "packed.word_bytes: 1, 2, 4 or 8");
    let little = match packed.get("byte_order").and_then(Value::as_str).unwrap_or("big") {
        "big" => false,
        "little" => true,
        _ => bail!("packed.byte_order is big or little"),
    };
    let row_bytes = get("row_bytes").unwrap_or((width * bpp).div_ceil(8));
    let word_bits = 8 * word;
    let per_word = word_bits / bpp;
    let xs = (0..width)
        .map(|x| {
            // The pen's top bit, as a bit of the word's value, then in memory.
            let value_bit = word_bits - bpp * (x % per_word) - 1;
            let byte = if little { value_bit / 8 } else { word - 1 - value_bit / 8 };
            (x / per_word) * word_bits + byte * 8 + (7 - value_bit % 8)
        })
        .collect();
    Ok(Layout {
        width: width as u32,
        height: height as u32,
        planes: (0..bpp).map(Offset::Bits).collect(),
        xs,
        ys: (0..height).map(|y| y * row_bytes * 8).collect(),
        increment: get("tile_bytes").unwrap_or(height * row_bytes) * 8,
    })
}

pub fn layout_json(layout: &Layout) -> Value {
    json!({ "layout": {
        "width": layout.width,
        "height": layout.height,
        "planes": layout.planes.iter().map(offset_json).collect::<Vec<_>>(),
        "x": layout.xs,
        "y": layout.ys,
        "increment": layout.increment,
    } })
}

pub fn layout_lua(layout: &Layout) -> String {
    let list = |values: &[u64]| values.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
    let planes: Vec<String> = layout
        .planes
        .iter()
        .map(|plane| match plane {
            Offset::Bits(bits) => bits.to_string(),
            Offset::Fraction { numerator, denominator, plus } => format!("{{{numerator},{denominator},{plus}}}"),
        })
        .collect();
    format!(
        "{{ width = {}, height = {}, planes = {{ {} }}, xs = {{ {} }}, ys = {{ {} }}, increment = {} }}",
        layout.width,
        layout.height,
        planes.join(","),
        list(&layout.xs),
        list(&layout.ys),
        layout.increment
    )
}

/// Pixel rows as text: one character per pixel (0-9 then a-v: pens 0 to
/// 31, \".\" keeps the pixel), or two hex digits per pixel (\"..\" keeps)
/// for layouts of 6 to 8 planes.
fn parse_rows(rows: &Value, planes: usize) -> Result<Vec<Vec<Option<u8>>>> {
    let rows = rows.as_array().context("rows is a list of strings")?;
    ensure!(!rows.is_empty() && rows.len() <= 1024, "rows: 1 to 1024 rows");
    let most = (1u32 << planes) - 1;
    rows.iter()
        .map(|row| {
            let row: Vec<char> = row.as_str().context("rows is a list of strings")?.chars().collect();
            let pixels: Vec<Option<u8>> = if planes > 5 {
                ensure!(row.len() % 2 == 0, "rows: two hex digits per pixel with {planes} planes");
                row.chunks(2)
                    .map(|pair| match pair {
                        ['.', '.'] => Ok(None),
                        _ => {
                            let text: String = pair.iter().collect();
                            u8::from_str_radix(&text, 16).map(Some).with_context(|| format!("{text:?} is not a pen"))
                        }
                    })
                    .collect::<Result<_>>()?
            } else {
                row.iter()
                    .map(|c| match c {
                        '.' => Ok(None),
                        c => c.to_digit(32).map(|pen| Some(pen as u8)).with_context(|| format!("{c:?} is not a pen")),
                    })
                    .collect::<Result<_>>()?
            };
            ensure!(pixels.len() <= 1024, "rows: 1024 pixels across at most");
            ensure!(pixels.iter().flatten().all(|&pen| u32::from(pen) <= most), "pens go up to {most} with {planes} planes");
            Ok(pixels)
        })
        .collect()
}

pub fn rows_json(rows: &[Vec<Option<u8>>], planes: usize) -> Value {
    json!(rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|pixel| match (pixel, planes > 5) {
                    (None, false) => ".".to_owned(),
                    (None, true) => "..".to_owned(),
                    (Some(pen), false) => char::from_digit(u32::from(*pen), 32).unwrap_or('.').to_string(),
                    (Some(pen), true) => format!("{pen:02x}"),
                })
                .collect::<String>()
        })
        .collect::<Vec<_>>())
}

/// When a sticker shows or a voice speaks.
#[derive(Debug, Clone, PartialEq)]
pub struct Trigger {
    pub kind: TriggerKind,
    /// Seconds before it can fire again.
    pub cooldown: f64,
    /// Numbers in memory wait for a coin or START unless this is set: the
    /// demo and the power-on tests move them too.
    pub in_demo: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TriggerKind {
    /// Once, this many emulated seconds after power-on.
    At(f64),
    /// A number the game keeps in memory (a score, a counter, a stage):
    /// `bytes` bytes at `address`, binary or BCD, most significant byte
    /// first unless `little_endian`.
    Memory { cpu: String, space: String, address: u64, bytes: u8, bcd: bool, little_endian: bool, test: Test },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Test {
    /// The number becomes exactly this.
    Becomes(u64),
    /// The number goes up.
    Increases,
    /// The number passes a multiple of this (every 10 hits...).
    Every(u64),
    /// The number changes.
    Changes,
}

fn parse_trigger(when: &Value) -> Result<Trigger> {
    let cooldown = when.get("at_most_every_seconds").and_then(Value::as_f64).unwrap_or(3.0);
    ensure!((0.0..=3600.0).contains(&cooldown), "at_most_every_seconds: 0 to 3600");
    let in_demo = when.get("also_in_demo").and_then(Value::as_bool).unwrap_or(false);
    if let Some(at) = when.get("at_seconds") {
        let at = at.as_f64().context("at_seconds is a number")?;
        ensure!((0.0..=3600.0).contains(&at), "at_seconds: 0 to 3600");
        return Ok(Trigger { kind: TriggerKind::At(at), cooldown, in_demo: true });
    }
    let space = when.get("space").and_then(Value::as_str).unwrap_or("program");
    ensure!(["program", "data", "io"].contains(&space), "space is program, data or io");
    // RAM named by the driver (find_game_numbers gives share and offset).
    let (cpu, space, address) = match when.get("share") {
        Some(_) => ("share", "share", "offset"),
        None => ("cpu", space, "address"),
    };
    let bytes = when.get("bytes").and_then(Value::as_u64).unwrap_or(1);
    ensure!((1..=4).contains(&bytes), "bytes: 1 to 4");
    let little_endian = match when.get("byte_order").and_then(Value::as_str).unwrap_or("big") {
        "big" => false,
        "little" => true,
        _ => bail!("byte_order is big or little"),
    };
    let test = if let Some(value) = when.get("becomes") {
        Test::Becomes(number(value, "becomes")?)
    } else if let Some(value) = when.get("every") {
        let every = number(value, "every")?;
        ensure!(every > 0, "every: 1 or more");
        Test::Every(every)
    } else if when.get("increases").and_then(Value::as_bool) == Some(true) {
        Test::Increases
    } else if when.get("changes").and_then(Value::as_bool) == Some(true) {
        Test::Changes
    } else {
        bail!("when needs at_seconds, or a number in memory (cpu, address) with becomes, every, increases or changes")
    };
    Ok(Trigger {
        kind: TriggerKind::Memory {
            cpu: tag(when, cpu)?,
            space: space.to_owned(),
            address: number(when.get(address).with_context(|| format!("{address} is required"))?, address)?,
            bytes: bytes as u8,
            bcd: when.get("bcd").and_then(Value::as_bool).unwrap_or(false),
            little_endian,
            test,
        },
        cooldown,
        in_demo,
    })
}

fn trigger_json(trigger: &Trigger) -> Value {
    let mut out = match &trigger.kind {
        TriggerKind::At(at) => json!({ "at_seconds": at }),
        TriggerKind::Memory { cpu, space, address, bytes, bcd, little_endian, test } => {
            let mut out = if space == "share" {
                json!({ "share": cpu, "offset": format!("0x{address:x}") })
            } else {
                json!({ "cpu": cpu, "space": space, "address": format!("0x{address:x}") })
            };
            for (key, value) in [("bytes", json!(bytes)), ("bcd", json!(bcd)), ("byte_order", json!(if *little_endian { "little" } else { "big" }))] {
                out[key] = value;
            }
            match test {
                Test::Becomes(value) => out["becomes"] = json!(value),
                Test::Every(value) => out["every"] = json!(value),
                Test::Increases => out["increases"] = json!(true),
                Test::Changes => out["changes"] = json!(true),
            }
            if trigger.in_demo {
                out["also_in_demo"] = json!(true);
            }
            out
        }
    };
    out["at_most_every_seconds"] = json!(trigger.cooldown);
    out
}

fn trigger_lua(trigger: &Trigger) -> String {
    let quoted = |text: &str| lua_bytes(text.as_bytes());
    match &trigger.kind {
        TriggerKind::At(at) => format!("{{ at = {at} }}"),
        TriggerKind::Memory { cpu, space, address, bytes, bcd, little_endian, test } => {
            let (name, value) = match test {
                Test::Becomes(value) => ("becomes", *value),
                Test::Every(value) => ("every", *value),
                Test::Increases => ("increases", 0),
                Test::Changes => ("changes", 0),
            };
            format!(
                "{{ cpu = {}, space = {}, address = {address}, bytes = {bytes}, bcd = {bcd}, little = {little_endian}, test = \"{name}\", value = {value}, cooldown = {}, in_demo = {} }}",
                quoted(cpu),
                quoted(space),
                trigger.cooldown,
                trigger.in_demo
            )
        }
    }
}

/// How big a sticker's PNG is: (width, height) in blocks.
pub fn png_size(png: &[u8]) -> (u32, u32) {
    image::load_from_memory_with_format(png, image::ImageFormat::Png).map_or((1, 1), |picture| (picture.width(), picture.height()))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mod {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    /// When to apply the changes, in emulated seconds: later than 0 lets a
    /// game finish its power-on checks on the original data first.
    pub after_seconds: f64,
    pub changes: Vec<Change>,
    pub backdrop: Option<Backdrop>,
}

/// A picture behind the game, seen wherever the game draws black: the
/// owner's photo, pixelated like the game, cut to its screen's shape and
/// dimmed so the game stays in front. MAME adds the game's picture over it.
#[derive(Debug, Clone, PartialEq)]
pub struct Backdrop {
    /// The small pixel picture (one pixel per block), PNG.
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The layout view a backdrop shows in (also the snapshot view).
pub const BACKDROP_VIEW: &str = "Insert Pizza";
/// Folder (in MAME's artwork path) of the backdrop's layout.
pub const BACKDROP_ART: &str = "insert-pizza-mod";

/// Turn a photo (PNG or JPEG) into a backdrop: cut to the game's screen
/// shape (4:3, or 3:4 for vertical games) and pixelated, `pixels` blocks
/// along the long side, with brighter colours in 6 levels per channel
/// (like old hardware), then dimmed to `brightness` percent.
pub fn pixelate(picture: &[u8], vertical: bool, pixels: u32, brightness: u32) -> Result<Backdrop> {
    ensure!((16..=160).contains(&pixels), "pixels: 16 to 160");
    ensure!((5..=100).contains(&brightness), "brightness: 5 to 100 (percent)");
    let source = image::load_from_memory(picture).context("not a PNG or JPEG picture")?.to_rgb8();
    let (source_width, source_height) = source.dimensions();
    ensure!(source_width >= 8 && source_height >= 8, "the picture is too small");
    let (across, down) = if vertical { (3, 4) } else { (4, 3) };
    let (crop_width, crop_height) = if u64::from(source_width) * down > u64::from(source_height) * across {
        ((u64::from(source_height) * across / down) as u32, source_height)
    } else {
        (source_width, (u64::from(source_width) * down / across) as u32)
    };
    let cropped = image::imageops::crop_imm(
        &source,
        (source_width - crop_width) / 2,
        (source_height - crop_height) / 2,
        crop_width,
        crop_height,
    )
    .to_image();
    let (width, height) = if vertical { (pixels * 3 / 4, pixels) } else { (pixels, pixels * 3 / 4) };
    let mut small = image::imageops::resize(&cropped, width, height, image::imageops::FilterType::Triangle);
    for pixel in small.pixels_mut() {
        let [red, green, blue] = pixel.0.map(f32::from);
        let gray = red * 0.299 + green * 0.587 + blue * 0.114;
        for channel in pixel.0.iter_mut() {
            let vivid = (gray + (f32::from(*channel) - gray) * 1.3).clamp(0.0, 255.0);
            let level = (vivid / 51.0).round() * 51.0;
            *channel = (level * brightness as f32 / 100.0).round() as u8;
        }
    }
    let mut png = Vec::new();
    small.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(Backdrop { png, width, height })
}

/// A backdrop as stored in a mod's body.
pub fn backdrop_json(backdrop: &Backdrop) -> Value {
    json!({ "pixels_png_base64": to_base64(&backdrop.png) })
}

fn parse_backdrop(value: &Value) -> Result<Backdrop> {
    let encoded = value
        .get("pixels_png_base64")
        .and_then(Value::as_str)
        .context("give a picture: image_path, image_url or image_base64")?;
    let png = from_base64(encoded)?;
    let picture = image::load_from_memory_with_format(&png, image::ImageFormat::Png).context("pixels_png_base64 is not a PNG")?;
    let (width, height) = (picture.width(), picture.height());
    ensure!((8..=320).contains(&width) && (8..=320).contains(&height), "the pixel picture must be 8 to 320 pixels across");
    Ok(Backdrop { png, width, height })
}

/// How mods.lua and the layout name a change: "mod_change", from 1.
pub fn change_id(mod_index: usize, change_index: usize) -> String {
    format!("{}_{}", mod_index + 1, change_index + 1)
}

/// The layout item of a sticker, shown (state 1) or hidden by mods.lua.
pub fn sticker_item(id: &str) -> String {
    format!("insert_pizza_sticker_{id}")
}

/// Whether these mods need a layout (a backdrop or stickers).
pub fn needs_art(mods: &[Mod]) -> bool {
    mods.iter().any(|game_mod| {
        game_mod.backdrop.is_some() || game_mod.changes.iter().any(|change| matches!(change, Change::Sticker { .. }))
    })
}

/// The voice lines of these mods: (id, WAV).
pub fn voices(mods: &[Mod]) -> Vec<(String, &[u8])> {
    let mut out = Vec::new();
    for (mod_index, game_mod) in mods.iter().enumerate() {
        for (change_index, change) in game_mod.changes.iter().enumerate() {
            if let Change::Say { wav, .. } = change {
                out.push((change_id(mod_index, change_index), wav.as_slice()));
            }
        }
    }
    out
}

/// Pictures drawn big with square pixels: MAME smooths artwork when it
/// scales it, so blocks stay crisp.
fn save_blocks(png: &[u8], path: &std::path::Path) -> Result<()> {
    let small = image::load_from_memory_with_format(png, image::ImageFormat::Png)?;
    let scale = 1200u32.div_ceil(small.height().max(small.width()).max(1)).max(1);
    let big = small.resize_exact(small.width() * scale, small.height() * scale, image::imageops::FilterType::Nearest);
    big.save_with_format(path, image::ImageFormat::Png)?;
    Ok(())
}

/// Write the layout of these mods into `artwork`/insert-pizza-mod, for MAME's
/// -override_artwork: the newest backdrop behind the game's screen (added
/// to it), stickers over it, shown by their outputs when they have a
/// trigger. Returns the view's size, for snapshots.
pub fn write_art(mods: &[Mod], vertical: bool, artwork: &std::path::Path) -> Result<(u32, u32)> {
    let folder = artwork.join(BACKDROP_ART);
    std::fs::create_dir_all(&folder)?;
    let backdrop = mods.iter().rev().find_map(|game_mod| game_mod.backdrop.as_ref());
    let (width, height) = match backdrop {
        Some(backdrop) => (f64::from(backdrop.width), f64::from(backdrop.height)),
        None if vertical => (300.0, 400.0),
        None => (400.0, 300.0),
    };
    let mut elements = String::new();
    let mut items = String::new();
    if let Some(backdrop) = backdrop {
        save_blocks(&backdrop.png, &folder.join("backdrop.png"))?;
        elements.push_str("  <element name=\"insert_pizza_backdrop\"><image file=\"backdrop.png\"/></element>\n");
        items.push_str(&format!("    <element ref=\"insert_pizza_backdrop\"><bounds x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\"/></element>\n"));
    }
    let blend = if backdrop.is_some() { " blend=\"add\"" } else { "" };
    items.push_str(&format!("    <screen index=\"0\"{blend}><bounds x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\"/></screen>\n"));
    for (mod_index, game_mod) in mods.iter().enumerate() {
        for (change_index, change) in game_mod.changes.iter().enumerate() {
            let Change::Sticker { png, x, y, width: across, when, .. } = change else { continue };
            let id = change_id(mod_index, change_index);
            let file = format!("sticker_{id}.png");
            save_blocks(png, &folder.join(&file))?;
            let (blocks_wide, blocks_high) = png_size(png);
            let sticker_width = across * width;
            let sticker_height = sticker_width * f64::from(blocks_high) / f64::from(blocks_wide.max(1));
            let bounds = format!(
                "<bounds x=\"{:.3}\" y=\"{:.3}\" width=\"{sticker_width:.3}\" height=\"{sticker_height:.3}\"/>",
                x * width,
                y * height
            );
            if when.is_some() {
                elements.push_str(&format!("  <element name=\"sticker_{id}\" defstate=\"0\"><image file=\"{file}\" state=\"1\"/></element>\n"));
                items.push_str(&format!("    <element ref=\"sticker_{id}\" id=\"{}\">{bounds}</element>\n", sticker_item(&id)));
            } else {
                elements.push_str(&format!("  <element name=\"sticker_{id}\"><image file=\"{file}\"/></element>\n"));
                items.push_str(&format!("    <element ref=\"sticker_{id}\">{bounds}</element>\n"));
            }
        }
    }
    std::fs::write(
        folder.join("default.lay"),
        format!(
            "<?xml version=\"1.0\"?>\n<mamelayout version=\"2\">\n{elements}  <view name=\"{BACKDROP_VIEW}\">\n  <bounds x=\"0\" y=\"0\" width=\"{width}\" height=\"{height}\"/>\n{items}  </view>\n</mamelayout>\n"
        ),
    )?;
    Ok((width as u32, height as u32))
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn to_base64(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(BASE64[(n >> shift) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn from_base64(text: &str) -> Result<Vec<u8>> {
    let text = text.split_once("base64,").map_or(text, |(_, data)| data);
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut buffer, mut bits) = (0u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => bail!("not base64"),
        };
        buffer = (buffer << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Ok(out)
}

pub fn create_table(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS mods (
            game TEXT NOT NULL,
            name TEXT NOT NULL,
            enabled INTEGER NOT NULL,
            body TEXT NOT NULL,
            changed INTEGER NOT NULL,
            PRIMARY KEY (game, name)
        );",
    )?;
    Ok(())
}

fn valid_tag(tag: &str) -> bool {
    tag.starts_with(':')
        && tag.len() <= 96
        && tag.bytes().all(|c| c.is_ascii_alphanumeric() || b":_.-".contains(&c))
}

fn hex(text: &str) -> Result<Vec<u8>> {
    let clean: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    ensure!(clean.len() % 2 == 0, "{text:?} is not hex bytes (odd number of digits)");
    let bytes = (0..clean.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&clean[i..i + 2], 16))
        .collect::<Result<Vec<u8>, _>>()
        .with_context(|| format!("{text:?} is not hex bytes"))?;
    ensure!(!bytes.is_empty() && bytes.len() <= MAX_BYTES, "Between 1 and {MAX_BYTES} bytes, please");
    Ok(bytes)
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn text(value: &str) -> Result<Vec<u8>> {
    ensure!(
        !value.is_empty() && value.len() <= 1024 && value.bytes().all(|c| (0x20..0x7f).contains(&c)),
        "Text must be 1 to 1024 plain ASCII characters (the game's own codes go in *_hex)"
    );
    Ok(value.as_bytes().to_vec())
}

fn number(value: &Value, what: &str) -> Result<u64> {
    let parsed = match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => {
            let text = text.trim();
            match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
                Some(digits) => u64::from_str_radix(digits, 16).ok(),
                None => text.parse().ok(),
            }
        }
        _ => None,
    };
    let parsed = parsed.with_context(|| format!("{what} must be a number (decimal, or hex as \"0x1f00\")"))?;
    ensure!(parsed <= 0xffff_ffff_ffff, "{what} is too large");
    Ok(parsed)
}

fn bytes_field(change: &Value, text_key: &str, hex_key: &str) -> Result<Option<Vec<u8>>> {
    match (change.get(text_key).and_then(Value::as_str), change.get(hex_key).and_then(Value::as_str)) {
        (Some(_), Some(_)) => bail!("Give {text_key} or {hex_key}, not both"),
        (Some(value), None) => text(value).map(Some),
        (None, Some(value)) => hex(value).map(Some),
        (None, None) => Ok(None),
    }
}

fn tag(change: &Value, key: &str) -> Result<String> {
    let value = change.get(key).and_then(Value::as_str).with_context(|| format!("{key} is required"))?;
    ensure!(valid_tag(value), "{value:?} is not a MAME device or region tag (like \":maincpu\")");
    Ok(value.to_owned())
}

/// A number as the AI writes it: 12 or "0x0c".
pub fn parse_number(value: &Value, what: &str) -> Result<u64> {
    number(value, what)
}

/// A device or region tag: ":maincpu".
pub fn parse_tag(value: &Value, key: &str) -> Result<String> {
    tag(value, key)
}

fn parse_change(change: &Value) -> Result<Change> {
    if let Some(draw) = change.get("draw") {
        let layout = parse_layout(draw)?;
        let rows = parse_rows(draw.get("rows").context("draw.rows is required (or picture or text, turned into rows)")?, layout.planes.len())?;
        let x = draw.get("x").and_then(Value::as_u64).unwrap_or(0) as u32;
        let y = draw.get("y").and_then(Value::as_u64).unwrap_or(0) as u32;
        ensure!(
            y as usize + rows.len() <= layout.height as usize && rows.iter().all(|row| x as usize + row.len() <= layout.width as usize),
            "draw: the rows go past the {}x{} graphics",
            layout.width,
            layout.height
        );
        return Ok(Change::Draw {
            region: tag(draw, "region")?,
            offset: draw.get("offset").map_or(Ok(0), |offset| number(offset, "offset"))?,
            tile: draw.get("tile").map_or(Ok(0), |tile| number(tile, "tile"))?,
            x,
            y,
            rows,
            layout,
        });
    }
    if let Some(encoded) = change.get("sticker_png_base64").and_then(Value::as_str) {
        let png = from_base64(encoded)?;
        let (width, height) = png_size(&png);
        ensure!(width > 1 && width <= 400 && height <= 400, "sticker_png_base64 is not a small PNG");
        let fraction = |key: &str, default: f64| -> Result<f64> {
            let value = change.get(key).and_then(Value::as_f64).unwrap_or(default);
            ensure!((-0.5..=1.5).contains(&value), "{key}: a fraction of the game's screen (0 to 1)");
            Ok(value)
        };
        let width_fraction = fraction("width", 0.3)?;
        ensure!(width_fraction > 0.01, "width: more than 0.01 of the screen");
        let seconds = change.get("seconds").and_then(Value::as_f64).unwrap_or(3.0);
        ensure!((0.1..=600.0).contains(&seconds), "seconds: 0.1 to 600");
        return Ok(Change::Sticker {
            png,
            x: fraction("x", 0.03)?,
            y: fraction("y", 0.55)?,
            width: width_fraction,
            when: change.get("when").filter(|when| !when.is_null()).map(parse_trigger).transpose().context("when")?,
            seconds,
        });
    }
    if let Some(text) = change.get("say").and_then(Value::as_str) {
        let wav = from_base64(change.get("voice_wav_base64").and_then(Value::as_str).context("the voice is missing")?)?;
        ensure!(wav.len() <= 512 * 1024 && wav.starts_with(b"RIFF"), "voice_wav_base64 is not a short WAV");
        let when = parse_trigger(change.get("when").context("when is required: when to say it")?).context("when")?;
        let voice = change.get("voice").and_then(Value::as_str).unwrap_or("arcade").to_owned();
        return Ok(Change::Say { text: text.to_owned(), voice, wav, when });
    }
    if change.get("palette").is_some() && change.get("colour_table_entry").is_some() {
        let pen = number(change.get("pen").context("pen is required")?, "pen")?;
        let entry = number(change.get("colour_table_entry").context("colour_table_entry is required")?, "colour_table_entry")?;
        ensure!(pen < 65536 && entry < 65536, "pen and colour_table_entry are too large");
        return Ok(Change::PenLink { palette: tag(change, "palette")?, pen: pen as u32, entry: entry as u32 });
    }
    if change.get("palette").is_some() {
        let one = |text: &str| -> Result<u32> {
            let digits = text.trim().trim_start_matches('#');
            ensure!(digits.len() == 6, "colours look like \"#ff80c0\"");
            u32::from_str_radix(digits, 16).context("colours look like \"#ff80c0\"")
        };
        let colors = match change.get("rgb") {
            Some(Value::String(text)) if text.trim().eq_ignore_ascii_case("rainbow") => RAINBOW.to_vec(),
            Some(Value::String(text)) => vec![one(text)?],
            Some(Value::Array(list)) => list
                .iter()
                .map(|item| one(item.as_str().unwrap_or_default()))
                .collect::<Result<Vec<u32>>>()?,
            _ => bail!("rgb is required: \"#ff80c0\", a list of colours to cycle through, or \"rainbow\""),
        };
        ensure!(!colors.is_empty() && colors.len() <= 64, "1 to 64 colours");
        let frames = change.get("frames_per_color").and_then(Value::as_u64).unwrap_or(4);
        ensure!((1..=600).contains(&frames), "frames_per_color: 1 to 600");
        // "pen": a pen; "index": a colour table entry unless indirect is false.
        let (index, indirect) = match change.get("pen") {
            Some(pen) => (number(pen, "pen")?, Some(false)),
            None => (
                number(change.get("index").context("index (or pen) is required")?, "index")?,
                change.get("indirect").and_then(Value::as_bool),
            ),
        };
        ensure!(index < 65536, "index is too large");
        return Ok(Change::Color {
            palette: tag(change, "palette")?,
            index: index as u32,
            indirect,
            colors,
            frames: frames as u32,
        });
    }
    if change.get("cpu").is_some() {
        let space = change.get("space").and_then(Value::as_str).unwrap_or("program");
        ensure!(
            ["program", "data", "io", "opcodes"].contains(&space),
            "space is program, data, io or opcodes"
        );
        let bytes = bytes_field(change, "bytes_text", "bytes_hex")?.context("bytes_hex is required")?;
        if change.get("on_game_write").and_then(Value::as_bool).unwrap_or(false) {
            ensure!(bytes.len() <= 256, "on_game_write: 256 bytes at most");
            let when = bytes_field(change, "when_text", "when_hex")?;
            if let Some(when) = &when {
                ensure!(when.len() == bytes.len(), "when_hex must be as long as bytes_hex");
            }
            return Ok(Change::Intercept {
                cpu: tag(change, "cpu")?,
                space: space.to_owned(),
                address: number(change.get("address").context("address is required")?, "address")?,
                bytes,
                when,
            });
        }
        return Ok(Change::Poke {
            cpu: tag(change, "cpu")?,
            space: space.to_owned(),
            address: number(change.get("address").context("address is required")?, "address")?,
            bytes,
            every_frame: change.get("every_frame").and_then(Value::as_bool).unwrap_or(false),
        });
    }
    let region = tag(change, "region")?;
    if let Some(find) = bytes_field(change, "find_text", "find_hex")? {
        let replace = bytes_field(change, "replace_text", "replace_hex")?.context("replace_text or replace_hex is required")?;
        ensure!(
            find.len() == replace.len(),
            "The replacement must be exactly as long as what it replaces ({} bytes)",
            find.len()
        );
        return Ok(Change::Replace { region, find, replace });
    }
    let bytes = bytes_field(change, "bytes_text", "bytes_hex")?
        .context("A change needs find_text/find_hex + replace, offset + bytes_hex, cpu + address + bytes_hex, or palette + index + rgb")?;
    let was = bytes_field(change, "was_text", "was_hex")?;
    if let Some(was) = &was {
        ensure!(was.len() == bytes.len(), "was must be as long as bytes");
    }
    Ok(Change::Write {
        region,
        offset: number(change.get("offset").context("offset is required")?, "offset")?,
        bytes,
        was,
    })
}

/// A mod as the AI sends it (see the save_game_mod tool).
pub fn parse(arguments: &Value) -> Result<Mod> {
    let name = arguments.get("name").and_then(Value::as_str).context("name is required")?.trim();
    ensure!(
        !name.is_empty() && name.chars().count() <= 40 && !name.chars().any(char::is_control),
        "name: 1 to 40 characters"
    );
    let description = arguments.get("description").and_then(Value::as_str).unwrap_or("").trim();
    ensure!(description.chars().count() <= 300, "description: 300 characters at most");
    let after_seconds = arguments.get("after_seconds").and_then(Value::as_f64).unwrap_or(0.0);
    ensure!((0.0..=600.0).contains(&after_seconds), "after_seconds: 0 to 600");
    let backdrop = match arguments.get("backdrop") {
        None | Some(Value::Null) => None,
        Some(value) => Some(parse_backdrop(value).context("backdrop")?),
    };
    let changes = match arguments.get("changes") {
        None | Some(Value::Null) if backdrop.is_some() => &Vec::new(),
        changes => changes.and_then(Value::as_array).context("changes is required (a list)")?,
    };
    ensure!(
        (!changes.is_empty() || backdrop.is_some()) && changes.len() <= MAX_CHANGES,
        "1 to {MAX_CHANGES} changes (or a backdrop)"
    );
    let changes = changes
        .iter()
        .enumerate()
        .map(|(index, change)| parse_change(change).with_context(|| format!("change {}", index + 1)))
        .collect::<Result<Vec<_>>>()?;
    Ok(Mod { name: name.to_owned(), description: description.to_owned(), enabled: true, after_seconds, changes, backdrop })
}

fn change_json(change: &Change) -> Value {
    match change {
        Change::Replace { region, find, replace } => {
            json!({ "region": region, "find_hex": to_hex(find), "replace_hex": to_hex(replace) })
        }
        Change::Write { region, offset, bytes, was } => json!({
            "region": region,
            "offset": format!("0x{offset:x}"),
            "bytes_hex": to_hex(bytes),
            "was_hex": was.as_deref().map(to_hex),
        }),
        Change::Poke { cpu, space, address, bytes, every_frame } => json!({
            "cpu": cpu,
            "space": space,
            "address": format!("0x{address:x}"),
            "bytes_hex": to_hex(bytes),
            "every_frame": every_frame,
        }),
        Change::Intercept { cpu, space, address, bytes, when } => json!({
            "cpu": cpu,
            "space": space,
            "address": format!("0x{address:x}"),
            "bytes_hex": to_hex(bytes),
            "on_game_write": true,
            "when_hex": when.as_deref().map(to_hex),
        }),
        Change::PenLink { palette, pen, entry } => json!({ "palette": palette, "pen": pen, "colour_table_entry": entry }),
        Change::Color { palette, index, indirect, colors, frames } => json!({
            "palette": palette,
            "index": index,
            "indirect": indirect,
            "rgb": if colors.len() == 1 {
                json!(format!("#{:06x}", colors[0]))
            } else {
                json!(colors.iter().map(|rgb| format!("#{rgb:06x}")).collect::<Vec<_>>())
            },
            "frames_per_color": frames,
        }),
        Change::Sticker { png, x, y, width, when, seconds } => json!({
            "sticker_png_base64": to_base64(png),
            "x": x,
            "y": y,
            "width": width,
            "when": when.as_ref().map(trigger_json),
            "seconds": seconds,
        }),
        Change::Say { text, voice, wav, when } => json!({
            "say": text,
            "voice": voice,
            "voice_wav_base64": to_base64(wav),
            "when": trigger_json(when),
        }),
        Change::Draw { region, offset, layout, tile, x, y, rows } => {
            let mut draw = layout_json(layout);
            draw["region"] = json!(region);
            draw["offset"] = json!(format!("0x{offset:x}"));
            draw["tile"] = json!(tile);
            draw["x"] = json!(x);
            draw["y"] = json!(y);
            draw["rows"] = rows_json(rows, layout.planes.len());
            json!({ "draw": draw })
        }
    }
}

/// A change as shown to the AI: pictures and sounds as their size only.
fn change_summary(change: &Change) -> Value {
    let mut out = change_json(change);
    // Send the change back unchanged to keep the same picture or sound.
    if let Change::Sticker { png, .. } = change {
        let (width, height) = png_size(png);
        out.as_object_mut().map(|object| object.remove("sticker_png_base64"));
        out["sticker"] = json!({ "kept": fingerprint(png), "blocks": format!("{width}x{height}") });
    }
    if let Change::Say { wav, .. } = change {
        out.as_object_mut().map(|object| object.remove("voice_wav_base64"));
        out["kept_sound"] = json!(fingerprint(wav));
        out["seconds_of_speech"] = json!((crate::media::wav_seconds(wav) * 10.0).round() / 10.0);
    }
    out
}

/// A short name for a picture or a sound, to find it again.
pub fn fingerprint(bytes: &[u8]) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{:012x}", hash >> 16)
}

/// The stickers and sounds of saved mods, by fingerprint.
pub fn kept_media(mods: &[Mod]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for game_mod in mods {
        for change in &game_mod.changes {
            match change {
                Change::Sticker { png, .. } => out.insert(fingerprint(png), png.clone()),
                Change::Say { wav, .. } => out.insert(fingerprint(wav), wav.clone()),
                _ => None,
            };
        }
    }
    out
}

/// The mod as shown to the AI: pictures and sounds as their size only.
pub fn to_json(game_mod: &Mod) -> Value {
    json!({
        "name": game_mod.name,
        "description": game_mod.description,
        "enabled": game_mod.enabled,
        "after_seconds": game_mod.after_seconds,
        "changes": game_mod.changes.iter().map(change_summary).collect::<Vec<_>>(),
        "backdrop": game_mod.backdrop.as_ref().map(|backdrop| json!({
            "keep": true,
            "blocks": format!("{}x{}", backdrop.width, backdrop.height),
        })),
    })
}

/// Mods of `game`, in the order they were made.
pub fn list(connection: &Connection, game: &str) -> Result<Vec<Mod>> {
    let mut statement = connection.prepare("SELECT name, enabled, body FROM mods WHERE game = ?1 ORDER BY changed, name")?;
    let rows = statement.query_map([game], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?, row.get::<_, String>(2)?))
    })?;
    let mut mods = Vec::new();
    for row in rows {
        let (name, enabled, body) = row?;
        let Ok(body) = serde_json::from_str::<Value>(&body) else { continue };
        let mut arguments = body;
        arguments["name"] = json!(name);
        // Stored mods were checked when saved; skip any this version cannot read.
        if let Ok(mut game_mod) = parse(&arguments) {
            game_mod.enabled = enabled;
            mods.push(game_mod);
        }
    }
    Ok(mods)
}

pub fn enabled(connection: &Connection, game: &str) -> Result<Vec<Mod>> {
    Ok(list(connection, game)?.into_iter().filter(|game_mod| game_mod.enabled).collect())
}

/// Games that have mods, and whether at least one is switched on.
pub fn modded_games(connection: &Connection) -> Result<BTreeMap<String, bool>> {
    let mut statement = connection.prepare("SELECT game, MAX(enabled) FROM mods GROUP BY game")?;
    let games = statement
        .query_map([], |row| Ok((row.get(0)?, row.get::<_, bool>(1)?)))?
        .collect::<Result<BTreeMap<String, bool>, _>>()?;
    Ok(games)
}

/// A mod as kept: everything in it, pictures and sounds included.
fn stored_body(game_mod: &Mod) -> Value {
    let mut body = to_json(game_mod);
    if let Some(object) = body.as_object_mut() {
        object.remove("name");
        object.remove("enabled");
    }
    if let Some(backdrop) = &game_mod.backdrop {
        body["backdrop"] = backdrop_json(backdrop);
    }
    body["changes"] = json!(game_mod.changes.iter().map(change_json).collect::<Vec<_>>());
    body
}

/// Save (or replace, by name) a mod for `game`, switched on.
pub fn save(connection: &Connection, game: &str, game_mod: &Mod) -> Result<()> {
    let existing = list(connection, game)?;
    let replacing = existing.iter().any(|other| other.name == game_mod.name);
    ensure!(
        replacing || existing.len() < MAX_MODS,
        "{game} already has {MAX_MODS} mods: delete one first"
    );
    let body = stored_body(game_mod);
    connection.execute(
        "INSERT OR REPLACE INTO mods VALUES (?1, ?2, 1, ?3, strftime('%s', 'now'))",
        params![game, game_mod.name, body.to_string()],
    )?;
    Ok(())
}

// Sharing --------------------------------------------------------------------

/// A mod travels in a file of its own, "Out Run - Tesla Run.pizza": the
/// owner sends it to a friend, who drops it on their Insert Pizza window.
/// It holds the changes, pictures and voices, never the game's own files.
pub const SHARE_EXTENSION: &str = "pizza";
const SHARE_FORMAT: &str = "insert-pizza-mod";
/// Pictures and voices included, a mod stays far below this.
const MAX_SHARE_BYTES: usize = 64 * 1024 * 1024;

pub fn is_share_file(path: &std::path::Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case(SHARE_EXTENSION))
}

/// The shared file's content.
pub fn share_json(game: &str, title: &str, game_mod: &Mod) -> Value {
    let mut body = stored_body(game_mod);
    body["name"] = json!(game_mod.name);
    json!({ "format": SHARE_FORMAT, "version": 1, "game": game, "game_title": title, "mod": body })
}

/// (game, game title, mod) from a shared file. Only data: a mod cannot carry
/// a program or point at files on the computer.
pub fn from_share(bytes: &[u8]) -> Result<(String, String, Mod)> {
    ensure!(bytes.len() <= MAX_SHARE_BYTES, "This file is too large to be a mod");
    let value: Value = serde_json::from_slice(bytes).context("This is not an Insert Pizza mod file")?;
    ensure!(value.get("format").and_then(Value::as_str) == Some(SHARE_FORMAT), "This is not an Insert Pizza mod file");
    let game = value.get("game").and_then(Value::as_str).context("The mod file names no game")?;
    ensure!(crate::mame::valid_name(game), "The mod file names no valid game");
    let title = value.get("game_title").and_then(Value::as_str).filter(|title| !title.trim().is_empty()).unwrap_or(game);
    let game_mod = parse(value.get("mod").context("The mod file holds no mod")?).context("The mod in this file")?;
    Ok((game.to_owned(), title.chars().take(120).collect(), game_mod))
}

/// "Out Run - Tesla Run.pizza", with only characters every system accepts.
pub fn share_file_name(title: &str, name: &str) -> String {
    let short_title = title.split(" (").next().unwrap_or(title);
    let clean = |text: &str| -> String {
        let kept: String = text
            .chars()
            .map(|c| if c.is_alphanumeric() || " -_'!&+.,".contains(c) { c } else { ' ' })
            .collect();
        kept.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('.').to_owned()
    };
    let stem: String = format!("{} - {}", clean(short_title), clean(name)).chars().take(90).collect();
    format!("{}.{SHARE_EXTENSION}", stem.trim())
}

/// A name for an arriving mod that does not replace one of the owner's own.
fn free_name(existing: &[Mod], wanted: &str) -> String {
    if !existing.iter().any(|other| other.name == wanted) {
        return wanted.to_owned();
    }
    (2..)
        .map(|number| {
            let suffix = format!(" {number}");
            let base: String = wanted.chars().take(40 - suffix.chars().count()).collect();
            format!("{}{suffix}", base.trim_end())
        })
        .find(|name| !existing.iter().any(|other| &other.name == name))
        .unwrap_or_else(|| wanted.to_owned())
}

/// Where shared mods go: the desktop, where people look for a file to send.
pub fn share_folder(data: &std::path::Path) -> std::path::PathBuf {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let desktop = if cfg!(target_os = "linux") {
        std::process::Command::new("xdg-user-dir")
            .arg("DESKTOP")
            .output()
            .ok()
            .map(|output| std::path::PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
            .filter(|path| path.is_dir() && Some(path) != home.as_ref())
            .or_else(|| home.as_ref().map(|home| home.join("Desktop")))
    } else {
        home.as_ref().map(|home| home.join("Desktop"))
    };
    desktop.filter(|path| path.is_dir()).or(home.filter(|path| path.is_dir())).unwrap_or_else(|| data.join("shared"))
}

/// Write one of `game`'s mods to a file in `folder`. A file of the same name
/// that is not this very mod is kept: the new one gets a number.
pub fn export(connection: &Connection, folder: &std::path::Path, game: &str, title: &str, name: &str) -> Result<std::path::PathBuf> {
    let game_mod = list(connection, game)?
        .into_iter()
        .find(|game_mod| game_mod.name == name)
        .with_context(|| format!("{game} has no mod named {name:?}"))?;
    let content = serde_json::to_vec(&share_json(game, title, &game_mod))?;
    std::fs::create_dir_all(folder)?;
    let file_name = share_file_name(title, name);
    let mut path = folder.join(&file_name);
    let mut number = 2;
    while path.exists() && std::fs::read(&path).ok().as_deref() != Some(content.as_slice()) {
        let stem = file_name.trim_end_matches(&format!(".{SHARE_EXTENSION}"));
        path = folder.join(format!("{stem} ({number}).{SHARE_EXTENSION}"));
        number += 1;
    }
    crate::guard::write_atomic(&path, &content)?;
    Ok(path)
}

/// A mod someone sent.
pub struct Imported {
    pub game: String,
    pub title: String,
    pub name: String,
    /// The very same mod was already there: switched on, nothing added.
    pub already: bool,
}

/// Add the mod in a shared file, switched on. The owner's own mods are never
/// replaced: an arriving mod with a taken name gets a number.
pub fn import(connection: &Connection, bytes: &[u8]) -> Result<Imported> {
    let (game, title, mut game_mod) = from_share(bytes)?;
    let existing = list(connection, &game)?;
    // Already received (perhaps under a numbered name): switched on again.
    if let Some(same) = existing.iter().find(|other| stored_body(other) == stored_body(&game_mod)) {
        switch(connection, &game, Some(&same.name), true)?;
        return Ok(Imported { game, title, name: same.name.clone(), already: true });
    }
    game_mod.name = free_name(&existing, &game_mod.name);
    game_mod.enabled = true;
    save(connection, &game, &game_mod)?;
    Ok(Imported { game, title, name: game_mod.name, already: false })
}

/// Switch one mod (or all of the game's) on or off. Returns how many changed.
pub fn switch(connection: &Connection, game: &str, name: Option<&str>, on: bool) -> Result<usize> {
    let changed = match name {
        Some(name) => connection.execute(
            "UPDATE mods SET enabled = ?3 WHERE game = ?1 AND name = ?2 AND enabled != ?3",
            params![game, name, on],
        )?,
        None => connection.execute("UPDATE mods SET enabled = ?2 WHERE game = ?1 AND enabled != ?2", params![game, on])?,
    };
    Ok(changed)
}

pub fn delete(connection: &Connection, game: &str, name: &str) -> Result<bool> {
    Ok(connection.execute("DELETE FROM mods WHERE game = ?1 AND name = ?2", params![game, name])? > 0)
}

fn lua_bytes(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 4 + 2);
    out.push('"');
    for byte in bytes {
        out.push_str(&format!("\\{byte}"));
    }
    out.push('"');
    out
}

/// The mods as a Lua table for mods.lua.
pub fn lua(mods: &[Mod]) -> String {
    let quoted = |text: &str| lua_bytes(text.as_bytes());
    let mut out = String::from("{\n");
    for (mod_index, game_mod) in mods.iter().enumerate() {
        out.push_str(&format!("  {{ name = {}, after = {}, changes = {{\n", quoted(&game_mod.name), game_mod.after_seconds));
        for (change_index, change) in game_mod.changes.iter().enumerate() {
            let line = match change {
                Change::Replace { region, find, replace } => format!(
                    "kind = \"replace\", region = {}, find = {}, replace = {}",
                    quoted(region),
                    lua_bytes(find),
                    lua_bytes(replace)
                ),
                Change::Write { region, offset, bytes, was } => format!(
                    "kind = \"write\", region = {}, offset = {offset}, bytes = {}{}",
                    quoted(region),
                    lua_bytes(bytes),
                    was.as_deref().map(|was| format!(", was = {}", lua_bytes(was))).unwrap_or_default()
                ),
                Change::Poke { cpu, space, address, bytes, every_frame } => format!(
                    "kind = \"poke\", cpu = {}, space = {}, address = {address}, bytes = {}, every_frame = {every_frame}",
                    quoted(cpu),
                    quoted(space),
                    lua_bytes(bytes)
                ),
                Change::Intercept { cpu, space, address, bytes, when } => format!(
                    "kind = \"intercept\", cpu = {}, space = {}, address = {address}, bytes = {}{}",
                    quoted(cpu),
                    quoted(space),
                    lua_bytes(bytes),
                    when.as_deref().map(|when| format!(", when = {}", lua_bytes(when))).unwrap_or_default()
                ),
                Change::PenLink { palette, pen, entry } => {
                    format!("kind = \"pen_link\", palette = {}, pen = {pen}, entry = {entry}", quoted(palette))
                }
                Change::Color { palette, index, indirect, colors, frames } => format!(
                    "kind = \"color\", palette = {}, index = {index}, colors = {{ {} }}, frames = {frames}{}",
                    quoted(palette),
                    colors.iter().map(|rgb| (0xff00_0000u32 | rgb).to_string()).collect::<Vec<_>>().join(", "),
                    indirect.map(|indirect| format!(", indirect = {indirect}")).unwrap_or_default()
                ),
                Change::Sticker { when, seconds, .. } => format!(
                    "kind = \"sticker\", id = \"{}\", seconds = {seconds}{}",
                    change_id(mod_index, change_index),
                    when.as_ref().map(|when| format!(", when = {}", trigger_lua(when))).unwrap_or_default()
                ),
                Change::Say { text, when, .. } => format!(
                    "kind = \"say\", id = \"{}\", text = {}, when = {}",
                    change_id(mod_index, change_index),
                    quoted(text),
                    trigger_lua(when)
                ),
                Change::Draw { region, offset, layout, tile, x, y, rows } => {
                    let lines: Vec<String> = rows
                        .iter()
                        .map(|row| {
                            // One byte per pixel, 255 keeps it.
                            let bytes: Vec<u8> = row.iter().map(|pixel| pixel.unwrap_or(255)).collect();
                            lua_bytes(&bytes)
                        })
                        .collect();
                    format!(
                        "kind = \"draw\", region = {}, offset = {offset}, tile = {tile}, x = {x}, y = {y}, layout = {}, rows = {{ {} }}",
                        quoted(region),
                        layout_lua(layout),
                        lines.join(", ")
                    )
                }
            };
            out.push_str(&format!("    {{ {line} }},\n"));
        }
        out.push_str("  } },\n");
    }
    out.push('}');
    out
}

/// Where `text` may sit in `data` when the game uses its own letter codes:
/// positions whose bytes step like the letters do ("SCORE": S, then 16
/// codes lower, ...). Spaces, digits and punctuation match anything, since
/// games code them their own way (Pac-Man's space is '@'). Returns
/// (offset, code of 'A'); needs at least 3 letters.
pub fn relative_search(data: &[u8], text: &str, limit: usize) -> Vec<(usize, i32)> {
    let pattern: Vec<Option<i32>> =
        text.trim().to_ascii_uppercase().bytes().map(|c| c.is_ascii_uppercase().then_some(i32::from(c))).collect();
    let mut found = Vec::new();
    let Some(first) = pattern.iter().position(Option::is_some) else { return found };
    if pattern.iter().flatten().count() < 3 || data.len() < pattern.len() {
        return found;
    }
    for start in 0..=data.len() - pattern.len() {
        let base = i32::from(data[start + first]) - pattern[first].unwrap_or(0);
        let fits = pattern
            .iter()
            .enumerate()
            .all(|(i, letter)| letter.is_none_or(|letter| i32::from(data[start + i]) - letter == base));
        if fits {
            found.push((start, base + i32::from(b'A')));
            if found.len() >= limit {
                break;
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Result<Connection> {
        let connection = Connection::open_in_memory()?;
        create_table(&connection)?;
        Ok(connection)
    }

    #[test]
    fn mods_travel_in_a_file() -> Result<()> {
        let mine = store()?;
        let game_mod = parse(&json!({ "name": "Miam", "description": "MIAM SCORE", "changes": [
            { "region": ":maincpu", "find_text": "HIGH SCORE", "replace_text": "MIAM SCORE" },
            { "palette": ":palette", "index": 11, "rgb": "#ff66aa" }
        ] }))?;
        save(&mine, "mspacman", &game_mod)?;
        let folder = tempfile::tempdir()?;
        let path = export(&mine, folder.path(), "mspacman", "Ms. Pac-Man (bootleg)", "Miam")?;
        assert_eq!(path.file_name().unwrap(), "Ms. Pac-Man - Miam.pizza");
        assert!(is_share_file(&path));
        // Exported again: the same file, not a copy.
        assert_eq!(export(&mine, folder.path(), "mspacman", "Ms. Pac-Man (bootleg)", "Miam")?, path);

        // A friend with a mod of the same name gets the new one beside theirs.
        let friend = store()?;
        let theirs = parse(&json!({ "name": "Miam", "changes": [{ "palette": ":palette", "index": 1, "rgb": "#000000" }] }))?;
        save(&friend, "mspacman", &theirs)?;
        let bytes = std::fs::read(&path)?;
        let arrived = import(&friend, &bytes)?;
        assert_eq!((arrived.game.as_str(), arrived.name.as_str(), arrived.already), ("mspacman", "Miam 2", false));
        let kept = list(&friend, "mspacman")?;
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[1].changes, game_mod.changes);
        // The same file twice: nothing more.
        assert!(import(&friend, &bytes)?.already);
        assert_eq!(list(&friend, "mspacman")?.len(), 2);

        assert!(import(&friend, b"{\"format\": \"something else\"}").is_err());
        assert!(import(&friend, b"not json").is_err());
        assert_eq!(share_file_name("Out Run (sitdown/upright, Rev B)", "Tesla Run / v2"), "Out Run - Tesla Run v2.pizza");
        Ok(())
    }

    #[test]
    fn graphics_layouts_and_drawings() -> Result<()> {
        // Sega X-Board sprites: 4 bits per pixel, little-endian 32-bit words,
        // the leftmost pixel in the top nibble.
        let layout = parse_layout(&json!({ "packed": { "bpp": 4, "width": 16, "height": 2, "row_bytes": 8, "word_bytes": 4, "byte_order": "little" } }))?;
        assert_eq!(&layout.xs[..9], &[24, 28, 16, 20, 8, 12, 0, 4, 56]);
        assert_eq!(layout.ys, vec![0, 64]);
        assert_eq!(layout.planes, (0..4).map(Offset::Bits).collect::<Vec<_>>());
        // Plain bytes, two pixels each.
        let simple = parse_layout(&json!({ "packed": { "bpp": 4, "width": 4, "height": 1 } }))?;
        assert_eq!(simple.xs, vec![0, 4, 8, 12]);
        // A gfx_layout copied from MAME, with RGN_FRAC.
        let planar = parse_layout(&json!({ "layout": { "width": 2, "height": 1, "planes": ["RGN_FRAC(2,3)", "RGN_FRAC(1,3)+4", 0], "x": [0, 1], "y": [0], "increment": 64 } }))?;
        assert_eq!(planar.planes[1], Offset::Fraction { numerator: 1, denominator: 3, plus: 4 });
        assert!(layout_lua(&planar).contains("planes = { {2,3,0},{1,3,4},0 }"));
        let change = parse_change(&json!({ "draw": { "region": ":gfx1", "offset": "0x10", "packed": { "bpp": 4, "width": 4, "height": 2 }, "x": 1, "rows": ["f.", "0a"] } }))?;
        let Change::Draw { rows, x, .. } = &change else { panic!("not a draw") };
        assert_eq!((rows[0].clone(), rows[1].clone(), *x), (vec![Some(15), None], vec![Some(0), Some(10)], 1));
        // Back as the AI wrote it.
        assert_eq!(parse_change(&change_json(&change))?, change);
        // Too wide, or a pen too big for the planes.
        assert!(parse_change(&json!({ "draw": { "region": ":gfx1", "packed": { "bpp": 2, "width": 2, "height": 1 }, "rows": ["000"] } })).is_err());
        assert!(parse_change(&json!({ "draw": { "region": ":gfx1", "packed": { "bpp": 2, "width": 2, "height": 1 }, "rows": ["9"] } })).is_err());
        let game_mod = Mod { name: "d".into(), description: String::new(), enabled: true, after_seconds: 0.0, changes: vec![change], backdrop: None };
        assert!(lua(&[game_mod]).contains(r#"kind = "draw", region = "\58\103\102\120\49", offset = 16"#));
        Ok(())
    }

    #[test]
    fn a_photo_becomes_a_backdrop_and_comes_back() -> Result<()> {
        let photo = image::RgbImage::from_fn(300, 200, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 200]));
        let mut jpeg = Vec::new();
        photo.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)?;
        let backdrop = pixelate(&jpeg, true, 64, 40)?;
        assert_eq!((backdrop.width, backdrop.height), (48, 64));
        let small = image::load_from_memory(&backdrop.png)?.to_rgb8();
        // 6 levels per channel, dimmed to 40%: never brighter than 102.
        assert!(small.pixels().all(|pixel| pixel.0.iter().all(|channel| *channel <= 102)));
        assert_eq!(pixelate(&jpeg, false, 64, 40)?.width, 64);
        assert!(pixelate(b"not a picture", true, 64, 40).is_err());
        assert_eq!(from_base64(&to_base64(b"pizza!"))?, b"pizza!");

        let connection = store()?;
        let mut body = json!({ "name": "photo", "backdrop": backdrop_json(&backdrop) });
        let game_mod = parse(&body)?;
        assert!(game_mod.changes.is_empty());
        save(&connection, "mspacman", &game_mod)?;
        assert_eq!(list(&connection, "mspacman")?[0].backdrop.as_ref(), Some(&backdrop));
        assert_eq!(to_json(&game_mod)["backdrop"]["blocks"], "48x64");
        body["backdrop"] = json!({ "keep": true });
        assert!(parse(&body).is_err());

        let artwork = tempfile::tempdir()?;
        let mut with_sticker = game_mod.clone();
        let (png, ..) = crate::media::sticker(&jpeg, 24, true, Some("player 1"))?;
        with_sticker.changes.push(parse_change(&json!({
            "sticker_png_base64": to_base64(&png), "x": 0.1, "y": 0.5, "width": 0.25,
            "when": { "cpu": ":maincpu", "address": "0x4e14", "every": 10 }
        }))?);
        let mods = [with_sticker];
        assert!(needs_art(&mods));
        assert_eq!(write_art(&mods, true, artwork.path())?, (48, 64));
        let layout = std::fs::read_to_string(artwork.path().join("insert-pizza-mod/default.lay"))?;
        assert!(layout.contains(r#"blend="add""#) && layout.contains(r#"width="48" height="64""#), "{layout}");
        assert!(layout.contains(r#"id="insert_pizza_sticker_1_1""#) && layout.contains(r#"state="1""#), "{layout}");
        let big = image::open(artwork.path().join("insert-pizza-mod/backdrop.png"))?;
        assert_eq!((big.width(), big.height()), (48 * 19, 64 * 19));
        assert!(lua(&mods).contains(r#"kind = "sticker", id = "1_1""#));
        assert!(lua(&mods).contains(r#"test = "every", value = 10"#));
        // RAM named by the driver (Out Run's work RAM sits behind a mapper).
        let by_name = parse_trigger(&json!({ "share": ":workram", "offset": "0x861", "bcd": true, "becomes": 75 }))?;
        let shown = trigger_json(&by_name);
        assert_eq!((shown["share"].as_str(), shown["offset"].as_str()), (Some(":workram"), Some("0x861")));
        assert!(shown.get("cpu").is_none());
        assert_eq!(parse_trigger(&shown)?.kind, by_name.kind);
        assert!(trigger_lua(&by_name).contains("address = 2145"));
        assert!(parse_trigger(&json!({ "share": ":workram", "becomes": 75 })).is_err());
        Ok(())
    }

    #[test]
    fn checks_saves_switches_and_deletes() -> Result<()> {
        let connection = store()?;
        let game_mod = parse(&json!({
            "name": "miam",
            "description": "HIGH SCORE becomes MIAM SCORE",
            "after_seconds": 3,
            "changes": [
                { "region": ":maincpu", "find_text": "HIGH@SCORE", "replace_text": "MIAM@SCORE" },
                { "region": ":gfx1", "offset": "0x10", "bytes_hex": "ff 00", "was_hex": "0000" },
                { "cpu": ":maincpu", "address": 19988, "bytes_hex": "05", "every_frame": true },
                { "palette": ":palette", "index": 3, "rgb": "#FF80C0" }
            ]
        }))?;
        save(&connection, "mspacman", &game_mod)?;
        let stored = list(&connection, "mspacman")?;
        assert_eq!(stored, vec![game_mod.clone()]);
        assert_eq!(modded_games(&connection)?, BTreeMap::from([("mspacman".to_owned(), true)]));
        assert_eq!(switch(&connection, "mspacman", None, false)?, 1);
        assert!(enabled(&connection, "mspacman")?.is_empty());
        assert_eq!(modded_games(&connection)?, BTreeMap::from([("mspacman".to_owned(), false)]));
        assert_eq!(switch(&connection, "mspacman", Some("miam"), true)?, 1);
        let lua = lua(&enabled(&connection, "mspacman")?);
        assert!(lua.contains("kind = \"replace\""));
        assert!(lua.contains("colors = { 4294934720 }"));
        let ghost = parse(&json!({ "name": "g", "changes": [
            { "cpu": ":maincpu", "address": "0x4ff3", "bytes_hex": "1f", "when_hex": "01", "on_game_write": true },
            { "palette": ":palette", "pen": 125, "colour_table_entry": 1 }
        ] }))
        .unwrap();
        assert_eq!(parse(&to_json(&ghost)).unwrap().changes, ghost.changes);
        assert!(super::lua(&[ghost]).contains("kind = \"intercept\""));
        let rainbow = parse(&json!({ "name": "r", "changes": [{ "palette": ":palette", "index": 5, "indirect": false, "rgb": "rainbow" }] })).unwrap();
        assert!(matches!(&rainbow.changes[0], Change::Color { colors, frames: 4, .. } if colors.len() == 12));
        assert!(delete(&connection, "mspacman", "miam")?);
        assert!(list(&connection, "mspacman")?.is_empty());
        Ok(())
    }

    #[test]
    fn refuses_changes_that_cannot_work() {
        let mod_with = |change: Value| parse(&json!({ "name": "x", "changes": [change] }));
        assert!(mod_with(json!({ "region": ":maincpu", "find_text": "HIGH", "replace_text": "MIAM!" })).is_err());
        assert!(mod_with(json!({ "region": "maincpu", "find_text": "HIGH", "replace_text": "MIAM" })).is_err());
        assert!(mod_with(json!({ "region": ":maincpu", "offset": 4, "bytes_hex": "abc" })).is_err());
        assert!(mod_with(json!({ "palette": ":palette", "index": 1, "rgb": "pink" })).is_err());
        assert!(mod_with(json!({ "cpu": ":maincpu", "space": "disk", "address": 1, "bytes_hex": "00" })).is_err());
        assert!(parse(&json!({ "name": "", "changes": [] })).is_err());
    }

    #[test]
    fn finds_text_in_the_game_s_own_letter_codes() {
        // A board whose 'A' is tile 0x0a: "SCORE" is 1c 0c 18 1b 0e.
        let data = [0x00, 0x1c, 0x0c, 0x18, 0x1b, 0x0e, 0x00];
        assert_eq!(relative_search(&data, "score", 10), vec![(1, 0x0a)]);
        assert!(relative_search(b"HIGH SCORE", "SCORE", 10).contains(&(5, 0x41)));
        assert_eq!(relative_search(b"..HIGH@SCORE..", "high score", 10), vec![(2, 0x41)]);
    }
}
