//! Pictures and voices for game mods: the owner's photos (dropped on the
//! window, kept in data/pictures), stickers made from them (pixelated like
//! the game, with a caption), and short voice lines spoken by the
//! computer's own speech synthesis, all offline. A mod keeps the finished
//! sticker and sound, so it plays the same on another machine.

use anyhow::{Context, Result, bail, ensure};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
};

/// The largest picture accepted.
pub const MAX_PICTURE: u64 = 40 << 20;
const PICTURE_TYPES: [&str; 6] = ["png", "jpg", "jpeg", "heic", "heif", "webp"];

pub fn pictures_dir(data: &Path) -> PathBuf {
    data.join("pictures")
}

/// Whether a dropped file looks like a picture.
pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| PICTURE_TYPES.contains(&ext.to_ascii_lowercase().as_str()))
}

/// A short name for a picture: lowercase letters, digits and dashes.
fn picture_name(path: &Path) -> String {
    clean_picture_name(&path.file_stem().map(|stem| stem.to_string_lossy()).unwrap_or_default())
}

/// Any text as a picture name: lowercase letters, digits and dashes, never
/// empty, never a path.
pub fn clean_picture_name(text: &str) -> String {
    let mut name = String::new();
    for c in text.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            name.push(c);
        } else if !name.ends_with('-') && !name.is_empty() {
            name.push('-');
        }
    }
    let name = name.trim_end_matches('-').chars().take(40).collect::<String>();
    if name.is_empty() { "photo".to_owned() } else { name }
}

/// Keep a picture in data/pictures (PNG or JPEG; others are converted).
/// Returns its name.
pub fn import_picture(data: &Path, source: &Path) -> Result<String> {
    ensure!(is_picture(source), "Pictures are PNG, JPEG, HEIC or WEBP files");
    let size = fs::metadata(source).with_context(|| format!("No picture at {}", source.display()))?.len();
    ensure!(size <= MAX_PICTURE, "The picture is too large (40 MB at most)");
    let bytes = fs::read(source)?;
    let png_or_jpeg = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Png) => Some("png"),
        Ok(image::ImageFormat::Jpeg) => Some("jpg"),
        _ => None,
    };
    let folder = pictures_dir(data);
    fs::create_dir_all(&folder)?;
    let base = picture_name(source);
    let mut name = base.clone();
    let mut n = 2;
    while list_pictures(data).iter().any(|(other, _)| *other == name) {
        name = format!("{base}-{n}");
        n += 1;
    }
    match png_or_jpeg {
        Some(ext) => crate::guard::write_atomic(&folder.join(format!("{name}.{ext}")), &bytes)?,
        None => {
            // HEIC (iPhone photos) and others: the system converts them.
            let target = folder.join(format!("{name}.jpg"));
            let converted = if cfg!(target_os = "macos") {
                crate::platform::command("sips").args(["-s", "format", "jpeg"]).arg(source).arg("--out").arg(&target).output()
            } else {
                crate::platform::command("magick").arg(source).arg(&target).output()
            };
            ensure!(
                converted.is_ok_and(|output| output.status.success()) && target.is_file(),
                "Could not read this picture: save it as JPEG or PNG"
            );
        }
    }
    Ok(name)
}

/// The owner's pictures: (name, file), by name.
pub fn list_pictures(data: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = fs::read_dir(pictures_dir(data))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ["png", "jpg"].contains(&ext))
        })
        .filter_map(|path| Some((path.file_stem()?.to_string_lossy().into_owned(), path)))
        .collect();
    found.sort();
    found
}

pub fn picture(data: &Path, name: &str) -> Result<Vec<u8>> {
    let wanted = name.trim().to_lowercase();
    let pictures = list_pictures(data);
    let (_, path) = pictures
        .iter()
        .find(|(name, _)| *name == wanted)
        .with_context(|| {
            let names: Vec<&str> = pictures.iter().map(|(name, _)| name.as_str()).collect();
            if names.is_empty() {
                "No pictures yet: drop a photo on the Insert Pizza window first".to_owned()
            } else {
                format!("No picture named {wanted:?}. Pictures: {}", names.join(", "))
            }
        })?;
    Ok(fs::read(path)?)
}

