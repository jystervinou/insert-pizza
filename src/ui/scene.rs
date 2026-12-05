//! What is on screen: a cute 8-bit arcade (checkerboard night, floating
//! pixel treats) with a high-score style game list, a little TV, a marquee,
//! Peppi the pizza mascot, and the attract mode.

use super::{
    App, Mode, ROWS, Shelf, Ui,
    draw::{
        ArtState, Align, BEZEL, BLACK, CANDY, CARD, CHECKER, CHROME, CYAN, DEEP, Fill, H, HOT, Hit, ICE, INK, Icon, LILAC, MINT, NIGHT,
        MUTED, ORANGE, PANEL, PINK, PLUM, Painter, SHADOW, STATIC, SUNSET, Stops, W, WHITE, YELLOW, alpha, hash, rainbow, rect, wave,
    },
    pixel::Sprite,
    search,
};
use crate::i18n::{tr, trf};
use anyhow::Result;
use sdl3::{
    pixels::Color,
    render::{BlendMode, FRect, WindowCanvas},
};

const LIST_X: f32 = 24.0;
const LIST_W: f32 = 584.0;
const LIST_TOP: f32 = 190.0;
const ROW_H: f32 = 43.0;
const MONITOR: FRect = FRect { x: 630.0, y: 136.0, w: 626.0, h: 372.0 };
const PLATE: FRect = FRect { x: 630.0, y: 518.0, w: 626.0, h: 108.0 };
/// The name on the box.
pub const NAME: &str = "INSERT PIZZA";
const CHEESE: &Stops = &[
    (0.0, Color::RGB(255, 244, 170)),
    (0.5, Color::RGB(255, 216, 84)),
    (0.5, Color::RGB(255, 168, 60)),
    (1.0, Color::RGB(255, 132, 48)),
];
const CRUST: Color = Color::RGB(74, 20, 34);

pub fn row_y(ui: &Ui, row: usize) -> f32 {
    LIST_TOP + (row as f32 - ui.scroll) * ROW_H
}

pub fn frame(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>, pending: bool) -> Result<()> {
    c.set_draw_color(INK);
    c.clear();
    let t = ui.time;
    backdrop(p, c, t, matches!(ui.mode, Mode::Attract | Mode::Boot))?;
    match ui.mode {
        Mode::Attract => attract(p, c, ui, app)?,
        Mode::Boot => boot(p, c, ui)?,
        _ => {
            header(p, c, ui, app)?;
            list(p, c, ui, app)?;
            monitor(p, c, ui, app, pending)?;
            plate(p, c, ui, app)?;
            footer(p, c, ui)?;
            letter_flash(p, c, ui)?;
            if ui.mode == Mode::Options {
                options(p, c, ui)?;
            }
            if ui.mode == Mode::Playing {
                get_ready(p, c, ui)?;
            }
            if ui.mode == Mode::Roulette {
                roulette(p, c, ui)?;
            }
        }
    }
    if ui.replace_ask.is_some() && ui.mode != Mode::Playing {
        replace_ask(p, c, ui)?;
    }
    particles(p, c, ui)?;
    toast(p, c, ui)?;
    Ok(())
}

// Backdrop ---------------------------------------------------------------------

fn backdrop(p: &mut Painter<'_>, c: &mut WindowCanvas, t: f32, bright: bool) -> Result<()> {
    // A slowly scrolling checkerboard, like an 8-bit title screen.
    let tile = 64.0;
    let shift = (t * 10.0) % (tile * 2.0);
    let light = CHECKER;
    let mut squares = Vec::with_capacity(200);
    for row in -2..(H / tile) as i32 + 3 {
        for column in -2..(W / tile) as i32 + 3 {
            if (row + column).rem_euclid(2) == 0 {
                squares.push((rect(column as f32 * tile + shift, row as f32 * tile + shift, tile, tile), light));
            }
        }
    }
    p.batch(c, &squares, BlendMode::None)?;
    // Twinkling plus-shaped stars.
    let mut stars = Vec::with_capacity(200);
    for i in 0..44u32 {
        let (x, y) = ((hash(i * 3) * W).floor(), (hash(i * 3 + 1) * H).floor());
        let twinkle = 0.5 + 0.5 * wave(t + hash(i * 3 + 2) * 7.0, 0.25 + hash(i) * 0.5);
        let color = alpha([WHITE, YELLOW, HOT, CYAN][i as usize % 4], (50.0 + twinkle * 200.0) as u8);
        stars.push((rect(x - 2.0, y - 2.0, 4.0, 4.0), color));
        if twinkle > 0.45 {
            let arm = if twinkle > 0.85 { 8.0 } else { 4.0 };
            stars.push((rect(x - 2.0 - arm, y - 1.0, arm, 2.0), color));
            stars.push((rect(x + 2.0, y - 1.0, arm, 2.0), color));
            stars.push((rect(x - 1.0, y - 2.0 - arm, 2.0, arm), color));
            stars.push((rect(x - 1.0, y + 2.0, 2.0, arm), color));
        }
    }
    p.batch(c, &stars, BlendMode::Blend)?;
    // Treats floating up.
    let count = 14;
    for i in 0..count {
        let speed = 12.0 + hash(i * 5 + 1) * 14.0;
        let span = H + 200.0;
        let y = H + 100.0 - ((t * speed + hash(i * 5 + 2) * span) % span);
        let x = (i as f32 + 0.5) / count as f32 * W + wave(t + i as f32 * 1.3, 0.12 + hash(i * 5 + 3) * 0.1) * 28.0;
        let sprite = Sprite::TREATS[i as usize % Sprite::TREATS.len()];
        let size = if bright || i % 3 == 0 { 64.0 } else { 32.0 };
        p.sprite(c, sprite, x, y, size, 255)?;
    }
    Ok(())
}

fn panel(p: &mut Painter<'_>, c: &mut WindowCanvas, area: FRect, edge: Color) -> Result<()> {
    p.card(c, area, CARD, edge)
}

/// Pixel lettering with a chunky dark outline and a drop shadow.
fn outlined(p: &mut Painter<'_>, c: &mut WindowCanvas, text: &str, x: f32, y: f32, size: f32, fill: Fill<'_>) -> Result<()> {
    let o = (size / 16.0).round().max(1.0);
    p.text(c, text, x + o * 2.0, y + o * 3.0, size, Fill::Solid(alpha(SHADOW, 200)), Align::Center)?;
    for (dx, dy) in [(-o, 0.0), (o, 0.0), (0.0, -o), (0.0, o), (-o, -o), (o, -o), (-o, o), (o, o)] {
        p.text(c, text, x + dx, y + dy, size, Fill::Solid(CRUST), Align::Center)?;
    }
    p.text(c, text, x, y, size, fill, Align::Center)?;
    Ok(())
}

/// The title: a pizza slice, INSERT over PIZZA. `size` is the big letters'
/// size; returns the area used.
fn logo(p: &mut Painter<'_>, c: &mut WindowCanvas, cx: f32, top: f32, size: f32, t: f32) -> Result<FRect> {
    let small = (size / 2.0).max(8.0);
    let slice = size * 2.0;
    let word = p.measure("PIZZA", size);
    let gap = size * 0.3;
    let width = slice + gap + word;
    let left = cx - width / 2.0;
    let text_x = left + slice + gap + word / 2.0;
    let height = small + size * 0.3 + size;
    let wobble = wave(t, 0.5) * size * 0.06;
    p.sprite(c, Sprite::Pizza, left + slice / 2.0, top + height / 2.0 + wobble, slice, 255)?;
    outlined(p, c, "INSERT", text_x, top, small, Fill::Stops(CANDY))?;
    outlined(p, c, "PIZZA", text_x, top + small + size * 0.3, size, Fill::Stops(CHEESE))?;
    Ok(rect(left, top, width, height))
}

// Header -----------------------------------------------------------------------

fn header(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>) -> Result<()> {
    let t = ui.time;
    logo(p, c, 190.0, 14.0, 32.0, t)?;
    // Lists as arcade buttons.
    let games = &app.library.games;
    let mut x = 392.0;
    for (index, shelf) in Shelf::ALL.iter().enumerate() {
        let count = match shelf {
            Shelf::All => games.len(),
            Shelf::Favorites => games.iter().filter(|game| ui.saved.favorites.contains(&game.name)).count(),
            Shelf::Recent => ui.saved.recent.iter().filter(|name| games.iter().any(|game| &game.name == *name)).count(),
            Shelf::Versus => games.iter().filter(|game| game.players >= 2).count(),
            Shelf::Vertical => games.iter().filter(|game| game.vertical()).count(),
        };
        let label = shelf.label();
        let width = p.measure(label, 12.0) + p.measure(&count.to_string(), 8.0) + 40.0;
        let area = rect(x, 22.0, width, 40.0);
        let active = *shelf == ui.shelf && ui.mode != Mode::Search;
        let hovered = ui.hover == Some(Hit::Shelf(index));
        if active {
            p.card(c, area, PINK, WHITE)?;
        } else {
            p.card(c, area, CARD, if hovered { CYAN } else { PLUM })?;
        }
        let text_color = if active { WHITE } else if hovered { CYAN } else { LILAC };
        if *shelf == Shelf::Favorites {
            p.icon(c, Icon::Heart, x + 10.0, 34.0, 14.0, 255)?;
        }
        let label_x = x + if *shelf == Shelf::Favorites { 30.0 } else { 14.0 };
        let used = p.label(c, label, label_x, 36.0, 12.0, Fill::Solid(text_color), Align::Left)?;
        p.text(c, &count.to_string(), label_x + used + 8.0, 39.0, 8.0, Fill::Solid(if active { YELLOW } else { MUTED }), Align::Left)?;
        p.hit(area, Hit::Shelf(index));
        x += width + 10.0;
    }
    // Status line: credits, mode, scanning.
    let status = if app.library.scanning() {
        let dots = ".".repeat(((t * 3.0) as usize) % 4);
        format!("{}{dots}  {}", tr(ui.lang, "CHECKING YOUR ROMS"), trf(ui.lang, "{} READY", games.len()))
    } else if let Some(busy) = &ui.busy {
        busy.clone()
    } else {
        let credit = tr(ui.lang, if ui.quick.freeplay { "FREE PLAY" } else { "CREDIT 0" });
        let controls = tr(ui.lang, if ui.quick.arcade { "ARCADE PANEL" } else { "LAPTOP KEYS" });
        let pads = match ui.pads {
            0 => String::new(),
            1 => format!("  -  {}", tr(ui.lang, "1 PAD")),
            count => format!("  -  {}", trf(ui.lang, "{} PADS", count)),
        };
        format!("{credit}  -  {controls}{pads}")
    };
    window_buttons(p, c, ui)?;
    p.text(c, &status, 1256.0, 80.0, 8.0, Fill::Solid(if app.library.scanning() { YELLOW } else { MUTED }), Align::Right)?;
    // Search bar.
    search_bar(p, c, ui)?;
    Ok(())
}

/// When the mouse moves: a FULLSCREEN button in a window (it goes to the TV
/// when one is plugged in), and in fullscreen, where there are no system
/// buttons, WINDOW and X.
fn window_buttons(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    if ui.time - ui.mouse_at > 3.0 {
        return Ok(());
    }
    let fullscreen = [(Hit::ToggleWindow, "FULLSCREEN", 1104.0, 152.0)];
    let windowed = [(Hit::ToggleWindow, "WINDOW", 1112.0, 96.0), (Hit::Quit, "X", 1214.0, 42.0)];
    let buttons: &[(Hit, &str, f32, f32)] = if ui.windowed { &fullscreen } else { &windowed };
    for &(hit, label, x, width) in buttons {
        let area = rect(x, 22.0, width, 40.0);
        let hovered = ui.hover == Some(hit);
        p.card(c, area, CARD, if hovered { YELLOW } else { CYAN })?;
        p.text(c, label, x + width / 2.0, 36.0, 12.0, Fill::Solid(if hovered { YELLOW } else { WHITE }), Align::Center)?;
        p.hit(area, hit);
    }
    Ok(())
}


fn search_bar(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let area = rect(LIST_X, 136.0, LIST_W, 44.0);
    let t = ui.time;
    let active = ui.searching();
    let hovered = ui.hover == Some(Hit::Search);
    p.card(c, area, CARD, if active { YELLOW } else if hovered { CYAN } else { PLUM })?;
    p.hit(area, Hit::Search);
    if active {
        let used = p.label(c, "FIND", area.x + 14.0, area.y + 15.0, 16.0, Fill::Stops(SUNSET), Align::Left)?;
        // Initials-entry slots.
        let mut x = area.x + 14.0 + used.max(70.0) + 16.0;
        for letter in ui.query.chars() {
            p.label(c, &letter.to_string(), x, area.y + 13.0, 16.0, Fill::Stops(ICE), Align::Left)?;
            p.fill(c, rect(x, area.y + 33.0, 16.0, 2.0), CYAN)?;
            x += 24.0;
        }
        if ui.query.len() < search::MAX_LENGTH {
            let wheel = ui.wheel_char();
            let pulse = (t * 3.0).fract() < 0.55;
            p.label(c, &wheel.to_string(), x, area.y + 13.0, 16.0, Fill::Solid(if pulse { YELLOW } else { ORANGE }), Align::Left)?;
            p.fill(c, rect(x, area.y + 33.0, 16.0, 2.0), if pulse { YELLOW } else { PINK })?;
            p.triangle(c, [(x + 4.0, area.y + 9.0), (x + 12.0, area.y + 9.0), (x + 8.0, area.y + 4.0)], YELLOW)?;
            p.triangle(c, [(x + 4.0, area.y + 37.0), (x + 12.0, area.y + 37.0), (x + 8.0, area.y + 42.0)], YELLOW)?;
        }
        let found = trf(ui.lang, "{} FOUND", ui.rows.len());
        p.text(c, &found, area.x + area.w - 14.0, area.y + 18.0, 8.0, Fill::Solid(MINT), Align::Right)?;
    } else {
        let used = p.text(c, "SEARCH", area.x + 16.0, area.y + 16.0, 12.0, Fill::Solid(if hovered { CYAN } else { LILAC }), Align::Left)?;
        let mut hint_x = area.x + 16.0 + used.max(80.0) + 16.0;
        let hint = if ui.pad.is_none() && ui.quick.arcade {
            // Cabinet buttons carry no names: point at the one to press.
            p.panel_buttons(c, hint_x, area.y + 14.0, 3, YELLOW, alpha(MUTED, 110))?;
            hint_x += PANEL.0 + 10.0;
            tr(ui.lang, "THIS BUTTON - OR TYPE LIKE A HIGH SCORE!")
        } else {
            let glass = ui.pad.as_ref().map_or("S", |pad| pad.find);
            trf(ui.lang, "PRESS {} - OR TYPE LIKE A HIGH SCORE!", glass)
        };
        p.text(c, &p.fit(&hint, 8.0, area.x + area.w - 12.0 - hint_x), hint_x, area.y + 18.0, 8.0, Fill::Solid(MUTED), Align::Left)?;
    }
    Ok(())
}

// Game list --------------------------------------------------------------------