/// A small picture made bigger with square pixels, to look at it.
pub fn enlarge(png: &[u8], scale: u32) -> Result<Vec<u8>> {
    let small = image::load_from_memory(png)?;
    let big = small.resize_exact(small.width() * scale, small.height() * scale, image::imageops::FilterType::Nearest);
    let mut out = Vec::new();
    big.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

/// A preview of a photo, `side` pixels at most.
pub fn thumbnail(photo: &[u8], side: u32) -> Result<Vec<u8>> {
    let picture = image::load_from_memory(photo)?.thumbnail(side, side);
    let mut out = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

/// Colours like old hardware: a bit more vivid, 6 levels per channel.
fn arcade_colours(picture: &mut image::RgbaImage) {
    for pixel in picture.pixels_mut() {
        let [red, green, blue, _] = pixel.0.map(f32::from);
        let gray = red * 0.299 + green * 0.587 + blue * 0.114;
        for channel in pixel.0.iter_mut().take(3) {
            let vivid = (gray + (f32::from(*channel) - gray) * 1.25).clamp(0.0, 255.0);
            *channel = ((vivid / 51.0).round() * 51.0) as u8;
        }
    }
}

/// A sticker from a photo: a square cut from the middle (the upper part
/// for portraits), `pixels` blocks across, round or framed, with an
/// optional caption under it in a pixel font. Returns the PNG (one pixel
/// per block) and its size.
pub fn sticker(photo: &[u8], pixels: u32, round: bool, caption: Option<&str>) -> Result<(Vec<u8>, u32, u32)> {
    ensure!((12..=96).contains(&pixels), "pixels: 12 to 96");
    let source = image::load_from_memory(photo).context("not a PNG or JPEG picture")?.to_rgba8();
    let (width, height) = source.dimensions();
    ensure!(width >= 8 && height >= 8, "the picture is too small");
    let side = width.min(height);
    // Portraits: faces sit in the upper part.
    let top = if height > width { (height - side) / 4 } else { 0 };
    let square = image::imageops::crop_imm(&source, (width - side) / 2, top, side, side).to_image();
    let inner = pixels - 4;
    let mut face = image::imageops::resize(&square, inner, inner, image::imageops::FilterType::Triangle);
    arcade_colours(&mut face);
    let caption = caption.map(str::trim).filter(|text| !text.is_empty()).map(str::to_uppercase);
    let text = caption.as_deref().map(render_text).transpose()?;
    let text_width = text.as_ref().map_or(0, |text| text.width() + 2);
    let sheet_width = pixels.max(text_width);
    let sheet_height = pixels + text.as_ref().map_or(0, |text| text.height() + 3);
    let mut sheet = image::RgbaImage::new(sheet_width, sheet_height);
    let left = (sheet_width - pixels) / 2;
    let dark = image::Rgba([16, 8, 24, 255]);
    let light = image::Rgba([255, 240, 200, 255]);
    let center = (pixels as f32 - 1.0) / 2.0;
    for y in 0..pixels {
        for x in 0..pixels {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            let radius = pixels as f32 / 2.0;
            let ring = if round {
                if distance > radius {
                    continue;
                }
                radius - distance
            } else {
                f32::from(x.min(y).min(pixels - 1 - x).min(pixels - 1 - y) as u16) + 0.5
            };
            let color = if ring < 1.0 {
                dark
            } else if ring < 2.0 {
                light
            } else {
                let (u, v) = (x.saturating_sub(2).min(inner - 1), y.saturating_sub(2).min(inner - 1));
                *face.get_pixel(u, v)
            };
            sheet.put_pixel(left + x, y, color);
        }
    }
    if let Some(text) = text {
        let x0 = (sheet_width - text.width()) / 2;
        let y0 = pixels + 2;
        // Dark outline, then the letters.
        for (x, y, pixel) in text.enumerate_pixels() {
            if pixel.0[3] > 0 {
                for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1), (1, 1)] {
                    let (nx, ny) = (x0 as i32 + x as i32 + dx, y0 as i32 + y as i32 + dy);
                    if nx >= 0 && ny >= 0 && (nx as u32) < sheet_width && (ny as u32) < sheet_height {
                        sheet.put_pixel(nx as u32, ny as u32, dark);
                    }
                }
            }
        }
        for (x, y, pixel) in text.enumerate_pixels() {
            if pixel.0[3] > 0 {
                sheet.put_pixel(x0 + x, y0 + y, image::Rgba([255, 220, 60, 255]));
            }
        }
    }
    let mut png = Vec::new();
    sheet.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok((png, sheet_width, sheet_height))
}

/// A picture made of pens: cut to width:height (the upper part of
/// portraits), each pixel the pen of the nearest of `colours`; see-through
/// pixels are kept (None).
pub fn to_pens(photo: &[u8], width: u32, height: u32, colours: &[(u8, [u8; 3])]) -> Result<Vec<Vec<Option<u8>>>> {
    ensure!(!colours.is_empty(), "colours: at least one pen with its colour");
    ensure!((1..=1024).contains(&width) && (1..=1024).contains(&height), "1 to 1024 pixels across and down");
    let source = image::load_from_memory(photo).context("not a PNG or JPEG picture")?.to_rgba8();
    let (source_width, source_height) = source.dimensions();
    // Cut to the shape asked for, keeping the middle (the top for portraits).
    let wanted = f64::from(width) / f64::from(height);
    let (cut_width, cut_height) = if f64::from(source_width) / f64::from(source_height) > wanted {
        ((f64::from(source_height) * wanted) as u32, source_height)
    } else {
        (source_width, (f64::from(source_width) / wanted) as u32)
    };
    let left = (source_width - cut_width) / 2;
    let top = if source_height > source_width { (source_height - cut_height) / 4 } else { (source_height - cut_height) / 2 };
    let cut = image::imageops::crop_imm(&source, left, top, cut_width.max(1), cut_height.max(1)).to_image();
    let small = image::imageops::resize(&cut, width, height, image::imageops::FilterType::Triangle);
    Ok((0..height)
        .map(|y| {
            (0..width)
                .map(|x| {
                    let [red, green, blue, alpha] = small.get_pixel(x, y).0;
                    if alpha < 128 {
                        return None;
                    }
                    // "Redmean": closer to how eyes compare colours than plain RGB.
                    colours
                        .iter()
                        .min_by_key(|(_, [r, g, b])| {
                            let mean = (i32::from(red) + i32::from(*r)) / 2;
                            let (dr, dg, db) = (i32::from(red) - i32::from(*r), i32::from(green) - i32::from(*g), i32::from(blue) - i32::from(*b));
                            ((512 + mean) * dr * dr >> 8) + 4 * dg * dg + ((767 - mean) * db * db >> 8)
                        })
                        .map(|(pen, _)| *pen)
                })
                .collect()
        })
        .collect())
}

/// Text as pens: letters in `pen`, an outline in `outline` if given,
/// the rest kept (None). 8 pixels high times `scale`, plus the outline.
pub fn text_pens(text: &str, pen: u8, outline: Option<u8>, scale: u32) -> Result<Vec<Vec<Option<u8>>>> {
    ensure!((1..=8).contains(&scale), "scale: 1 to 8");
    let small = render_text(text)?;
    let letters = image::imageops::resize(&small, small.width() * scale, small.height() * scale, image::imageops::FilterType::Nearest);
    let pad = u32::from(outline.is_some());
    let (width, height) = (letters.width() + 2 * pad, letters.height() + 2 * pad);
    let ink = |x: i64, y: i64| -> bool {
        x >= 0 && y >= 0 && (x as u32) < letters.width() && (y as u32) < letters.height() && letters.get_pixel(x as u32, y as u32).0[3] > 0
    };
    Ok((0..height as i64)
        .map(|y| {
            (0..width as i64)
                .map(|x| {
                    let (lx, ly) = (x - i64::from(pad), y - i64::from(pad));
                    if ink(lx, ly) {
                        Some(pen)
                    } else if outline.is_some() && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|(dx, dy)| ink(lx + dx, ly + dy)) {
                        outline
                    } else {
                        None
                    }
                })
                .collect()
        })
        .collect())
}

/// A caption in the selector's pixel font, 8 pixels high, letters solid.
fn render_text(text: &str) -> Result<image::RgbaImage> {
    ensure!(text.chars().count() <= 24, "caption: 24 characters at most");
    let font = fontdue::Font::from_bytes(
        include_bytes!("../assets/PressStart2P-Regular.ttf").as_slice(),
        fontdue::FontSettings::default(),
    )
    .map_err(anyhow::Error::msg)?;
    let size = 8.0;
    let width: f32 = text.chars().map(|c| font.metrics(c, size).advance_width).sum();
    let mut out = image::RgbaImage::new(width.ceil().max(1.0) as u32, 8);
    let mut pen = 0.0f32;
    for c in text.chars() {
        let (metrics, coverage) = font.rasterize(c, size);
        let top = 8 - metrics.height as i32 - metrics.ymin;
        for y in 0..metrics.height {
            for x in 0..metrics.width {
                if coverage[y * metrics.width + x] >= 128 {
                    let (px, py) = (pen.round() as i32 + metrics.xmin + x as i32, top + y as i32);
                    if px >= 0 && py >= 0 && (px as u32) < out.width() && (py as u32) < out.height() {
                        out.put_pixel(px as u32, py as u32, image::Rgba([255, 255, 255, 255]));
                    }
                }
            }
        }
        pen += metrics.advance_width;
    }
    Ok(out)
}