fn list(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>) -> Result<()> {
    let games = &app.library.games;
    let area = rect(LIST_X, LIST_TOP - 6.0, LIST_W, ROWS as f32 * ROW_H + 12.0);
    panel(p, c, area, PINK)?;
    let t = ui.time;
    if ui.rows.is_empty() {
        let (title, line) = if app.library.scanning() {
            ("CHECKING...", "YOUR GAMES ARE ON THEIR WAY")
        } else if ui.searching() {
            ("NO MATCH", "TRY FEWER LETTERS")
        } else if ui.shelf == Shelf::Favorites {
            ("NO FAVES YET", "PRESS FAVE ON A GAME YOU LOVE")
        } else if ui.shelf == Shelf::Recent {
            ("NOTHING YET", "PLAY A GAME, IT WILL SHOW HERE")
        } else {
            ("NO GAMES", "GET FREE GAMES OR ADD ROMS")
        };
        p.label(c, title, area.x + area.w / 2.0, area.y + 170.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
        p.text(c, line, area.x + area.w / 2.0, area.y + 214.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
        return Ok(());
    }
    let first = ui.scroll.floor().max(0.0) as usize;
    let last = (first + ROWS + 1).min(ui.rows.len());
    // Moving highlight bar.
    let cursor_y = LIST_TOP + (ui.cursor - ui.scroll) * ROW_H;
    if cursor_y > LIST_TOP - ROW_H && cursor_y < LIST_TOP + ROWS as f32 * ROW_H {
        let bar = rect(area.x + 8.0, cursor_y.max(area.y + 5.0), area.w - 18.0, ROW_H - 4.0);
        // A candy bar: flat pink, a lighter top edge, a darker bottom edge.
        p.batch(
            c,
            &[
                (rect(bar.x + 3.0, bar.y + 3.0, bar.w - 6.0, bar.h - 6.0), HOT),
                (rect(bar.x + 3.0, bar.y + 3.0, bar.w - 6.0, 3.0), Color::RGB(255, 214, 234)),
                (rect(bar.x + 3.0, bar.y + bar.h - 6.0, bar.w - 6.0, 3.0), PINK),
            ],
            BlendMode::Blend,
        )?;
        p.neon(c, bar, WHITE, 0.0)?;
        // A treat hops on the selected row, a different one per game.
        let treat = Sprite::TREATS[ui.index % Sprite::TREATS.len()];
        let hop = wave(t, 1.6).abs() * 5.0;
        p.sprite(c, treat, bar.x + 22.0, bar.y + bar.h / 2.0 - hop, 32.0, 255)?;
    }
    let row_colors = [CYAN, YELLOW, HOT, MINT, ORANGE, LILAC];
    for row in first..last {
        let y = row_y(ui, row);
        if y < area.y - 2.0 || y > area.y + area.h - ROW_H + 6.0 {
            continue;
        }
        let Some(game) = games.get(ui.rows[row]) else { continue };
        let selected = row == ui.index;
        let hovered = ui.hover == Some(Hit::Row(row));
        let rank = format!("{:>3}", row + 1);
        let text_y = y + 14.0;
        let base = row_colors[row % row_colors.len()];
        // A game this MAME cannot play: greyed, with a TO FIX tag.
        let broken = !game.playable();
        let base = if broken { alpha(MUTED, 150) } else { base };
        let (rank_color, title_color) = if selected {
            (INK, Fill::Solid(if broken { alpha(INK, 150) } else { INK }))
        } else if hovered {
            (WHITE, Fill::Solid(WHITE))
        } else {
            (alpha(base, 190), Fill::Solid(base))
        };
        if hovered && !selected {
            p.fill(c, rect(area.x + 6.0, y + 1.0, area.w - 12.0, ROW_H - 3.0), Color::RGBA(255, 255, 255, 18))?;
        }
        if !selected {
            p.text(c, &rank, area.x + 26.0, text_y + 2.0, 8.0, Fill::Solid(rank_color), Align::Left)?;
        }
        let favorite = ui.saved.favorites.contains(&game.name);
        let tag = tr(ui.lang, "TO FIX");
        let tag_width = if broken { p.measure(&tag, 8.0) + 24.0 } else { 0.0 };
        let title_width = area.w - 176.0 - tag_width;
        let title = p.fit(&game.short_title().to_uppercase(), 12.0, title_width);
        if broken {
            let chip = rect(area.x + area.w - 96.0 - tag_width, text_y - 6.0, tag_width - 8.0, 22.0);
            p.fill(c, chip, alpha(ORANGE, if selected { 200 } else { 40 }))?;
            p.neon(c, chip, if selected { INK } else { ORANGE }, 0.0)?;
            p.text(c, &tag, chip.x + 8.0, text_y + 1.0, 8.0, Fill::Solid(if selected { INK } else { ORANGE }), Align::Left)?;
        }
        if selected {
            p.text(c, &title, area.x + 64.0, text_y, 12.0, title_color, Align::Left)?;
        } else {
            p.label(c, &title, area.x + 64.0, text_y, 12.0, title_color, Align::Left)?;
        }
        p.text(c, &game.year, area.x + area.w - 54.0, text_y + 2.0, 8.0, Fill::Solid(if selected { INK } else { MUTED }), Align::Left)?;
        if favorite {
            let pop = if selected { 1.0 + wave(t, 1.5).abs() * 0.2 } else { 1.0 };
            p.icon(c, Icon::Heart, area.x + area.w - 82.0, text_y - 1.0, 16.0 * pop, 255)?;
        }
        p.hit(rect(area.x, y, area.w - 20.0, ROW_H), Hit::Row(row));
    }
    // Scroll bar.
    if ui.rows.len() > ROWS {
        let track = rect(area.x + area.w - 12.0, area.y + 10.0, 4.0, area.h - 20.0);
        p.fill(c, track, Color::RGBA(255, 255, 255, 30))?;
        let share = ROWS as f32 / ui.rows.len() as f32;
        let position = ui.scroll / (ui.rows.len() - ROWS) as f32;
        let thumb_h = (track.h * share).max(18.0);
        p.fill(c, rect(track.x, track.y + (track.h - thumb_h) * position, 4.0, thumb_h), HOT)?;
        p.hit(rect(area.x + area.w - 22.0, area.y, 22.0, area.h / 2.0), Hit::ScrollUp);
        p.hit(rect(area.x + area.w - 22.0, area.y + area.h / 2.0, 22.0, area.h / 2.0), Hit::ScrollDown);
    }
    // Cover rows sliding out of the panel.
    p.fill(c, rect(area.x - 4.0, area.y - 46.0, area.w + 8.0, 0.0), INK)?;
    Ok(())
}

// Monitor ------------------------------------------------------------------------

fn monitor(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>, pending: bool) -> Result<()> {
    let t = ui.time;
    let bezel = MONITOR;
    // A little TV: antennae with a star and a heart, feet, a lilac body.
    let middle = bezel.x + bezel.w / 2.0;
    let sway = wave(t, 0.3) * 3.0;
    p.lines(
        c,
        &[
            ((middle - 10.0, bezel.y + 2.0), (middle - 70.0 + sway, bezel.y - 30.0), 4.0, LILAC),
            ((middle + 10.0, bezel.y + 2.0), (middle + 62.0 - sway, bezel.y - 26.0), 4.0, LILAC),
        ],
    )?;
    p.sprite(c, Sprite::Star, middle - 70.0 + sway, bezel.y - 32.0, 32.0, 255)?;
    p.sprite(c, Sprite::Heart, middle + 62.0 - sway, bezel.y - 28.0, 32.0, 255)?;
    for foot in [bezel.x + 60.0, bezel.x + bezel.w - 100.0] {
        p.card(c, rect(foot, bezel.y + bezel.h - 6.0, 40.0, 14.0), PLUM, LILAC)?;
    }
    p.card(c, bezel, BEZEL, LILAC)?;
    let screen = rect(bezel.x + 18.0, bezel.y + 16.0, bezel.w - 36.0, bezel.h - 32.0);
    p.fill(c, screen, BLACK)?;
    let selected = ui.selected(&app.library.games).cloned();
    match &selected {
        Some(game) => {
            let state = p.art_state(&game.name);
            if state == ArtState::Ready {
                // Ambient glow from the picture itself, then the picture.
                p.art(c, &game.name, screen, 2.4, (0.0, 0.0), 70)?;
                p.fill(c, screen, alpha(DEEP, 120))?;
                p.art(c, &game.name, screen, 1.0, (0.0, 0.0), 255)?;
            } else {
                p.noise(c, screen, t, alpha(STATIC, 120))?;
                let message = if !game.playable() {
                    "TO FIX"
                } else if state == ArtState::Loading || state == ArtState::Unknown {
                    "TUNING..."
                } else if pending {
                    "TAKING A PICTURE..."
                } else {
                    "NO SIGNAL"
                };
                p.fill(c, rect(screen.x, screen.y + screen.h / 2.0 - 34.0, screen.w, 68.0), alpha(DEEP, 200))?;
                p.label(c, &game.short_title().to_uppercase().chars().take(24).collect::<String>(), screen.x + screen.w / 2.0, screen.y + screen.h / 2.0 - 20.0, 16.0, Fill::Stops(CHROME), Align::Center)?;
                if (t * 1.4).fract() < 0.7 {
                    p.text(c, message, screen.x + screen.w / 2.0, screen.y + screen.h / 2.0 + 10.0, 8.0, Fill::Solid(YELLOW), Align::Center)?;
                }
            }
            p.hit(screen, Hit::Play);
        }
        None => empty_screen(p, c, ui, app, screen)?,
    }
    // Glass: shine and a slow rolling bar.
    p.shine(c, rect(screen.x, screen.y, screen.w * 0.6, screen.h * 0.7))?;
    let roll = screen.y + ((t * 0.12).fract()) * screen.h;
    p.fill(c, rect(screen.x, roll, screen.w, 10.0), Color::RGBA(255, 255, 255, 10))?;
    // Power LED and brand.
    let led = if (t * 0.8).fract() < 0.9 { MINT } else { alpha(MINT, 80) };
    p.fill(c, rect(bezel.x + bezel.w - 34.0, bezel.y + bezel.h - 11.0, 8.0, 4.0), led)?;
    p.text(c, "PIZZA-VISION", bezel.x + 20.0, bezel.y + bezel.h - 12.0, 8.0, Fill::Solid(alpha(WHITE, 200)), Align::Left)?;
    p.neon(c, screen, SHADOW, 0.0)?;
    Ok(())
}

fn empty_screen(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>, screen: FRect) -> Result<()> {
    let t = ui.time;
    p.noise(c, screen, t, alpha(STATIC, 70))?;
    let cx = screen.x + screen.w / 2.0;
    if app.library.scanning() {
        p.label(c, "LOADING GAMES", cx, screen.y + 140.0, 16.0, Fill::Stops(CHROME), Align::Center)?;
        return Ok(());
    }
    if !app.library.games.is_empty() {
        p.label(c, "NOTHING HERE", cx, screen.y + 150.0, 16.0, Fill::Stops(CHROME), Align::Center)?;
        return Ok(());
    }
    p.label(c, "INSERT GAMES!", cx, screen.y + 60.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    let buttons = [
        (Hit::FreeGames, "GET 10 FREE GAMES", "F6", screen.y + 120.0),
        (Hit::AddGames, "ADD MY ROM FILES", "F2", screen.y + 190.0),
    ];
    for (hit, label, key, y) in buttons {
        let area = rect(cx - 200.0, y, 400.0, 52.0);
        let hovered = ui.hover == Some(hit);
        p.card(c, area, if hovered { YELLOW } else { PINK }, WHITE)?;
        p.label(c, label, cx, y + 16.0, 12.0, Fill::Solid(if hovered { INK } else { WHITE }), Align::Center)?;
        p.text(c, key, area.x + area.w - 10.0, y + 36.0, 8.0, Fill::Solid(INK), Align::Right)?;
        p.hit(area, hit);
    }
    p.text(c, "OR DROP .ZIP FILES ON THIS WINDOW", cx, screen.y + 276.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    let _ = ui;
    Ok(())
}

// Marquee plate under the monitor ------------------------------------------------

fn plate(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>) -> Result<()> {
    let area = PLATE;
    panel(p, c, area, HOT)?;
    let Some(game) = ui.selected(&app.library.games).cloned() else {
        p.label(c, "WELCOME TO INSERT PIZZA", area.x + area.w / 2.0, area.y + 40.0, 16.0, Fill::Stops(CHROME), Align::Center)?;
        return Ok(());
    };
    let t = ui.time;
    let title = game.short_title().to_uppercase();
    let size = if p.measure(&title, 24.0) <= area.w - 150.0 { 24.0 } else { 16.0 };
    let title = p.fit(&title, size, area.w - 150.0);
    p.label(c, &title, area.x + 20.0, area.y + 16.0, size, Fill::Stops(CHROME), Align::Left)?;
    let mut meta = vec![game.year.clone(), game.maker.to_uppercase()];
    let variant = game.variant().trim_matches(|c| c == '(' || c == ')').to_uppercase();
    if !variant.is_empty() {
        meta.push(variant);
    }
    // The best score saved for this game, gold, at the end of the line.
    let mut room = area.w - 150.0;
    if let Some(best) = ui.records.get(&game.name) {
        let record = match &best.name {
            Some(name) => format!("{}  -  {}", trf(ui.lang, "RECORD {}", &best.score), name.to_uppercase()),
            None => trf(ui.lang, "RECORD {}", &best.score),
        };
        let right = area.x + area.w - 140.0;
        p.text(c, &record, right, area.y + 52.0, 8.0, Fill::Solid(YELLOW), Align::Right)?;
        room -= p.measure(&record, 8.0) + 24.0;
    }
    if let Some(problem) = &game.problem {
        // Why it does not play, where the details usually are.
        let version = app.mame.map_or("", |mame| mame.version());
        let reason = p.fit(&tr(ui.lang, &problem.describe(version)), 8.0, area.w - 150.0);
        p.text(c, &reason, area.x + 20.0, area.y + 52.0, 8.0, Fill::Solid(ORANGE), Align::Left)?;
        let label = tr(ui.lang, "TO FIX");
        let width = p.measure(&label, 8.0) + 16.0;
        let chip = rect(area.x + 20.0, area.y + 70.0, width, 23.0);
        p.fill(c, chip, alpha(ORANGE, 40))?;
        p.neon(c, chip, ORANGE, 0.0)?;
        p.text(c, &label, chip.x + 8.0, area.y + 78.0, 8.0, Fill::Solid(ORANGE), Align::Left)?;
        let help = p.fit(&tr(ui.lang, problem.hint()), 8.0, area.w - 190.0 - width);
        p.text(c, &help, chip.x + width + 12.0, area.y + 78.0, 8.0, Fill::Solid(MUTED), Align::Left)?;
        // START, greyed: a press says the reason.
        let button = rect(area.x + area.w - 122.0, area.y + 18.0, 104.0, 72.0);
        p.card(c, button, PLUM, if ui.hover == Some(Hit::Play) { YELLOW } else { MUTED })?;
        p.label(c, "START", button.x + button.w / 2.0, button.y + 18.0, 16.0, Fill::Solid(MUTED), Align::Center)?;
        p.hit(button, Hit::Play);
        return Ok(());
    }
    let meta = p.fit(&meta.join("  -  "), 8.0, room);
    p.text(c, &meta, area.x + 20.0, area.y + 52.0, 8.0, Fill::Solid(LILAC), Align::Left)?;
    // Chips.
    let mut x = area.x + 20.0;
    let mut chips = Vec::new();
    if let Some(on) = ui.modded.get(&game.name) {
        // Not the original game when the owner's mods are on. On a laptop,
        // M opens them; a click on the chip too.
        let label = tr(ui.lang, if *on { "MODDED" } else { "MODS OFF" });
        let label = if ui.pad.is_none() && !ui.quick.arcade { format!("{label} (M)") } else { label };
        chips.push((label, if *on { PINK } else { MUTED }));
    }
    let mods_chip = !chips.is_empty();
    chips.push((format!("{}P", game.players.max(1)), CYAN));
    if game.buttons > 0 {
        chips.push((trf(ui.lang, "{} BTN", game.buttons), YELLOW));
    }
    if !game.controls.is_empty() {
        chips.push((game.controls.to_uppercase(), MINT));
    }
    if game.vertical() {
        chips.push(("VERTICAL".into(), ORANGE));
    }
    if !game.parent.is_empty() {
        chips.push(("VERSION".into(), LILAC));
    }
    for (index, (label, color)) in chips.into_iter().enumerate() {
        let width = p.measure(&label, 8.0) + 16.0;
        if x + width > area.x + area.w - 140.0 {
            break;
        }
        // Tall enough for accents (MODIFIÉ).
        let chip = rect(x, area.y + 70.0, width, 23.0);
        let clickable = mods_chip && index == 0;
        let hovered = clickable && ui.hover == Some(Hit::Mods);
        p.fill(c, chip, alpha(color, if hovered { 90 } else { 40 }))?;
        p.neon(c, chip, color, 0.0)?;
        if clickable {
            p.hit(chip, Hit::Mods);
        }
        p.text(c, &label, x + 8.0, area.y + 78.0, 8.0, Fill::Solid(color), Align::Left)?;
        x += width + 8.0;
    }
    // Big PLAY button, blinking like an arcade START.
    let button = rect(area.x + area.w - 122.0, area.y + 18.0, 104.0, 72.0);
    let hovered = ui.hover == Some(Hit::Play);
    let pulse = 0.5 + 0.5 * wave(t, 1.2);
    let lift = if pulse > 0.5 { 2.0 } else { 0.0 };
    let button = rect(button.x, button.y - lift, button.w, button.h);
    p.card(c, button, if hovered { YELLOW } else { PINK }, WHITE)?;
    let start = if (t * 1.6).fract() < 0.65 { "START" } else { "PLAY!" };
    let size = (16.0 * (button.w - 14.0) / p.measure(start, 16.0)).min(16.0);
    p.label(c, start, button.x + button.w / 2.0, button.y + 26.0 - size / 2.0, size, Fill::Solid(WHITE), Align::Center)?;
    match &ui.pad {
        Some(pad) => {
            p.text(c, pad.play, button.x + button.w / 2.0, button.y + 48.0, 8.0, Fill::Solid(INK), Align::Center)?;
        }
        None if ui.quick.arcade => {
            p.panel_buttons(c, button.x + (button.w - PANEL.0) / 2.0, button.y + 44.0, 0, WHITE, alpha(INK, 110))?;
        }
        None => {
            p.text(c, "ENTER", button.x + button.w / 2.0, button.y + 48.0, 8.0, Fill::Solid(INK), Align::Center)?;
        }
    }
    p.hit(button, Hit::Play);
    // Favorite toggle.
    let favorite = ui.saved.favorites.contains(&game.name);
    let heart = rect(area.x + area.w - 160.0, area.y + 18.0, 30.0, 30.0);
    p.icon(c, Icon::Heart, heart.x + 4.0, heart.y + 6.0, 22.0, if favorite { 255 } else if ui.hover == Some(Hit::Favorite) { 200 } else { 70 })?;
    p.hit(heart, Hit::Favorite);
    Ok(())
}

// Footer: Peppi and the controls -----------------------------------------------------

fn footer(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let t = ui.time;
    let bar = rect(0.0, 636.0, W, 84.0);
    p.gradient(c, bar, &[(0.0, alpha(DEEP, 0)), (0.3, alpha(DEEP, 230)), (1.0, alpha(DEEP, 250))])?;
    // Peppi.
    let face = if t < ui.face_until {
        ui.face
    } else if (t * 0.37).fract() < 0.04 {
        1
    } else if t - ui.idle_since > 40.0 {
        4
    } else {
        0
    };
    let hop = if t < ui.face_until && ui.face == 2 { wave(t, 3.0).abs() * 10.0 } else { 0.0 };
    let bob = wave(t, 0.8) * 3.0;
    p.glow(c, 66.0, 708.0, 40.0, 8.0, Color::RGBA(0, 0, 0, 160))?;
    p.mascot(c, face, 66.0, 712.0 - hop + bob.min(0.0), 74.0, if hop > 8.0 { -0.06 } else { 0.0 })?;
    if face == 4 {
        let z = (t * 0.7).fract();
        p.text(c, "Z", 96.0 + z * 14.0, 650.0 - z * 18.0, 8.0 + z * 6.0, Fill::Solid(alpha(LILAC, (255.0 * (1.0 - z)) as u8)), Align::Left)?;
    }
    // Speech bubble: words appear letter by letter.
    let shown = ((t - ui.words_at) * 40.0).max(0.0) as usize;
    let sentence = tr(ui.lang, &ui.words);
    let words: String = sentence.chars().take(shown).collect();
    let bubble = rect(116.0, 652.0, 456.0, 44.0);
    p.triangle(c, [(118.0, 666.0), (102.0, 678.0), (118.0, 682.0)], WHITE)?;
    p.card(c, bubble, WHITE, LILAC)?;
    // Longer sentences (French, Spanish) get a smaller size, chosen for the
    // whole sentence so it does not change while typing.
    let size = [12.0, 10.0, 8.0].into_iter().find(|size| p.measure(&sentence, *size) <= bubble.w - 24.0).unwrap_or(8.0);
    let words = p.fit(&words, size, bubble.w - 24.0);
    p.text(c, &words, bubble.x + 12.0, bubble.y + 22.0 - size / 2.0, size, Fill::Solid(Color::RGB(60, 16, 70)), Align::Left)?;
    // Controls, named after what was used last: the gamepad's own button
    // names, a pictogram for an arcade panel, or the letters on a laptop.
    let hints: [(Cap, &str, Hit, Color); 5] = if let Some(pad) = &ui.pad {
        [
            (Cap::Key(pad.play), "PLAY", Hit::Play, PINK),
            (Cap::Key(pad.fave), "FAVE", Hit::Favorite, CYAN),
            (Cap::Key(pad.find), "FIND", Hit::Search, YELLOW),
            (Cap::Key("SELECT"), "LUCKY", Hit::Random, MINT),
            (Cap::Key("HOME"), "OPTIONS", Hit::Options, LILAC),
        ]
    } else if ui.quick.arcade {
        [
            (Cap::Panel(0), "PLAY", Hit::Play, PINK),
            (Cap::Panel(1), "FAVE", Hit::Favorite, CYAN),
            (Cap::Panel(3), "FIND", Hit::Search, YELLOW),
            (Cap::Key("COIN"), "LUCKY", Hit::Random, MINT),
            (Cap::Key("2P START"), "OPTIONS", Hit::Options, LILAC),
        ]
    } else {
        [
            (Cap::Key("ENTER"), "PLAY", Hit::Play, PINK),
            (Cap::Key("F"), "FAVE", Hit::Favorite, CYAN),
            (Cap::Key("S"), "FIND", Hit::Search, YELLOW),
            (Cap::Key("R"), "LUCKY", Hit::Random, MINT),
            (Cap::Key("O"), "OPTIONS", Hit::Options, LILAC),
        ]
    };
    let cap_width = |p: &Painter<'_>, cap: &Cap| match cap {
        Cap::Key(key) => p.measure(key, 8.0) + 14.0,
        Cap::Panel(_) => PANEL.0 + 12.0,
    };
    let left = 598.0;
    let used: f32 = hints.iter().map(|(cap, action, ..)| cap_width(p, cap) + 8.0 + p.measure(action, 8.0)).sum();
    // Long names (CROSS, TRIANGLE, French words) tighten the gaps.
    let gap = ((W - 12.0 - left - used) / 4.0).clamp(8.0, 18.0);
    let mut x = left;
    for (cap, action, hit, color) in hints {
        let key_w = cap_width(p, &cap);
        let action_w = p.measure(action, 8.0);
        let area = rect(x - 4.0, 652.0, key_w + action_w + 16.0, 44.0);
        let hovered = ui.hover == Some(hit);
        if hovered {
            p.fill(c, area, Color::RGBA(255, 255, 255, 20))?;
        }
        let face = rect(x, 664.0, key_w, 22.0);
        p.fill(c, face, alpha(color, if hovered { 255 } else { 220 }))?;
        p.fill(c, rect(face.x, face.y + face.h - 3.0, face.w, 3.0), Color::RGBA(0, 0, 0, 90))?;
        match cap {
            Cap::Key(key) => {
                p.text(c, key, face.x + 7.0, face.y + 7.0, 8.0, Fill::Solid(INK), Align::Left)?;
            }
            Cap::Panel(lit) => {
                p.panel_buttons(c, face.x + 6.0, face.y + 2.0, lit, INK, alpha(INK, 70))?;
            }
        }
        p.text(c, action, face.x + key_w + 8.0, face.y + 7.0, 8.0, Fill::Solid(if hovered { WHITE } else { LILAC }), Align::Left)?;
        p.hit(area, hit);
        x += key_w + 8.0 + action_w + gap;
    }
    Ok(())
}

/// What a footer keycap shows: a key name, or a panel with one button lit.
enum Cap {
    Key(&'static str),
    Panel(usize),
}

fn letter_flash(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let Some((letter, at)) = ui.letter else { return Ok(()) };
    let age = ui.time - at;
    if age > 0.7 {
        ui.letter = None;
        return Ok(());
    }
    let fade = (1.0 - age / 0.7).clamp(0.0, 1.0);
    let size = 96.0 + age * 40.0;
    let cx = LIST_X + LIST_W / 2.0;
    p.text(c, &letter.to_string(), cx + 4.0, 390.0 - size / 2.0 + 4.0, size, Fill::Solid(alpha(INK, (fade * 220.0) as u8)), Align::Center)?;
    p.text(c, &letter.to_string(), cx, 390.0 - size / 2.0, size, Fill::Solid(alpha(YELLOW, (fade * 255.0) as u8)), Align::Center)?;
    Ok(())
}

// Overlays -----------------------------------------------------------------------

fn options(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    p.fill(c, rect(0.0, 0.0, W, H), alpha(DEEP, 200))?;
    let area = rect(300.0, 56.0, 680.0, 608.0);
    panel(p, c, area, CYAN)?;
    let close = rect(area.x + area.w - 44.0, area.y + 12.0, 32.0, 32.0);
    p.text(c, "X", close.x + 10.0, close.y + 10.0, 12.0, Fill::Solid(if ui.hover == Some(Hit::Close) { YELLOW } else { LILAC }), Align::Left)?;
    p.hit(close, Hit::Close);
    if ui.assistant.open {
        return assistant(p, c, ui, area);
    }
    if ui.game_mods.is_some() {
        return game_mods(p, c, ui, area);
    }
    if ui.my_data.is_some() {
        return my_data(p, c, ui, area);
    }
    p.label(c, "OPTIONS", area.x + area.w / 2.0, area.y + 22.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    let items = ui.options();
    let top = area.y + 66.0;
    let line = 27.0;
    for (index, item) in items.iter().enumerate() {
        let y = top + index as f32 * line;
        let selected = index == ui.option;
        let hovered = ui.hover == Some(Hit::OptionItem(index));
        let row = rect(area.x + 16.0, y - 7.0, area.w - 32.0, line - 3.0);
        if selected {
            p.fill(c, row, PINK)?;
        } else if hovered {
            p.fill(c, row, Color::RGBA(255, 255, 255, 20))?;
        }
        let action = item.value == ">";
        let color = if selected { WHITE } else if action { YELLOW } else { LILAC };
        p.text(c, item.label, row.x + 18.0, y + 2.0, 12.0, Fill::Solid(color), Align::Left)?;
        if !action {
            let value_x = row.x + row.w - 20.0;
            p.text(c, &item.value, value_x - 22.0, y + 2.0, 12.0, Fill::Solid(if selected { YELLOW } else { CYAN }), Align::Right)?;
            if selected {
                p.text(c, "<", value_x - 30.0 - p.measure(&item.value, 12.0) - 8.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
                p.text(c, ">", value_x - 8.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
            }
            p.hit(rect(row.x + row.w - 300.0, row.y, 140.0, row.h), Hit::OptionStep(index, -1));
            p.hit(rect(row.x + row.w - 160.0, row.y, 160.0, row.h), Hit::OptionStep(index, 1));
            p.hit(rect(row.x, row.y, row.w - 300.0, row.h), Hit::OptionItem(index));
        } else {
            p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { YELLOW }), Align::Right)?;
            p.hit(row, Hit::OptionItem(index));
        }
    }
    if let Some(item) = items.get(ui.option) {
        p.text(c, &p.fit(&item.hint.to_uppercase(), 8.0, area.w - 40.0), area.x + area.w / 2.0, area.y + area.h - 34.0, 8.0, Fill::Solid(MINT), Align::Center)?;
    }
    // TV margin calibration: arrows in the corners of the visible picture.
    if items.get(ui.option).is_some_and(|item| item.label == "TV MARGINS") {
        let color = YELLOW;
        for (x, y, dx, dy) in [(0.0, 0.0, 1.0, 1.0), (W, 0.0, -1.0, 1.0), (0.0, H, 1.0, -1.0), (W, H, -1.0, -1.0)] {
            p.triangle(c, [(x, y), (x + dx * 40.0, y), (x, y + dy * 40.0)], color)?;
        }
        p.text(c, "ALL 4 YELLOW CORNERS VISIBLE? THEN IT'S PERFECT", W / 2.0, 30.0, 8.0, Fill::Solid(YELLOW), Align::Center)?;
    }
    // Clicks outside the panel close it.
    Ok(())
}

/// Options > THIS GAME'S MODS: the AI's changes to the selected game, each
/// switched on or off, or deleted with two presses.
fn game_mods(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, area: FRect) -> Result<()> {
    let Some(panel) = &ui.game_mods else { return Ok(()) };
    let cx = area.x + area.w / 2.0;
    let width = area.w - 68.0;
    p.label(c, "GAME MODS", cx, area.y + 22.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    p.text(c, &p.fit(&panel.title.to_uppercase(), 12.0, width), cx, area.y + 64.0, 12.0, Fill::Solid(YELLOW), Align::Center)?;
    for (index, line) in ["CHANGES YOUR AI MADE IN THIS GAME.", "THE GAME FILES ARE NEVER TOUCHED: OFF = THE ORIGINAL GAME."].into_iter().enumerate() {
        p.text(c, line, cx, area.y + 92.0 + index as f32 * 16.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    }
    let top = area.y + 140.0;
    let line = 30.0;
    let rows = panel.list.len() + 1;
    for index in 0..rows {
        let y = top + index as f32 * line;
        let selected = index == ui.option;
        let hovered = ui.hover == Some(Hit::OptionItem(index));
        let row = rect(area.x + 16.0, y - 7.0, area.w - 32.0, line - 4.0);
        if selected {
            p.fill(c, row, PINK)?;
        } else if hovered {
            p.fill(c, row, Color::RGBA(255, 255, 255, 20))?;
        }
        let Some(game_mod) = panel.list.get(index) else {
            p.text(c, "BACK", row.x + 18.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { LILAC }), Align::Left)?;
            p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { YELLOW }), Align::Right)?;
            p.hit(row, Hit::OptionItem(index));
            continue;
        };
        let name = p.fit(&game_mod.name.to_uppercase(), 12.0, row.w - 310.0);
        p.text(c, &name, row.x + 18.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { LILAC }), Align::Left)?;
        let value = if game_mod.enabled { "ON" } else { "OFF" };
        let value_x = row.x + row.w - 42.0;
        let value_color = if game_mod.enabled { MINT } else { ORANGE };
        p.text(c, value, value_x, y + 2.0, 12.0, Fill::Solid(if selected { YELLOW } else { value_color }), Align::Right)?;
        if selected {
            p.text(c, "<", value_x - p.measure(value, 12.0) - 10.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
            p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
        }
        p.hit(rect(row.x, row.y, row.w - 160.0, row.h), Hit::OptionItem(index));
        p.hit(rect(row.x + row.w - 160.0, row.y, 160.0, row.h), Hit::OptionStep(index, 1));
        // SHARE: the mod in a file to send to a friend.
        let share = tr(ui.lang, "SHARE");
        let share_w = p.measure(&share, 8.0) + 20.0;
        let button = rect(row.x + row.w - 168.0 - share_w, row.y + 3.0, share_w, row.h - 6.0);
        let over = ui.hover == Some(Hit::Share(index));
        p.card(c, button, CARD, if over { YELLOW } else if selected { WHITE } else { CYAN })?;
        p.text(c, &share, button.x + share_w / 2.0, y + 4.0, 8.0, Fill::Solid(if over { YELLOW } else { WHITE }), Align::Center)?;
        p.hit(button, Hit::Share(index));
    }
    let below = top + rows as f32 * line + 10.0;
    if let Some(game_mod) = panel.list.get(ui.option) {
        let about = if game_mod.description.is_empty() { game_mod.name.clone() } else { game_mod.description.clone() };
        p.text(c, &p.fit(&about.to_uppercase(), 8.0, width), cx, below, 8.0, Fill::Solid(WHITE), Align::Center)?;
    }
    p.text(c, "ASK YOUR AI FOR MORE: TEXTS, COLOURS, YOUR PHOTO, VOICES...", cx, area.y + area.h - 70.0, 8.0, Fill::Solid(MUTED), Align::Center)?;
    let (hint, color) = match panel.confirm {
        Some(index) => (
            crate::i18n::trf(ui.lang, "PRESS FAVORITE AGAIN TO DELETE {}", panel.list[index].name.to_uppercase()),
            ORANGE,
        ),
        None => (tr(ui.lang, "LEFT/RIGHT: ON OR OFF - TAB: SHARE - FAVORITE TWICE: DELETE"), MINT),
    };
    p.text(c, &p.fit(&hint, 8.0, area.w - 40.0), cx, area.y + area.h - 34.0, 8.0, Fill::Solid(color), Align::Center)?;
    Ok(())
}

/// Options > AI ASSISTANT: network access on or off, and its address.
fn assistant(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, area: FRect) -> Result<()> {
    let cx = area.x + area.w / 2.0;
    let left = area.x + 34.0;
    let width = area.w - 68.0;
    p.label(c, "AI ASSISTANT", cx, area.y + 22.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    let intro = ["YOUR AI CAN LOOK AFTER THIS ARCADE:", "GAMES, SETTINGS, CONTROLS, HI-SCORES, PROBLEMS...", "EVERY CHANGE CAN BE UNDONE."];
    for (index, line) in intro.into_iter().enumerate() {
        p.text(c, line, cx, area.y + 68.0 + index as f32 * 16.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    }
    let rows = ui.assistant_rows();
    let row_y = |index: usize| {
        if index == 0 { area.y + 136.0 } else { area.y + area.h - 76.0 - (rows.len() - 1 - index) as f32 * 27.0 }
    };
    for (index, name) in rows.iter().enumerate() {
        let y = row_y(index);
        let selected = index == ui.option;
        let hovered = ui.hover == Some(Hit::OptionItem(index));
        let row = rect(area.x + 16.0, y - 7.0, area.w - 32.0, 24.0);
        if selected {
            p.fill(c, row, PINK)?;
        } else if hovered {
            p.fill(c, row, Color::RGBA(255, 255, 255, 20))?;
        }
        p.text(c, name, row.x + 18.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { LILAC }), Align::Left)?;
        if index == 0 {
            let value = if ui.assistant.access.on { "ON" } else { "OFF" };
            let value_x = row.x + row.w - 42.0;
            p.text(c, value, value_x, y + 2.0, 12.0, Fill::Solid(if selected { YELLOW } else { CYAN }), Align::Right)?;
            if selected {
                p.text(c, "<", value_x - p.measure(value, 12.0) - 10.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
                p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(WHITE), Align::Right)?;
            }
        } else {
            p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { YELLOW }), Align::Right)?;
        }
        p.hit(row, Hit::OptionItem(index));
    }
    let mut y = area.y + 184.0;
    if !ui.assistant.access.on {
        for line in ["OFF: NOTHING ON THE NETWORK CAN REACH THIS ARCADE.", "TURN IT ON TO GET THE ADDRESS FOR YOUR AI."] {
            p.text(c, line, cx, y, 8.0, Fill::Solid(MUTED), Align::Center)?;
            y += 18.0;
        }
    } else if let Some(problem) = &ui.assistant.problem {
        p.text(c, "COULD NOT START:", cx, y, 8.0, Fill::Solid(ORANGE), Align::Center)?;
        p.text(c, &p.fit(problem, 8.0, width), cx, y + 18.0, 8.0, Fill::Solid(ORANGE), Align::Center)?;
    } else {
        let url = crate::remote::url(&ui.assistant.address, &ui.assistant.access.code);
        p.text(c, "ON YOUR COMPUTER, OPEN THIS ADDRESS IN A BROWSER:", left, y, 8.0, Fill::Solid(MINT), Align::Left)?;
        let card = rect(left, y + 16.0, width, 70.0);
        p.card(c, card, NIGHT, YELLOW)?;
        p.text(c, "ADDRESS OF THIS ARCADE:", card.x + 14.0, card.y + 14.0, 8.0, Fill::Solid(WHITE), Align::Left)?;
        let size = if p.measure(&url, 16.0) <= card.w - 28.0 { 16.0 } else { 12.0 };
        p.text(c, &url, card.x + 14.0, card.y + 34.0, size, Fill::Solid(YELLOW), Align::Left)?;
        y = card.y + card.h + 22.0;
        p.text(c, "IT SHOWS, STEP BY STEP, HOW TO CONNECT YOUR AI:", left, y, 8.0, Fill::Solid(MINT), Align::Left)?;
        p.text(c, "CLAUDE, CODEX, GEMINI, COPILOT, CURSOR, LM STUDIO...", left, y + 16.0, 8.0, Fill::Solid(WHITE), Align::Left)?;
        y += 50.0;
        for line in ["THIS COMPUTER OR ANOTHER ONE AT HOME: SAME ADDRESS.", "THE CODE AT THE END IS THE KEY: KEEP IT SECRET."] {
            p.text(c, line, left, y, 8.0, Fill::Solid(LILAC), Align::Left)?;
            y += 16.0;
        }
    }
    let hint = match rows.get(ui.option).copied() {
        Some("NETWORK ACCESS") => "Your AI, on this computer or another one at home",
        Some("NEW SECRET CODE") => "The old address stops working",
        _ => "",
    };
    p.text(c, &p.fit(&hint.to_uppercase(), 8.0, area.w - 40.0), cx, area.y + area.h - 34.0, 8.0, Fill::Solid(MINT), Align::Center)?;
    Ok(())
}

/// Bytes as the screen says them: "7.6 MB", "1,2 GO".
fn size_words(ui: &Ui, bytes: u64) -> String {
    let (value, unit) = if bytes >= 1 << 30 { (bytes as f64 / (1u64 << 30) as f64, "{} GB") } else { (bytes as f64 / (1u64 << 20) as f64, "{} MB") };
    let mut number = if value >= 10.0 { format!("{value:.0}") } else { format!("{value:.1}") };
    if matches!(ui.lang, crate::i18n::Lang::Fr | crate::i18n::Lang::Es) {
        number = number.replace('.', ",");
    }
    trf(ui.lang, unit, number)
}

/// Options > MY DATA: one folder, what is in it, what to keep; setups.
fn my_data(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, area: FRect) -> Result<()> {
    let Some(data) = &ui.my_data else { return Ok(()) };
    let cx = area.x + area.w / 2.0;
    let left = area.x + 34.0;
    let width = area.w - 68.0;
    p.label(c, "MY DATA", cx, area.y + 22.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    p.text(c, "EVERYTHING INSERT PIZZA KEEPS IS IN ONE FOLDER:", cx, area.y + 64.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    p.text(c, &p.fit(&data.folder, 8.0, width), cx, area.y + 82.0, 8.0, Fill::Solid(YELLOW), Align::Center)?;
    // Three cards: the games, the setup, the rest.
    let games = if data.to_fix > 0 {
        format!("{}  -  {}  -  {}", trf(ui.lang, "{} GAMES", data.games), trf(ui.lang, "{} TO FIX", data.to_fix), size_words(ui, data.roms))
    } else {
        format!("{}  -  {}", trf(ui.lang, "{} GAMES", data.games), size_words(ui, data.roms))
    };
    let copy = match data.last_copy {
        None => tr(ui.lang, "SAVED BY ITSELF EVERY DAY"),
        Some(seconds) if seconds < 3600 => tr(ui.lang, "SAVED BY ITSELF EVERY DAY - LAST: JUST NOW"),
        Some(seconds) if seconds < 86_400 => trf(ui.lang, "SAVED BY ITSELF EVERY DAY - LAST: {} H AGO", seconds / 3600),
        Some(seconds) => trf(ui.lang, "SAVED BY ITSELF EVERY DAY - LAST: {} DAYS AGO", seconds / 86_400),
    };
    let cards = [
        ("YOUR GAMES  (ROMS)", games, tr(ui.lang, "NOT IN YOUR SETUP FILE: KEEP A COPY OF THEM"), CYAN),
        ("YOUR SETUP", tr(ui.lang, "SETTINGS, FAVORITES, MODS, HI-SCORES, SAVES"), copy, MINT),
        ("THE REST", tr(ui.lang, "GAME PICTURES, LOGS, CACHES"), tr(ui.lang, "COMES BACK BY ITSELF"), LILAC),
    ];
    let mut y = area.y + 106.0;
    for (title, line, note, color) in cards {
        let card = rect(left, y, width, 84.0);
        p.card(c, card, NIGHT, color)?;
        p.text(c, title, card.x + 16.0, card.y + 14.0, 12.0, Fill::Solid(color), Align::Left)?;
        p.text(c, &p.fit(&line, 8.0, card.w - 32.0), card.x + 16.0, card.y + 40.0, 8.0, Fill::Solid(WHITE), Align::Left)?;
        p.text(c, &p.fit(&note, 8.0, card.w - 32.0), card.x + 16.0, card.y + 60.0, 8.0, Fill::Solid(MUTED), Align::Left)?;
        y += 94.0;
    }
    let rows = super::Ui::MY_DATA_ROWS;
    for (index, name) in rows.iter().enumerate() {
        let y = area.y + area.h - 76.0 - (rows.len() - 1 - index) as f32 * 27.0;
        let selected = index == ui.option;
        let hovered = ui.hover == Some(Hit::OptionItem(index));
        let row = rect(area.x + 16.0, y - 7.0, area.w - 32.0, 24.0);
        if selected {
            p.fill(c, row, PINK)?;
        } else if hovered {
            p.fill(c, row, Color::RGBA(255, 255, 255, 20))?;
        }
        p.text(c, name, row.x + 18.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { YELLOW }), Align::Left)?;
        p.text(c, ">", row.x + row.w - 20.0, y + 2.0, 12.0, Fill::Solid(if selected { WHITE } else { YELLOW }), Align::Right)?;
        p.hit(row, Hit::OptionItem(index));
    }
    let hint = match rows.get(ui.option).copied() {
        Some("SAVE MY SETUP") => "Settings, favorites, hi-scores, saves in one file",
        Some("LOAD A SETUP") => "Your current setup is saved first, nothing is lost",
        Some("OPEN THE FOLDER") => "Its READ ME says what each part is",
        _ => "",
    };
    p.text(c, &p.fit(&tr(ui.lang, &hint.to_uppercase()), 8.0, area.w - 40.0), cx, area.y + area.h - 34.0, 8.0, Fill::Solid(MINT), Align::Center)?;
    Ok(())
}

/// A ROM file for a game already in the library: replace it?
fn replace_ask(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let Some(ask) = &ui.replace_ask else { return Ok(()) };
    let t = ui.time;
    p.fill(c, rect(0.0, 0.0, W, H), alpha(DEEP, 210))?;
    p.clear_hits();
    let area = rect(250.0, 170.0, 780.0, 360.0);
    panel(p, c, area, YELLOW)?;
    let cx = area.x + area.w / 2.0;
    p.mascot(c, 3, area.x + 74.0, area.y + 74.0 - wave(t, 1.2).abs() * 6.0, 84.0, 0.0)?;
    p.label(c, "ALREADY IN YOUR GAMES!", cx + 40.0, area.y + 30.0, 16.0, Fill::Stops(CHROME), Align::Center)?;
    p.label(c, &p.fit(&ask.title, 16.0, area.w - 200.0), cx + 40.0, area.y + 66.0, 16.0, Fill::Stops(SUNSET), Align::Center)?;
    let file = ask.path.file_name().map(|name| name.to_string_lossy().to_uppercase()).unwrap_or_default();
    p.text(c, &p.fit(&trf(ui.lang, "REPLACE IT WITH {}?", &file), 8.0, area.w - 200.0), cx + 40.0, area.y + 104.0, 8.0, Fill::Solid(WHITE), Align::Center)?;
    p.text(c, "THE ONE YOU HAD IS KEPT IN THE BACKUPS (MY DATA).", cx + 40.0, area.y + 124.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    // Two buttons, then the box.
    let buttons = [(0, "REPLACE", area.x + 110.0), (1, "KEEP THE ONE I HAD", area.x + area.w / 2.0 + 20.0)];
    for (choice, label, x) in buttons {
        let button = rect(x, area.y + 160.0, 290.0, 56.0);
        let selected = ask.choice == choice;
        let hovered = ui.hover == Some(Hit::Ask(choice));
        p.card(c, button, if selected { PINK } else { CARD }, if hovered { YELLOW } else if selected { WHITE } else { LILAC })?;
        p.label(c, label, button.x + button.w / 2.0, button.y + 21.0, 12.0, Fill::Solid(if selected { WHITE } else { LILAC }), Align::Center)?;
        p.hit(button, Hit::Ask(choice));
    }
    let row = rect(area.x + 110.0, area.y + 240.0, area.w - 220.0, 34.0);
    let selected = ask.choice == 2;
    if selected {
        p.fill(c, row, alpha(PINK, 120))?;
    } else if ui.hover == Some(Hit::Ask(2)) {
        p.fill(c, row, Color::RGBA(255, 255, 255, 20))?;
    }
    let tick = rect(row.x + 12.0, row.y + 7.0, 20.0, 20.0);
    p.card(c, tick, NIGHT, if selected { WHITE } else { LILAC })?;
    if ask.dont_ask {
        p.text(c, "X", tick.x + 6.0, tick.y + 6.0, 8.0, Fill::Solid(YELLOW), Align::Left)?;
    }
    p.text(c, &p.fit(&tr(ui.lang, "DON'T ASK AGAIN UNTIL INSERT PIZZA CLOSES"), 8.0, row.w - 60.0), tick.x + 34.0, row.y + 13.0, 8.0, Fill::Solid(if selected { WHITE } else { LILAC }), Align::Left)?;
    p.hit(row, Hit::Ask(2));
    let waiting = ui.drops.len();
    let hint = if waiting > 0 { trf(ui.lang, "LEFT/RIGHT: CHOOSE - DOWN: THE BOX - {} MORE FILES WAITING", waiting) } else { tr(ui.lang, "LEFT/RIGHT: CHOOSE - DOWN: THE BOX - ENTER: OK") };
    p.text(c, &p.fit(&hint, 8.0, area.w - 40.0), cx, area.y + area.h - 34.0, 8.0, Fill::Solid(MINT), Align::Center)?;
    Ok(())
}

fn get_ready(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let Some((title, at)) = ui.playing.clone() else { return Ok(()) };
    let age = ui.time - at;
    let cover = (age / 0.35).min(1.0);
    p.fill(c, rect(0.0, 0.0, W, H), alpha(DEEP, (cover * 225.0) as u8))?;
    let zoom = 1.0 + (1.0 - (age * 3.0).min(1.0)) * 0.6;
    if (age * 3.0).fract() < 0.75 || age < 0.6 {
        p.label(c, "GET READY!", W / 2.0, 250.0 - 24.0 * zoom, 48.0 * zoom, Fill::Stops(SUNSET), Align::Center)?;
    }
    p.label(c, &p.fit(&title.to_uppercase(), 24.0, W - 120.0), W / 2.0, 330.0, 24.0, Fill::Stops(CHROME), Align::Center)?;
    p.mascot(c, 2, W / 2.0, 520.0 - wave(age, 2.0).abs() * 30.0, 110.0, 0.0)?;
    p.text(c, "IKUZO!", W / 2.0, 548.0, 16.0, Fill::Solid(YELLOW), Align::Center)?;
    let exit = if ui.quick.arcade {
        "TO EXIT A GAME: HOLD START + COIN"
    } else if ui.pads > 0 {
        "TO EXIT A GAME: ESC, OR HOLD START + SELECT ON THE PAD"
    } else {
        "TO EXIT A GAME: PRESS ESC"
    };
    p.text(c, exit, W / 2.0, 610.0, 8.0, Fill::Solid(LILAC), Align::Center)?;
    for i in 0..10 {
        let angle = age * 1.5 + i as f32 * 0.628;
        p.sprite(c, Sprite::TREATS[i % Sprite::TREATS.len()], W / 2.0 + angle.cos() * 330.0, 300.0 + angle.sin() * 150.0, 64.0, 255)?;
    }
    Ok(())
}

fn roulette(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let age = ui.time - ui.roulette_start;
    let text = if (age * 8.0).fract() < 0.5 { "ROULETTE!" } else { "DOKI DOKI!" };
    p.label(c, text, LIST_X + LIST_W / 2.0, 98.0, 24.0, Fill::Stops(SUNSET), Align::Center)?;
    Ok(())
}

fn toast(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let Some(toast) = &ui.toast else { return Ok(()) };
    let age = ui.time - toast.at;
    let life = 4.5;
    if age > life {
        ui.toast = None;
        return Ok(());
    }
    let slide = (age / 0.25).min(1.0) * ((life - age) / 0.3).min(1.0);
    let text = p.fit(&toast.text.to_uppercase(), 12.0, 900.0);
    let width = p.measure(&text, 12.0) + 48.0;
    let y = 96.0 - (1.0 - slide) * 80.0;
    let area = rect(W / 2.0 - width / 2.0, y, width, 36.0);
    let color = if toast.good { MINT } else { ORANGE };
    p.card(c, area, CARD, color)?;
    p.text(c, &text, W / 2.0, y + 12.0, 12.0, Fill::Solid(color), Align::Center)?;
    Ok(())
}

fn particles(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let t = ui.time;
    let mut confetti = Vec::new();
    for particle in &ui.particles {
        let age = (t - particle.born) / particle.life;
        let fade = (255.0 * (1.0 - age).clamp(0.0, 1.0)) as u8;
        if particle.heart {
            p.icon(c, Icon::Heart, particle.x - 8.0, particle.y - 8.0, 16.0 * (1.0 - age * 0.4), fade)?;
        } else {
            let color = alpha(rainbow(particle.hue), fade);
            let flutter = wave(t + particle.hue * 5.0, 3.0).abs() * 8.0 + 2.0;
            confetti.push((rect(particle.x, particle.y, 8.0, flutter), color));
        }
    }
    p.batch(c, &confetti, BlendMode::Blend)
}

fn boot(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui) -> Result<()> {
    let t = ui.time;
    let drop = (t / 0.7).min(1.0);
    let ease = 1.0 - (1.0 - drop).powi(3);
    let bounce = if drop >= 1.0 { (wave(t - 0.7, 3.0) * (1.6 - t).max(0.0) * 14.0).abs() } else { 0.0 };
    let flash = if t > 0.7 && t < 0.9 { ((0.9 - t) / 0.2 * 200.0) as u8 } else { 0 };
    logo(p, c, W / 2.0, -300.0 + ease * 520.0 - bounce, 64.0, t)?;
    if flash > 0 {
        p.fill(c, rect(0.0, 0.0, W, H), Color::RGBA(255, 255, 255, flash))?;
    }
    if t > 0.8 {
        if (t * 1.4).fract() < 0.7 {
            outlined(p, c, "PRESS ANY BUTTON", W / 2.0, 520.0, 16.0, Fill::Stops(CANDY))?;
        }
    }
    Ok(())
}

// Attract mode -----------------------------------------------------------------------

fn attract(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>) -> Result<()> {
    let elapsed = ui.time - ui.attract_since;
    // Showcase, showcase, showcase, hall of fame, title... then again.
    let cycle = 8.0 * 3.0 + 9.0 + 8.0;
    let phase = elapsed % cycle;
    let round = (elapsed / cycle) as usize;
    if phase < 24.0 {
        let slot = (round * 3 + (phase / 8.0) as usize) % ui.attract_picks.len().max(1);
        let local = phase % 8.0;
        showcase(p, c, ui, app, slot, local)?;
    } else if phase < 33.0 {
        hall_of_fame(p, c, ui, phase - 24.0)?;
    } else {
        title_screen(p, c, ui, phase - 33.0)?;
    }
    // Always: blinking prompt and credits.
    let blink = (ui.time * 1.2).fract() < 0.6;
    if blink {
        let prompt = if ui.quick.freeplay { "PRESS START" } else { "INSERT COIN" };
        p.label(c, prompt, W / 2.0, 664.0, 24.0, Fill::Stops(SUNSET), Align::Center)?;
    }
    let credit = if ui.quick.freeplay { "FREE PLAY" } else { "CREDIT 0" };
    p.text(c, credit, W - 24.0, 700.0, 8.0, Fill::Solid(LILAC), Align::Right)?;
    p.text(c, "(C) INSERT PIZZA", 24.0, 700.0, 8.0, Fill::Solid(LILAC), Align::Left)?;
    Ok(())
}

fn showcase(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, app: &App<'_>, slot: usize, local: f32) -> Result<()> {
    let Some(&id) = ui.attract_picks.get(slot) else {
        return title_screen(p, c, ui, local);
    };
    let Some(game) = app.library.games.get(id).cloned() else {
        return title_screen(p, c, ui, local);
    };
    // Prepare the next picture.
    let fade = (local / 0.6).min(1.0) * ((8.0 - local) / 0.6).min(1.0);
    let screen = rect(140.0, 60.0, 1000.0, 520.0);
    if p.art_state(&game.name) == ArtState::Ready {
        let zoom = 1.0 + local * 0.025;
        let pan = (wave(local, 0.05), 0.0);
        p.art(c, &game.name, rect(0.0, 0.0, W, H), 2.0, (0.0, 0.0), (fade * 60.0) as u8)?;
        p.fill(c, rect(0.0, 0.0, W, H), alpha(DEEP, 140))?;
        p.neon(c, screen, CYAN, 18.0)?;
        p.fill(c, screen, BLACK)?;
        p.art(c, &game.name, screen, zoom, pan, (fade * 255.0) as u8)?;
        p.shine(c, rect(screen.x, screen.y, screen.w * 0.5, screen.h * 0.6))?;
    } else {
        p.neon(c, screen, CYAN, 18.0)?;
        p.fill(c, screen, BLACK)?;
        p.noise(c, screen, ui.time, alpha(STATIC, 90))?;
    }
    let title = p.fit(&game.short_title().to_uppercase(), 32.0, W - 100.0);
    let drop = ((local - 0.3) / 0.4).clamp(0.0, 1.0);
    p.label(c, &title, W / 2.0, 560.0 - (1.0 - drop) * 40.0, 32.0, Fill::Stops(CHROME), Align::Center)?;
    let meta = format!("{}  -  {}", game.year, game.maker.to_uppercase());
    p.text(c, &p.fit(&meta, 12.0, W - 200.0), W / 2.0, 606.0, 12.0, Fill::Solid(alpha(LILAC, (drop * 255.0) as u8)), Align::Center)?;
    logo(p, c, 150.0, 8.0, 16.0, ui.time)?;
    // Peppi runs across from time to time.
    if slot % 2 == 0 {
        let x = -60.0 + local / 8.0 * (W + 120.0);
        let hop = wave(local, 2.0).abs() * 16.0;
        p.mascot(c, 2, x, 718.0 - hop, 64.0, 0.0)?;
    }
    Ok(())
}

fn hall_of_fame(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, local: f32) -> Result<()> {
    let area = rect(200.0, 70.0, 880.0, 540.0);
    panel(p, c, area, PINK)?;
    p.label(c, "HALL OF FAME", W / 2.0, 100.0, 32.0, Fill::Stops(CHROME), Align::Center)?;
    if ui.top_played.is_empty() {
        p.label(c, "NO RECORDS YET!", W / 2.0, 280.0, 24.0, Fill::Stops(SUNSET), Align::Center)?;
        p.text(c, "PLAY A GAME TO ENTER THE HALL OF FAME", W / 2.0, 340.0, 12.0, Fill::Solid(LILAC), Align::Center)?;
        p.mascot(c, 3, W / 2.0, 520.0, 100.0, 0.0)?;
        return Ok(());
    }
    p.text(c, "RANK", 260.0, 170.0, 12.0, Fill::Solid(YELLOW), Align::Left)?;
    p.text(c, "GAME", 380.0, 170.0, 12.0, Fill::Solid(YELLOW), Align::Left)?;
    p.text(c, "PLAYS", 1020.0, 170.0, 12.0, Fill::Solid(YELLOW), Align::Right)?;
    let ranks = ["1ST", "2ND", "3RD", "4TH", "5TH", "6TH", "7TH", "8TH"];
    let colors = [YELLOW, WHITE, ORANGE, CYAN, HOT, MINT, LILAC, CYAN];
    for (index, (title, plays)) in ui.top_played.iter().enumerate().take(8) {
        let appear = ((local - index as f32 * 0.25) / 0.2).clamp(0.0, 1.0);
        if appear <= 0.0 {
            continue;
        }
        let y = 206.0 + index as f32 * 44.0;
        let color = if index == 0 { rainbow(ui.time * 0.3) } else { colors[index] };
        let color = alpha(color, (appear * 255.0) as u8);
        p.label(c, ranks[index], 260.0, y, 16.0, Fill::Solid(color), Align::Left)?;
        p.label(c, &p.fit(&title.to_uppercase(), 16.0, 520.0), 380.0, y, 16.0, Fill::Solid(color), Align::Left)?;
        p.label(c, &plays.to_string(), 1020.0, y, 16.0, Fill::Solid(color), Align::Right)?;
    }
    Ok(())
}

fn title_screen(p: &mut Painter<'_>, c: &mut WindowCanvas, ui: &mut Ui, local: f32) -> Result<()> {
    let t = ui.time;
    // Treats circling the title, behind it.
    for i in 0..8 {
        let angle = t * 0.6 + i as f32 * std::f32::consts::TAU / 8.0;
        let (x, y) = (W / 2.0 + angle.cos() * 460.0, 190.0 + angle.sin() * 130.0);
        p.sprite(c, Sprite::TREATS[i % Sprite::TREATS.len()], x, y, 64.0, 255)?;
    }
    logo(p, c, W / 2.0, 130.0, 64.0, t)?;
    let hop = wave(local, 1.5).abs() * 24.0;
    p.mascot(c, if (t * 0.5).fract() < 0.1 { 1 } else { 2 }, W / 2.0, 600.0 - hop, 110.0, 0.0)?;
    outlined(p, c, "ASOBOU! LET'S PLAY!", W / 2.0, 400.0, 16.0, Fill::Stops(CANDY))?;
    Ok(())
}