/// A voice line spoken by this computer (macOS speech, Windows speech, or
/// espeak-ng on Linux), as a WAV file. "arcade" (the default) sounds like the sampled
/// voices of 80s cabinets; "clear" is a natural voice; any other name is
/// a voice of the system. `french` picks French voices.
pub fn speak(text: &str, voice: &str, french: bool) -> Result<Vec<u8>> {
    let text = text.trim();
    ensure!(!text.is_empty() && text.chars().count() <= 120, "say: 1 to 120 characters");
    ensure!(!text.chars().any(char::is_control), "say: one line of text");
    let file = tempfile::Builder::new().suffix(".wav").tempfile()?;
    let arcade = voice.is_empty() || voice == "arcade";
    if cfg!(target_os = "macos") {
        let system_voice = match (voice, french) {
            ("" | "arcade", false) => "Fred",
            ("clear", false) => "Samantha",
            ("" | "arcade" | "clear", true) => "Thomas",
            (other, _) => other,
        };
        let mut output = crate::platform::command("say")
            .args(["-v", system_voice, "-o"])
            .arg(file.path())
            .args(["--data-format=LEI16@22050", "--", text])
            .stdin(Stdio::null())
            .output()
            .context("The speech synthesis of this Mac did not answer")?;
        if !output.status.success() && french {
            // Not every Mac has Thomas: any French voice.
            output = crate::platform::command("say")
                .args(["-v", "Eddy (Français (France))", "-o"])
                .arg(file.path())
                .args(["--data-format=LEI16@22050", "--", text])
                .output()?;
        }
        ensure!(output.status.success(), "No voice named {system_voice:?} on this Mac");
    } else if cfg!(windows) {
        speak_on_windows(text, voice, arcade, french, file.path())?;
    } else {
        let language = if french { "fr" } else { "en" };
        let mut done = false;
        // The text goes in on stdin, never as an argument: a line starting
        // with '-' must be spoken, not read as an option.
        for program in ["espeak-ng", "espeak"] {
            let started = crate::platform::command(program)
                .args(["-v", language, "--stdin", "-w"])
                .arg(file.path())
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            if let Ok(mut child) = started {
                if let Some(mut input) = child.stdin.take() {
                    std::io::Write::write_all(&mut input, text.as_bytes())?;
                }
                done = child.wait()?.success();
                break;
            }
        }
        ensure!(done, "Voices need espeak-ng on this computer (sudo pacman -S espeak-ng, or apt install espeak-ng)");
    }
    let (rate, samples) = read_wav(&fs::read(file.path())?)?;
    ensure!(!samples.is_empty(), "The voice came out empty");
    let (rate, samples) = if arcade { crunch(rate, &samples) } else { (rate, samples) };
    ensure!(samples.len() as u32 <= rate * 8, "say: the line is too long to speak in 8 seconds");
    Ok(write_wav(rate, &samples))
}

/// Windows' own speech synthesis, through PowerShell. The text, the voice
/// and the file go in as environment variables, never in the script: any
/// text is spoken as it is. "arcade" asks for a man's voice, like the
/// cabinets of the 80s.
fn speak_on_windows(text: &str, voice: &str, arcade: bool, french: bool, wav: &Path) -> Result<()> {
    const SCRIPT: &str = "$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Speech
$speech = New-Object System.Speech.Synthesis.SpeechSynthesizer
if ($env:INSERT_PIZZA_VOICE) {
    $speech.SelectVoice($env:INSERT_PIZZA_VOICE)
} else {
    $culture = [System.Globalization.CultureInfo]::GetCultureInfo($env:INSERT_PIZZA_CULTURE)
    $speech.SelectVoiceByHints($env:INSERT_PIZZA_GENDER, 'Adult', 0, $culture)
}
$format = New-Object System.Speech.AudioFormat.SpeechAudioFormatInfo(22050, 'Sixteen', 'Mono')
$speech.SetOutputToWaveFile($env:INSERT_PIZZA_WAV, $format)
$speech.Speak($env:INSERT_PIZZA_SAY)
$speech.Dispose()
";
    // -EncodedCommand: the script as UTF-16 in base64, read as it is.
    let script: Vec<u8> = SCRIPT.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let named = !matches!(voice, "" | "arcade" | "clear");
    let output = crate::platform::command("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand"])
        .arg(crate::mods::to_base64(&script))
        .env("INSERT_PIZZA_SAY", text)
        .env("INSERT_PIZZA_WAV", wav)
        .env("INSERT_PIZZA_VOICE", if named { voice } else { "" })
        .env("INSERT_PIZZA_CULTURE", if french { "fr-FR" } else { "en-US" })
        .env("INSERT_PIZZA_GENDER", if arcade { "Male" } else { "NotSet" })
        .stdin(Stdio::null())
        .output()
        .context("The speech synthesis of this PC did not answer")?;
    ensure!(
        output.status.success(),
        "{}",
        if named { format!("No voice named {voice:?} on this PC") } else { "The speech synthesis of this PC did not answer".to_owned() }
    );
    Ok(())
}

/// 80s sampled speech: 11 kHz, 6 bits.
fn crunch(rate: u32, samples: &[i16]) -> (u32, Vec<i16>) {
    let step = (rate / 11025).max(1) as usize;
    let out = samples
        .chunks(step)
        .map(|chunk| {
            let mean = chunk.iter().map(|&s| i32::from(s)).sum::<i32>() / chunk.len() as i32;
            // A little louder, then 64 levels.
            let loud = (mean * 3 / 2).clamp(-32768, 32767);
            ((loud >> 10) << 10) as i16
        })
        .collect();
    (rate / step as u32, out)
}

/// Mono 16-bit samples from a WAV (the first channel).
fn read_wav(bytes: &[u8]) -> Result<(u32, Vec<i16>)> {
    ensure!(bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE", "not a WAV file");
    let (mut rate, mut channels, mut bits) = (0u32, 1u16, 16u16);
    let mut at = 12;
    while at + 8 <= bytes.len() {
        let id = &bytes[at..at + 4];
        let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into()?) as usize;
        let body = &bytes[at + 8..(at + 8 + size).min(bytes.len())];
        if id == b"fmt " && body.len() >= 16 {
            channels = u16::from_le_bytes(body[2..4].try_into()?);
            rate = u32::from_le_bytes(body[4..8].try_into()?);
            bits = u16::from_le_bytes(body[14..16].try_into()?);
        } else if id == b"data" {
            ensure!(bits == 16 && rate > 0 && channels > 0, "WAV: 16-bit samples expected");
            let frame = 2 * channels as usize;
            let samples = body.chunks_exact(frame).map(|f| i16::from_le_bytes([f[0], f[1]])).collect();
            return Ok((rate, samples));
        }
        at += 8 + size + (size & 1);
    }
    bail!("WAV without sound data")
}

fn write_wav(rate: u32, samples: &[i16]) -> Vec<u8> {
    let data_size = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_size as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    for sample in samples {
        out.extend_from_slice(&sample.to_le_bytes());
    }
    out
}

/// Seconds of sound in a WAV made by `speak`.
pub fn wav_seconds(wav: &[u8]) -> f64 {
    read_wav(wav).map_or(0.0, |(rate, samples)| samples.len() as f64 / f64::from(rate))
}

/// Play a sound file next to the game, without waiting. `volume` is the
/// game's attenuation in dB (0 = full).
pub fn play_sound(path: &Path, volume: i64) {
    let gain = 10f64.powf(volume.clamp(-60, 0) as f64 / 20.0);
    #[cfg(windows)]
    play_on_windows(path, gain);
    #[cfg(not(windows))]
    play_with_player(path, gain);
}

/// A player program of the system plays the sound.
#[cfg(not(windows))]
fn play_with_player(path: &Path, gain: f64) {
    let players: Vec<std::process::Command> = if cfg!(target_os = "macos") {
        let mut afplay = crate::platform::command("afplay");
        afplay.arg("-v").arg(format!("{gain:.3}")).arg(path);
        vec![afplay]
    } else {
        let mut pw = crate::platform::command("pw-play");
        pw.arg("--volume").arg(format!("{gain:.3}")).arg(path);
        let mut pa = crate::platform::command("paplay");
        pa.arg(path);
        let mut alsa = crate::platform::command("aplay");
        alsa.arg("-q").arg(path);
        vec![pw, pa, alsa]
    };
    for mut player in players {
        let started = player.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
        if let Ok(mut child) = started {
            // Reap it in the background so it never lingers as a zombie.
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            return;
        }
    }
}

/// Windows plays a WAV from memory itself, without a player program: the
/// sound is made quieter first, then played to its end in a thread of its own.
#[cfg(windows)]
fn play_on_windows(path: &Path, gain: f64) {
    let Ok((rate, samples)) = fs::read(path).map_err(anyhow::Error::from).and_then(|bytes| read_wav(&bytes)) else {
        return;
    };
    let quieter: Vec<i16> = samples.iter().map(|&sample| (f64::from(sample) * gain) as i16).collect();
    let wav = write_wav(rate, &quieter);
    std::thread::spawn(move || {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_MEMORY, SND_NODEFAULT, SND_SYNC};
        // SAFETY: the sound stays in memory until PlaySoundW returns, once
        // it has played.
        unsafe { PlaySoundW(wav.as_ptr().cast(), std::ptr::null_mut(), SND_MEMORY | SND_NODEFAULT | SND_SYNC) };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stickers_have_a_frame_and_a_caption() -> Result<()> {
        let photo = image::RgbImage::from_fn(200, 300, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        let mut jpeg = Vec::new();
        photo.write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)?;
        let (png, width, height) = sticker(&jpeg, 32, true, Some("good job player 1!"))?;
        assert!(width > 32 && height == 32 + 8 + 3, "{width}x{height}");
        let picture = image::load_from_memory(&png)?.to_rgba8();
        // Round: the corner is see-through, the middle is not.
        assert_eq!(picture.get_pixel((width - 32) / 2, 0).0[3], 0);
        assert_eq!(picture.get_pixel(width / 2, 16).0[3], 255);
        let (_, square_width, square_height) = sticker(&jpeg, 24, false, None)?;
        assert_eq!((square_width, square_height), (24, 24));
        assert!(sticker(b"nope", 32, true, None).is_err());
        Ok(())
    }

    #[test]
    fn photos_and_text_become_pens() -> Result<()> {
        let photo = image::RgbImage::from_fn(60, 40, |x, _| if x < 30 { image::Rgb([250, 10, 10]) } else { image::Rgb([10, 10, 240]) });
        let mut png = Vec::new();
        photo.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
        let pens = to_pens(&png, 6, 4, &[(3, [255, 0, 0]), (7, [0, 0, 255])])?;
        assert_eq!(pens.len(), 4);
        assert_eq!((pens[0][0], pens[0][5]), (Some(3), Some(7)));
        let text = text_pens("J", 1, Some(2), 2)?;
        assert_eq!(text.len(), 18);
        assert!(text.iter().flatten().any(|pen| *pen == Some(1)) && text.iter().flatten().any(|pen| *pen == Some(2)));
        assert!(text_pens("J", 1, None, 9).is_err());
        Ok(())
    }

    #[test]
    fn wav_round_trip_and_crunch() -> Result<()> {
        let samples: Vec<i16> = (0..22050).map(|i| ((i as f32 / 10.0).sin() * 8000.0) as i16).collect();
        let wav = write_wav(22050, &samples);
        let (rate, back) = read_wav(&wav)?;
        assert_eq!((rate, back.len()), (22050, 22050));
        let (rate, crunched) = crunch(rate, &back);
        assert_eq!(rate, 11025);
        assert!(crunched.iter().all(|s| s % 1024 == 0));
        assert!((wav_seconds(&write_wav(rate, &crunched)) - 1.0).abs() < 0.01);
        Ok(())
    }

    #[test]
    fn pictures_get_simple_names() -> Result<()> {
        assert_eq!(picture_name(Path::new("/x/Mémé Été 2024!.JPG")), "meme-ete-2024");
        let data = tempfile::tempdir()?;
        let source = data.path().join("Space Cat.png");
        image::RgbImage::new(10, 10).save(&source)?;
        assert_eq!(import_picture(data.path(), &source)?, "space-cat");
        assert_eq!(import_picture(data.path(), &source)?, "space-cat-2");
        assert_eq!(list_pictures(data.path()).len(), 2);
        assert!(picture(data.path(), "Space-Cat").is_ok());
        assert!(picture(data.path(), "nobody").is_err());
        Ok(())
    }
}
