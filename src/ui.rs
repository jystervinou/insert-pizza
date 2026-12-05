//! The cabinet's one screen: pick a game, play it, come back. Keyboard,
//! arcade panel, gamepad and mouse all work everywhere.

mod art;
mod bake;
mod draw;
mod keys;
mod maintenance;
mod pixel;
mod scene;
mod search;
mod sound;

use crate::{
    i18n::{self, Lang},
    data_files, hardware,
    library::{Playable, Saved, Store, View},
    mame::{Game, Mame, Session},
    remote::{self, Remote},
    scores,
    settings::{self, Launch, Scope},
    setup, snaps::Snapper,
};
use anyhow::Result;
use draw::{H, Hit, Painter, W};
use keys::Input;
use maintenance::{Kind, Maintenance};
use sdl3::{
    event::{Event, WindowEvent},
    gamepad::{Axis, Button, Gamepad},
    keyboard::{Mod, Scancode},
    mouse::MouseButton,
    render::WindowCanvas,
    sys::render::SDL_LOGICAL_PRESENTATION_LETTERBOX,
    video::{Window, WindowPos},
};
use serde_json::json;
use sound::{Effect, Sound};
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

pub const ROWS: usize = 10;
const ATTRACT_AFTER: f32 = 60.0;
const QUIT_WINDOW: f32 = 2.5;
/// What older builds stored when they mistook a laptop for an arcade panel.
const GUESSED_PANEL: &str = "arcade panel (Ctrl/Alt buttons)";

pub struct App<'a> {
    pub library: Playable,
    pub reload: &'a dyn Fn(bool) -> Result<Playable>,
    pub store: &'a Store,
    pub data: &'a Path,
    pub mame: Option<&'a Mame>,
    pub snapper: Option<&'a Snapper>,
    pub windowed: bool,
    pub screenshot: Option<&'a Path>,
    /// Screen to show for --screenshot: browse, search, options, attract.
    pub screen: Option<String>,
    pub notice: Option<String>,
    pub first_boot: bool,
}

pub enum Exit {
    Quit,
    /// Play outside the selector: on a bare console (KMS/DRM) the display
    /// must be handed over to MAME.
    Play(Game),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelf {
    All,
    Favorites,
    Recent,
    Versus,
    Vertical,
}

impl Shelf {
    pub const ALL: [Self; 5] = [Self::All, Self::Favorites, Self::Recent, Self::Versus, Self::Vertical];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Favorites => "FAVES",
            Self::Recent => "RECENT",
            Self::Versus => "2 PLAYERS",
            Self::Vertical => "VERTICAL",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|&shelf| shelf == self).unwrap_or(0)
    }

    fn view(self) -> View {
        match self {
            Self::Favorites => View::Favorites,
            Self::Recent => View::Recent,
            _ => View::All,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Boot,
    Browse,
    Search,
    Options,
    Attract,
    Roulette,
    Playing,
}

pub struct Toast {
    pub text: String,
    pub at: f32,
    pub good: bool,
}

pub struct Particle {
    pub x: f32,
    pub y: f32,
    pub vx: f32,
    pub vy: f32,
    pub born: f32,
    pub life: f32,
    pub heart: bool,
    pub hue: f32,
}

/// Settings the screen shows, re-read when they change.
#[derive(Default)]
pub struct Quick {
    pub profile: String,
    pub arcade: bool,
    pub freeplay: bool,
    pub effect: String,
    pub overlay: bool,
    pub hiscores: bool,
    pub volume: i64,
    pub sounds: bool,
    pub snapshots: bool,
    pub margin: i64,
    /// Menu music level, 0 (off) to 8.
    pub music: i64,
    pub language: String,
    /// "auto" or the name of a sound output.
    pub sound_output: String,
}

/// The AI ASSISTANT page of Options: network access.
pub struct Assistant {
    pub open: bool,
    pub access: remote::Access,
    /// This machine's address on the home network.
    pub address: String,
    pub problem: Option<String>,
}

/// Options > THIS GAME'S MODS: the AI's changes to one game, to switch on
/// or off or delete.
pub struct GameMods {
    pub game: String,
    pub title: String,
    pub list: Vec<crate::mods::Mod>,
    /// The mod waiting for a second press to be deleted.
    pub confirm: Option<usize>,
}

/// A ROM file dropped or picked for a game already in the library: the owner
/// says whether it replaces the one there.
pub struct ReplaceAsk {
    pub path: std::path::PathBuf,
    /// The game's title, or its set name.
    pub title: String,
    /// 0: replace, 1: keep the one there, 2: the "don't ask again" box.
    pub choice: usize,
    pub dont_ask: bool,
}

/// Options > MY DATA: where everything is, what to keep, setups.
pub struct MyData {
    /// The data folder, with ~ for the home folder.
    pub folder: String,
    pub games: usize,
    pub to_fix: usize,
    /// Bytes in the ROM folder.
    pub roms: u64,
    /// Seconds since the last automatic copy of the setup.
    pub last_copy: Option<u64>,
}

impl MyData {
    /// The games' counts, again when the library has changed.
    fn count(&mut self, games: &[Game]) {
        self.to_fix = games.iter().filter(|game| !game.playable()).count();
        self.games = games.len() - self.to_fix;
    }
}

pub struct OptionItem {
    pub label: &'static str,
    pub value: String,
    pub hint: &'static str,
}

pub struct Ui {
    pub saved: Saved,
    pub shelf: Shelf,
    picks: [String; 5],
    pub rows: Vec<usize>,
    pub index: usize,
    pub scroll: f32,
    pub cursor: f32,
    pub query: String,
    pub wheel: usize,
    pub mode: Mode,
    pub option: usize,
    pub toast: Option<Toast>,
    pub letter: Option<(char, f32)>,
    pub face: usize,
    pub face_until: f32,
    pub words: String,
    pub words_at: f32,
    /// Interface language, and the computer's own for "auto".
    pub lang: Lang,
    pub system_lang: Lang,
    pub particles: Vec<Particle>,
    pub time: f32,
    pub idle_since: f32,
    pub hover: Option<Hit>,
    pub mouse_at: f32,
    /// This computer's sound outputs, and whether to check where the sound goes.
    pub sound_outputs: Vec<crate::sound_out::Output>,
    pub sound_route_due: bool,
    pub quit_armed: Option<f32>,
    pub labels: Vec<(String, String)>,
    pub quick: Quick,
    controls: HashMap<String, Option<Vec<(String, String)>>>,
    pub attract_since: f32,
    pub attract_picks: Vec<usize>,
    pub top_played: Vec<(String, u64)>,
    pub roulette_start: f32,
    roulette_next: f32,
    roulette_target: usize,
    pub playing: Option<(String, f32)>,
    pub busy: Option<String>,
    pub encoder: Option<String>,
    pub boot_until: f32,
    pub pads: usize,
    /// The gamepad last used, to show its own button names.
    pub pad: Option<keys::PadFace>,
    pub build: String,
    pub windowed: bool,
    rng: u64,
    held: Option<(Input, f32)>,
    pub assistant: Assistant,
    /// Best score per game, read from MAME's saved high scores.
    pub records: std::collections::HashMap<String, scores::Record>,
    /// Games with mods, and whether one is switched on (the plate says so).
    pub modded: std::collections::BTreeMap<String, bool>,
    /// Options > THIS GAME'S MODS, when the selected game has mods.
    pub game_mods: Option<GameMods>,
    /// The game selected when the options opened, if it has mods: (name, title).
    pub mods_target: Option<(String, String)>,
    /// Options > MY DATA, when open.
    pub my_data: Option<MyData>,
    /// ROM files dropped or picked, waiting to be added.
    pub drops: Vec<std::path::PathBuf>,
    /// ROM files ready to add, each with whether it replaces the one there.
    pub to_add: Vec<(std::path::PathBuf, bool)>,
    /// The question about a game already in the library.
    pub replace_ask: Option<ReplaceAsk>,
    /// The answer to keep giving until Insert Pizza closes (replace or keep),
    /// once "don't ask again" was ticked.
    pub replace_answer: Option<bool>,
    /// Games just added: their check says whether they play.
    pub checking: Vec<String>,
    records_feed: Option<std::sync::mpsc::Receiver<Vec<(String, scores::Record)>>>,
}

impl Ui {
    fn random(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    pub fn selected<'g>(&self, games: &'g [Game]) -> Option<&'g Game> {
        self.rows.get(self.index).and_then(|&id| games.get(id))
    }

    pub fn searching(&self) -> bool {
        self.mode == Mode::Search
    }

    pub fn wheel_char(&self) -> char {
        search::WHEEL[self.wheel % search::WHEEL.len()]
    }

    /// The game's controls as (name, keys), once it has been played.
    pub fn controls(&mut self, data: &Path, name: &str) -> Option<&Vec<(String, String)>> {
        if !self.controls.contains_key(name) {
            let parsed = std::fs::read_to_string(data.join("controls").join(format!("{name}.json")))
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|value| {
                    value.get("controls")?.as_array().map(|list| {
                        list.iter()
                            .filter_map(|control| {
                                Some((
                                    control.get("name")?.as_str()?.to_owned(),
                                    control.get("keys")?.as_str()?.to_owned(),
                                ))
                            })
                            .collect()
                    })
                });
            self.controls.insert(name.to_owned(), parsed);
        }
        self.controls.get(name).and_then(Option::as_ref)
    }

    fn rebuild(&mut self, games: &[Game]) {
        let keep = self.selected(games).map(|game| game.name.clone());
        self.rows = if self.searching() && !self.query.is_empty() {
            search::find(&self.query, games)
        } else {
            match self.shelf {
                Shelf::All => (0..games.len()).collect(),
                Shelf::Favorites => (0..games.len())
                    .filter(|&id| self.saved.favorites.contains(&games[id].name))
                    .collect(),
                Shelf::Recent => {
                    let by_name: HashMap<&str, usize> = games
                        .iter()
                        .enumerate()
                        .map(|(id, game)| (game.name.as_str(), id))
                        .collect();
                    self.saved
                        .recent
                        .iter()
                        .filter_map(|name| by_name.get(name.as_str()).copied())
                        .collect()
                }
                Shelf::Versus => (0..games.len()).filter(|&id| games[id].players >= 2).collect(),
                Shelf::Vertical => (0..games.len()).filter(|&id| games[id].vertical()).collect(),
            }
        };
        let wanted = if self.searching() && !self.query.is_empty() {
            None
        } else {
            keep.or_else(|| Some(self.picks[self.shelf.index()].clone()))
        };
        self.index = wanted
            .and_then(|name| self.rows.iter().position(|&id| games[id].name == name))
            .unwrap_or(if self.searching() { 0 } else { self.index.min(self.rows.len().saturating_sub(1)) });
        if self.searching() && !self.query.is_empty() {
            self.index = 0;
        }
        self.remember(games);
    }

    fn remember(&mut self, games: &[Game]) {
        if let Some(game) = self.selected(games) {
            let name = game.name.clone();
            if !self.searching() {
                self.picks[self.shelf.index()] = name.clone();
                if self.shelf.index() < 3 {
                    self.saved.selected[self.shelf.view().index()] = name;
                }
            }
        }
    }

    fn move_by(&mut self, games: &[Game], offset: isize, wrap: bool) {
        let count = self.rows.len();
        if count == 0 {
            return;
        }
        let target = self.index as isize + offset;
        self.index = if wrap && offset.abs() == 1 {
            target.rem_euclid(count as isize) as usize
        } else {
            target.clamp(0, count as isize - 1) as usize
        };
        self.remember(games);
    }

    fn initial(game: &Game) -> char {
        game.short_title()
            .chars()
            .find(char::is_ascii_alphanumeric)
            .map_or('#', |c| if c.is_ascii_digit() { '#' } else { c.to_ascii_uppercase() })
    }

    /// Jump to the next or previous initial letter.
    fn jump(&mut self, games: &[Game], direction: isize) {
        let Some(current) = self.selected(games).map(Self::initial) else { return };
        let count = self.rows.len();
        let mut index = self.index;
        for _ in 0..count {
            index = (index as isize + direction).rem_euclid(count as isize) as usize;
            let letter = Self::initial(&games[self.rows[index]]);
            if letter != current {
                if direction < 0 {
                    // Land on the first game of that letter.
                    while index > 0 && Self::initial(&games[self.rows[index - 1]]) == letter {
                        index -= 1;
                    }
                }
                self.index = index;
                self.letter = Some((letter, self.time));
                break;
            }
        }
        self.remember(games);
    }

    pub fn say(&mut self, words: &str, face: usize, seconds: f32) {
        // Kept in English: translated when drawn, so it follows a language change.
        self.words = words.to_owned();
        self.words_at = self.time;
        self.face = face;
        self.face_until = self.time + seconds;
    }

    /// A message already in the screen's language.
    pub fn toast_as_is(&mut self, text: String, good: bool) {
        self.toast = Some(Toast { text, at: self.time, good });
    }

    pub fn toast(&mut self, text: impl Into<String>, good: bool) {
        self.toast = Some(Toast {
            text: i18n::tr(self.lang, &text.into()),
            at: self.time,
            good,
        });
    }

    fn burst(&mut self, x: f32, y: f32, count: usize, heart: bool) {
        for i in 0..count {
            let angle = (self.random() % 1000) as f32 / 1000.0 * std::f32::consts::TAU;
            let speed = 120.0 + (self.random() % 1000) as f32 / 1000.0 * 260.0;
            let hue = (self.random() % 1000) as f32 / 1000.0;
            self.particles.push(Particle {
                x,
                y,
                vx: angle.cos() * speed,
                vy: angle.sin() * speed - 180.0,
                born: self.time,
                life: 0.9 + (i % 5) as f32 * 0.15,
                heart,
                hue,
            });
        }
    }

    pub fn options(&self) -> Vec<OptionItem> {
        let on = |flag: bool| if flag { "ON" } else { "OFF" }.to_owned();
        let quick = &self.quick;
        let lang = self.lang;
        let profile = match quick.profile.as_str() {
            "keyboard" => "LAPTOP KEYS".to_owned(),
            "arcade" => "ARCADE PANEL".to_owned(),
            _ => i18n::trf(lang, "AUTO: {}", i18n::tr(lang, if quick.arcade { "ARCADE PANEL" } else { "LAPTOP KEYS" })),
        };
        let language = match Lang::from_code(&quick.language) {
            Some(chosen) if quick.language != "auto" => chosen.name().to_owned(),
            _ => i18n::trf(lang, "AUTO: {}", self.system_lang.name()),
        };
        let mut items = Vec::new();
        if self.mods_target.is_some() {
            items.push(OptionItem { label: "THIS GAME'S MODS", value: ">".into(), hint: "Your AI's changes to this game: on, off or delete" });
        }
        items.extend([
            OptionItem { label: "CONTROLS", value: profile, hint: "AUTO picks ARCADE PANEL when an arcade stick is plugged in" },
            OptionItem {
                label: "FREE PLAY",
                value: on(quick.freeplay),
                hint: if quick.freeplay {
                    "START plays right away, no coin needed"
                } else {
                    "Insert a coin before START, like at the arcade"
                },
            },
            OptionItem {
                label: "SCREEN LOOK",
                value: match quick.effect.as_str() {
                    "crt" => "CRT TUBE",
                    "crt-deluxe" => "CRT DELUXE",
                    "smooth" => "SMOOTHED",
                    _ => "NO EFFECT",
                }
                .into(),
                hint: "NO EFFECT = raw crisp pixels. CRT = curved tube with scanlines",
            },
            OptionItem { label: "TV MARGINS", value: format!("{}%", quick.margin), hint: "Shrink the picture if your TV cuts the edges" },
            OptionItem { label: "HOW TO PLAY", value: on(quick.overlay), hint: "Show the controls when a game starts" },
            OptionItem { label: "SAVE HI-SCORES", value: on(quick.hiscores), hint: "Keep high score tables between plays" },
            OptionItem {
                label: "GAME VOLUME",
                value: format!("{}{}", "#".repeat(((quick.volume + 32) / 4) as usize), ".".repeat(((-quick.volume) / 4) as usize)),
                hint: "Sound volume in games",
            },
            OptionItem { label: "MENU SOUNDS", value: on(quick.sounds), hint: "Bleeps and bloops in this menu" },
            OptionItem {
                label: "MUSIC",
                value: format!("{}{}", "#".repeat(quick.music as usize), ".".repeat((8 - quick.music) as usize)),
                hint: "Music in this menu. All the way down: off",
            },
            OptionItem { label: "AUTO PICTURES", value: on(quick.snapshots), hint: "Take a picture of each game in the background" },
            OptionItem {
                label: "DISPLAY",
                value: if self.windowed { "WINDOW" } else { "FULLSCREEN" }.into(),
                hint: if cfg!(target_os = "macos") { "Shortcut: CMD+CTRL+F or F11" } else { "Shortcut: F11" },
            },
            OptionItem {
                label: "SOUND OUT",
                value: if self.quick.sound_output == "auto" {
                    "AUTO".into()
                } else {
                    self.quick.sound_output.to_uppercase().chars().take(22).collect()
                },
                hint: "AUTO = the TV's speakers when the arcade is fullscreen on it",
            },
            OptionItem { label: "LANGUAGE", value: language, hint: "AUTO = the language of this computer" },
            OptionItem {
                label: "AI ASSISTANT",
                value: ">".into(),
                hint: if self.assistant.access.on { "ON: your AI can reach this arcade" } else { "Let an AI look after this arcade from a computer" },
            },
            OptionItem { label: "GET FREE GAMES", value: ">".into(), hint: "10 arcade games offered by their authors (mamedev.org)" },
            OptionItem { label: "ADD GAME FILES", value: ">".into(), hint: "Pick ROM .zip files, or drop them on this window" },
            OptionItem { label: "MY DATA", value: ">".into(), hint: "Where your games and saves are. Save or load your setup" },
            OptionItem { label: "QUIT INSERT PIZZA", value: ">".into(), hint: "See you soon!" },
        ]);
        items
    }

    /// Where an item sits in the options list.
    pub fn option_index(&self, label: &str) -> usize {
        self.options().iter().position(|item| item.label == label).unwrap_or(0)
    }
}

fn read_quick(store: &Store) -> Quick {
    let connection = store.connection();
    let value = |key: &str| settings::get(connection, None, key).map(|value| value.value).unwrap_or_default();
    let profile = value(settings::PROFILE);
    let arcade = match profile.as_str() {
        "arcade" => true,
        "keyboard" => false,
        _ => settings::automatic_profile(connection) == settings::Profile::Arcade,
    };
    Quick {
        profile,
        arcade,
        freeplay: value(settings::FREEPLAY) == "on",
        effect: value(settings::EFFECT),
        overlay: value(settings::OVERLAY) == "on",
        hiscores: value(settings::HISCORES) == "on",
        volume: value(settings::VOLUME).parse().unwrap_or(0),
        sounds: value(settings::SOUNDS) == "on",
        snapshots: value(settings::SNAPSHOTS) == "on",
        margin: value(settings::MARGIN).parse().unwrap_or(0),
        music: settings::music_level(&value(settings::MUSIC)),
        language: value(settings::LANGUAGE),
        sound_output: value(settings::SOUND_OUTPUT),
    }
}

/// Logical size including TV margins: the 1280x720 screen is drawn inside it.
fn logical_size(margin: i64) -> (f32, f32) {
    let shrink = 1.0 - 2.0 * (margin.clamp(0, 10) as f32 / 100.0);
    (W / shrink, H / shrink)
}

fn present(canvas: &mut WindowCanvas, margin: i64) -> Result<f32> {
    let (lw, lh) = logical_size(margin);
    canvas.set_logical_size(lw.round() as u32, lh.round() as u32, SDL_LOGICAL_PRESENTATION_LETTERBOX)?;
    let offset_x = ((lw - W) / 2.0).round() as i32;
    let offset_y = ((lh - H) / 2.0).round() as i32;
    canvas.set_viewport(sdl3::rect::Rect::new(offset_x, offset_y, W as u32, H as u32));
    let (pw, ph) = canvas.output_size()?;
    Ok((pw as f32 / lw).min(ph as f32 / lh).max(0.25))
}

/// Window coordinates to the 1280x720 screen.
fn screen_point(window: &Window, margin: i64, x: f32, y: f32) -> (f32, f32) {
    let (lw, lh) = logical_size(margin);
    let (ww, wh) = window.size();
    let scale = (ww as f32 / lw).min(wh as f32 / lh);
    let ox = (ww as f32 - lw * scale) / 2.0;
    let oy = (wh as f32 - lh * scale) / 2.0;
    ((x - ox) / scale - (lw - W) / 2.0, (y - oy) / scale - (lh - H) / 2.0)
}

fn set_windowed(window: &mut Window, video: &sdl3::VideoSubsystem, windowed: bool) {
    if windowed {
        let _ = window.set_fullscreen(false);
        window.sync();
        let _ = window.restore();
        let _ = window.set_size(W as u32, H as u32);
        window.set_position(WindowPos::Centered, WindowPos::Centered);
    } else {
        place(window, video, false);
    }
}

/// Fullscreen on the TV when one is plugged in, otherwise the main display.
/// A screen the owner moved the window to (another TV, a monitor) is kept.
fn place(window: &mut Window, video: &sdl3::VideoSubsystem, windowed: bool) {
    if windowed {
        return;
    }
    let Ok(displays) = video.displays() else { return };
    let area = |display: &sdl3::video::Display| display.get_bounds().map(|bounds| bounds.width() * bounds.height()).unwrap_or(0);
    let current = window.get_display().ok().filter(|display| displays.contains(display));
    let target = current
        .filter(|display| !built_in(display))
        .or_else(|| displays.iter().filter(|display| !built_in(display)).max_by_key(|display| area(display)).copied())
        .or_else(|| displays.first().copied());
    let Some(target) = target else { return };
    let Ok(bounds) = target.get_bounds() else { return };
    if current != Some(target) {
        // macOS leaves and enters fullscreen in the background: wait for
        // each step, or the window goes fullscreen where it was.
        let _ = window.set_fullscreen(false);
        window.sync();
        window.set_position(
            WindowPos::Positioned(bounds.x() + bounds.width() as i32 / 2 - 320),
            WindowPos::Positioned(bounds.y() + bounds.height() as i32 / 2 - 180),
        );
        window.sync();
    }
    let _ = window.set_fullscreen(true);
    window.sync();
}

/// A game that could not keep its original speed with a screen effect (a
/// CRT shader on a big TV costs a lot): a lighter effect for that game from
/// the next launch. The change is journaled: undo_last_change brings it back.
fn lighten_if_slow(ui: &mut Ui, app: &App<'_>, game: &str, title: &str) {
    let log = std::fs::read_to_string(app.data.join("logs/mame.log")).unwrap_or_default();
    let Some((speed, seconds)) = crate::mame::played_speed(&log) else { return };
    if seconds < 20 || speed >= 97.0 {
        return;
    }
    // On a battery the computer slows itself down: no lasting change for
    // that, just the way to get the full speed back.
    if crate::hardware::saving_power() {
        ui.toast(i18n::tr(ui.lang, "PLUG IN THE CHARGER FOR FULL SPEED"), false);
        return;
    }
    let connection = app.store.connection();
    let Ok(current) = settings::get(connection, Some(game), settings::EFFECT) else { return };
    let lighter = match current.value.as_str() {
        "crt-deluxe" => "crt",
        "crt" | "smooth" => "sharp",
        _ => return,
    };
    let reason = format!("{game} ran at {speed:.0}% of its speed: lighter screen effect");
    if settings::set(connection, Scope::Game(game), settings::EFFECT, lighter, &reason).is_ok() {
        ui.toast(i18n::trf(ui.lang, "{} WAS SLOW: LIGHTER SCREEN EFFECT", title.to_uppercase()), false);
    }
}

/// The computer's own screen (a laptop's), not a TV or a monitor.
fn built_in(display: &sdl3::video::Display) -> bool {
    display.get_name().is_ok_and(|name| {
        let name = name.to_lowercase();
        name.contains("built-in") || name.contains("color lcd")
    })
}

/// Sound on the TV's speakers while the arcade is fullscreen on it (or on
/// the output the owner chose); the owner's own output otherwise.
fn route_sound(ui: &mut Ui, window: &Window, switcher: &mut crate::sound_out::Switcher) {
    ui.sound_route_due = false;
    ui.sound_outputs = crate::sound_out::outputs();
    let screen = if ui.windowed {
        None
    } else {
        window.get_display().ok().filter(|display| !built_in(display)).and_then(|display| display.get_name().ok())
    };
    let target = crate::sound_out::pick(&ui.sound_outputs, &ui.quick.sound_output, screen.as_deref());
    switcher.apply(target);
}

/// The screen the selector is on, as MAME names it ("screen1"): the game
/// then opens there too, not on the main display.
fn mame_screen(window: &Window) -> Option<String> {
    let current = window.get_display().ok()?;
    let index = window.subsystem().displays().ok()?.iter().position(|display| *display == current)?;
    Some(format!("screen{index}"))
}

fn environment(video: &sdl3::VideoSubsystem, pads: &BTreeMap<u32, Gamepad>, encoder: Option<&str>) -> serde_json::Value {
    let displays: Vec<serde_json::Value> = video
        .displays()
        .unwrap_or_default()
        .iter()
        .map(|display| {
            let mode = display.get_mode().ok();
            json!({
                "name": display.get_name().unwrap_or_default(),
                "width": mode.as_ref().map(|mode| mode.w),
                "height": mode.as_ref().map(|mode| mode.h),
                "refresh_hz": mode.as_ref().map(|mode| mode.refresh_rate),
            })
        })
        .collect();
    let gamepads: Vec<serde_json::Value> = pads
        .values()
        .map(|pad| {
            json!({
                "name": pad.name().unwrap_or_default(),
                "id": format!("{:04x}:{:04x}", pad.vendor_id().unwrap_or(0), pad.product_id().unwrap_or(0)),
            })
        })
        .collect();
    json!({
        "video_driver": video.current_video_driver(),
        "displays": displays,
        "gamepads": gamepads,
        "arcade_keyboard_encoder": encoder,
    })
}

/// Watch USB devices for an arcade stick being plugged or unplugged.
fn watch_hardware() -> Receiver<Option<String>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::Builder::new()
        .name("pizza-usb".into())
        .spawn(move || {
            let mut last: Option<Option<String>> = None;
            loop {
                let encoder = hardware::arcade_encoder(&hardware::usb_devices());
                if last.as_ref() != Some(&encoder) {
                    if sender.send(encoder.clone()).is_err() {
                        return;
                    }
                    last = Some(encoder);
                }
                std::thread::sleep(Duration::from_secs(4));
            }
        })
        .ok();
    receiver
}

pub fn run(app: &mut App<'_>) -> Result<Exit> {
    sdl3::hint::set("SDL_VIDEO_MAC_FULLSCREEN_SPACES", "0");
    sdl3::hint::set("SDL_MOUSE_FOCUS_CLICKTHROUGH", "1");
    // Wayland app id and X11 class: matches insert-pizza.desktop for the
    // icon, and gives Hyprland or GNOME rules a name to hold on to.
    sdl3::hint::set("SDL_APP_ID", "insert-pizza");
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    let gamepads = sdl.gamepad()?;
    let mut pads: BTreeMap<u32, Gamepad> = BTreeMap::new();
    for id in gamepads.gamepads().unwrap_or_default() {
        if let Ok(pad) = gamepads.open(id) {
            pads.insert(id.raw(), pad);
        }
    }
    // Fullscreen or window: whatever was used last time (--windowed forces a
    // window). First time: a window on a Mac or a Linux desktop (computers
    // first), the whole screen on a cabinet.
    // On a computer, fullscreen again only on the screen it was on last time
    // (the TV): with another screen plugged in instead (a desk monitor), a
    // window.
    let fullscreen_screen_here = || {
        let wanted = app.store.get_value("fullscreen_display").ok().flatten();
        let names: Vec<String> = video.displays().unwrap_or_default().iter().filter_map(|display| display.get_name().ok()).collect();
        wanted.is_some_and(|wanted| names.contains(&wanted))
    };
    let windowed = app.windowed
        || match app.store.get_value("window_mode").ok().flatten().as_deref() {
            _ if hardware::cabinet() => false,
            Some("fullscreen") => !fullscreen_screen_here(),
            _ => true,
        };
    let mut builder = video.window("Insert Pizza", W as u32, H as u32);
    builder.position_centered().resizable().high_pixel_density();
    if app.screenshot.is_some() && crate::env_var("HIDDEN_WINDOW").is_some() {
        // Screenshots for development, rendered by the GPU without showing a window.
        builder.hidden();
    }
    let mut window = builder.build()?;
    window.set_minimum_size(640, 360)?;
    place(&mut window, &video, windowed);
    let mut canvas = window.into_canvas();
    // Vsync: smooth scrolling without burning the CPU.
    unsafe {
        sdl3::sys::render::SDL_SetRenderVSync(canvas.raw(), 1);
    }
    let creator = canvas.texture_creator();
    // Older builds took a lone Ctrl or Alt press for an arcade panel, but
    // laptops send those too: forget that guess.
    if app.store.get_value("arcade_encoder").ok().flatten().as_deref() == Some(GUESSED_PANEL) {
        let _ = app.store.set_value("arcade_encoder", "");
    }
    let mut quick = read_quick(app.store);
    let scale = present(&mut canvas, quick.margin)?;
    let mut painter = Painter::new(&creator, scale)?;
    let loader = art::Loader::start(app.data.to_owned());
    let mut sound = Sound::new(&sdl, quick.sounds);
    let mut events = sdl.event_pump()?;
    let mut maintenance = Maintenance::default();
    let mut downloads: Option<Receiver<Result<data_files::DownloadReport, String>>> = None;
    let hardware_events = if app.screenshot.is_none() { Some(watch_hardware()) } else { None };

    let labels = keys::labels();
    let _ = app.store.set_value(
        "key_labels",
        &serde_json::to_string(&labels.iter().cloned().collect::<BTreeMap<_, _>>()).unwrap_or_default(),
    );
    let encoder = app.store.get_value("arcade_encoder").ok().flatten().filter(|name| !name.is_empty());
    quick.arcade = quick.arcade || encoder.is_some();
    let saved = app.store.load()?;
    let shelf = match saved.view {
        View::Favorites => Shelf::Favorites,
        View::Recent => Shelf::Recent,
        View::All => Shelf::All,
    };
    let picks = [
        saved.selected[0].clone(),
        saved.selected[1].clone(),
        saved.selected[2].clone(),
        saved.selected[0].clone(),
        saved.selected[0].clone(),
    ];
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(7, |time| time.as_nanos() as u64)
        | 1;
    let system_lang = i18n::system();
    let start_lang = Lang::from_code(&quick.language).unwrap_or(system_lang);
    // Restores the owner's sound output when the selector closes.
    let mut sound_switch = crate::sound_out::Switcher::default();
    let mut ui = Ui {
        saved,
        shelf,
        picks,
        rows: Vec::new(),
        index: 0,
        scroll: 0.0,
        cursor: 0.0,
        query: String::new(),
        wheel: 0,
        mode: if app.first_boot && app.screenshot.is_none() { Mode::Boot } else { Mode::Browse },
        option: 0,
        toast: None,
        letter: None,
        face: 0,
        face_until: 0.0,
        words: String::new(),
        lang: start_lang,
        system_lang,
        words_at: -10.0,
        particles: Vec::new(),
        time: 0.0,
        idle_since: 0.0,
        hover: None,
        mouse_at: -10.0,
        sound_outputs: Vec::new(),
        sound_route_due: true,
        quit_armed: None,
        labels,
        quick,
        controls: HashMap::new(),
        attract_since: 0.0,
        attract_picks: Vec::new(),
        top_played: Vec::new(),
        roulette_start: 0.0,
        roulette_next: 0.0,
        roulette_target: 0,
        playing: None,
        busy: None,
        encoder,
        boot_until: 1.6,
        pads: pads.len(),
        pad: None,
        build: app.mame.map_or_else(|| "DEMO MODE".to_owned(), |mame| mame.build.clone()),
        windowed,
        rng: seed,
        held: None,
        assistant: Assistant {
            open: false,
            access: remote::Access::load(app.data),
            address: remote::address(),
            problem: None,
        },
        records: std::collections::HashMap::new(),
        records_feed: None,
        modded: std::collections::BTreeMap::new(),
        game_mods: None,
        mods_target: None,
        my_data: None,
        drops: Vec::new(),
        to_add: Vec::new(),
        replace_ask: None,
        replace_answer: None,
        checking: Vec::new(),
    };
    if app.mame.is_none() {
        // The sample library comes with sample records.
        ui.records.extend([("afterimage", "48250", Some("AAA")), ("glacier_line", "120400", None)].map(
            |(game, score, name)| (game.to_owned(), scores::Record { score: score.into(), name: name.map(Into::into) }),
        ));
    }
    ui.records_feed = read_records(app, Vec::new());
    ui.modded = crate::mods::modded_games(app.store.connection()).unwrap_or_default();
    if app.mame.is_none() {
        // The sample library shows a modded game too.
        ui.modded.insert("afterimage".into(), true);
    }
    ui.rebuild(&app.library.games);
    ui.scroll = ui.index.saturating_sub(ROWS / 2) as f32;
    ui.cursor = ui.index as f32;
    if let Some(notice) = app.notice.take() {
        ui.toast(i18n::tr(ui.lang, &notice), false);
    }
    if ui.mode == Mode::Boot {
        sound.play(Effect::Boot);
    }
    // The guide to the data folder, in the screen's language.
    if let (Some(mame), None) = (app.mame, app.screenshot) {
        if let Err(error) = data_files::write_readme(app.data, ui.lang, mame.version()) {
            eprintln!("read me: {error:#}");
        }
    }
    let first_tip = tips(&ui).remove(0);
    ui.say(&first_tip, 0, 0.0);
    if let Some(snapper) = app.snapper {
        snapper.request(app.data, &app.library.ready().cloned().collect::<Vec<_>>());
    }
    let mut network: Option<(Remote, String)> = None;
    sync_remote(&mut ui, app, &mut network);
    if let Some(screen) = app.screen.as_deref() {
        match screen {
            "search" => {
                ui.mode = Mode::Search;
                ui.query = "PAC".into();
                ui.rebuild(&app.library.games);
            }
            "options" => ui.mode = Mode::Options,
            "mods" => {
                ui.mode = Mode::Options;
                if let Some(game) = ui.selected(&app.library.games) {
                    let (name, title) = (game.name.clone(), game.short_title().to_owned());
                    ui.mods_target = Some((name.clone(), title.clone()));
                    open_game_mods(&mut ui, app, name, title);
                }
            }
            "assistant" => {
                ui.mode = Mode::Options;
                ui.assistant.open = true;
                ui.assistant.access.on = true;
            }
            "data" => {
                ui.mode = Mode::Options;
                ui.option = ui.option_index("MY DATA");
                open_my_data(&mut ui, app);
            }
            "replace" => {
                if let Some(game) = ui.selected(&app.library.games) {
                    let title = game.short_title().to_uppercase();
                    ui.replace_ask = Some(ReplaceAsk { path: format!("{}.zip", game.name).into(), title, choice: 0, dont_ask: true });
                }
            }
            "attract" => {
                start_attract(&mut ui, app);
                ui.time = 0.0;
            }
            "title" => start_attract(&mut ui, app),
            _ => {}
        }
    }

    let start = Instant::now();
    let mut last_frame = Instant::now();
    let mut last_version = app.store.data_version();
    let mut checked_at = 0.0f32;
    let mut focused = true;
    // Until then, window events are the echo of a change Insert Pizza made
    // itself (leaving fullscreen makes macOS report the window as maximized
    // on the way): they must not be taken for the owner's click.
    let mut window_settle = 0.0f32;
    // A window was asked for and the system went back to fullscreen anyway:
    // asked once more.
    let mut window_again = false;
    let mut window_retried = false;
    let mut screenshot_frames = 0u32;
    let mut cursor_shown = windowed;
    sdl.mouse().show_cursor(cursor_shown);

    loop {
        let now = start.elapsed().as_secs_f32();
        let dt = (now - ui.time).clamp(0.0, 0.1);
        ui.time = now + if app.screen.as_deref() == Some("attract") { 3.0 } else { 0.0 };
        if app.screen.as_deref() == Some("title") {
            ui.attract_since = ui.time - 35.0;
        }
        // The window buttons, as the mouse shows them (in a window and in fullscreen).
        if let Some(screen @ ("window-buttons" | "fullscreen-buttons")) = app.screen.as_deref() {
            ui.mouse_at = ui.time;
            ui.windowed = screen == "window-buttons";
            if screen == "fullscreen-buttons" {
                ui.hover = Some(Hit::ToggleWindow);
            }
        }
        let games_len = app.library.games.len();

        // Background work -----------------------------------------------------
        if let Some(found) = ui.records_feed.as_ref().and_then(|feed| feed.try_recv().ok()) {
            ui.records.extend(found);
            ui.records_feed = None;
        }
        if app.library.poll() {
            ui.rebuild(&app.library.games);
            if let Some(data) = ui.my_data.as_mut() {
                data.count(&app.library.games);
            }
            if !app.library.scanning() {
                if let Some(snapper) = app.snapper.filter(|_| ui.quick.snapshots) {
                    snapper.request(app.data, &app.library.ready().cloned().collect::<Vec<_>>());
                }
                if let Some(error) = app.library.error.take() {
                    ui.toast(error, false);
                } else {
                    report_check(&mut ui, app, &mut sound);
                }
            }
        }
        if let Some(completed) = maintenance.poll() {
            ui.busy = None;
            if let Some(completed) = completed.filter(|completed| completed.picked.is_empty() || {
                ui.drops.extend(completed.picked.iter().cloned());
                false
            }) {
                ui.checking.extend(completed.names.iter().cloned());
                ui.toast(completed.message.clone(), !completed.message.starts_with("COULD") && !completed.message.starts_with("NOT"));
                if completed.reloaded {
                    ui.saved = app.store.load()?;
                    ui.quick = read_quick(app.store);
                    sound.enabled = ui.quick.sounds;
                }
                if completed.imported {
                    app.library = (app.reload)(false)?;
                    ui.rebuild(&app.library.games);
                    ui.say("YATTA! NEW GAMES!", 2, 3.0);
                    sound.play(Effect::Coin);
                }
            }
        }
        if let Some(receiver) = &downloads {
            if let Ok(result) = receiver.try_recv() {
                downloads = None;
                ui.busy = None;
                match result {
                    Ok(report) if !report.added.is_empty() => {
                        ui.toast(i18n::trf(ui.lang, "+{} FREE GAMES! CHECKING THEM...", report.added.len()), true);
                        ui.say("SUGOI! FREE GAMES!", 2, 3.0);
                        sound.play(Effect::Coin);
                        app.library = (app.reload)(false)?;
                        ui.rebuild(&app.library.games);
                    }
                    Ok(report) if report.failed.is_empty() => ui.toast("YOU ALREADY HAVE ALL THE FREE GAMES", true),
                    Ok(_) => ui.toast("DOWNLOAD FAILED. IS THE INTERNET ON?", false),
                    Err(error) => ui.toast(error, false),
                }
            }
        }
        if let Some(snapper) = app.snapper {
            for name in snapper.finished() {
                painter.art_forget(&name);
            }
        }
        for loaded in loader.poll() {
            painter.art_loaded(loaded)?;
        }
        if let Some(receiver) = &hardware_events {
            for encoder in receiver.try_iter() {
                let _ = app.store.set_value("arcade_encoder", encoder.as_deref().unwrap_or(""));
                if let Some(name) = &encoder {
                    if ui.encoder.as_ref() != Some(name) {
                        ui.toast(i18n::trf(ui.lang, "ARCADE STICK READY: {}", name.to_uppercase()), true);
                        ui.say("ARCADE STICK! KAKKOII!", 3, 3.0);
                        sound.play(Effect::Coin);
                    }
                }
                ui.encoder = encoder;
                ui.quick = read_quick(app.store);
                let snapshot = environment(&video, &pads, ui.encoder.as_deref());
                let _ = app.store.set_value("environment", &snapshot.to_string());
            }
        }
        if now - checked_at > 1.0 {
            checked_at = now;
            let version = app.store.data_version();
            if version != last_version {
                // The assistant (MCP) changed something: show it right away.
                last_version = version;
                let favorites = std::mem::take(&mut ui.saved.favorites);
                ui.saved = app.store.load().unwrap_or_default();
                if ui.saved.favorites != favorites && ui.shelf == Shelf::Favorites {
                    ui.rebuild(&app.library.games);
                }
                ui.quick = read_quick(app.store);
                sound.enabled = ui.quick.sounds;
                if let Ok(modded) = crate::mods::modded_games(app.store.connection()) {
                    ui.modded = modded;
                }
            }
        }

        // Input ---------------------------------------------------------------
        let mut inputs: Vec<Input> = Vec::new();
        let mut typed = String::new();
        let mut clicks: Vec<(Hit, u8)> = Vec::new();
        let mut right_click = false;
        let mut quit = false;
        let mut toggle_window = false;
        for event in events.poll_iter() {
            let window = canvas.window();
            match event {
                Event::Quit { .. }
                | Event::Window {
                    win_event: WindowEvent::CloseRequested,
                    ..
                } => quit = true,
                Event::Window {
                    win_event: WindowEvent::FocusLost,
                    ..
                } => focused = false,
                Event::Window {
                    win_event: WindowEvent::FocusGained,
                    ..
                } => focused = true,
                Event::Window {
                    win_event: WindowEvent::LeaveFullscreen,
                    ..
                } => ui.windowed = true,
                Event::Window {
                    win_event: WindowEvent::EnterFullscreen,
                    ..
                } => {
                    if ui.windowed && now < window_settle && !window_retried {
                        window_again = true;
                        window_retried = true;
                    } else {
                        ui.windowed = false;
                    }
                }
                // The green button of the window (and a double click on its
                // title): fullscreen, as in other Mac apps.
                Event::Window {
                    win_event: WindowEvent::Maximized,
                    ..
                } if ui.windowed
                    && app.screenshot.is_none()
                    && now >= window_settle
                    && canvas.window().fullscreen_state() == sdl3::video::FullscreenType::Off =>
                {
                    toggle_window = true
                }
                Event::KeyDown {
                    scancode: Some(scancode),
                    keycode,
                    keymod,
                    repeat,
                    ..
                } => {
                    ui.idle_since = now;
                    ui.pad = None;
                    let command = keymod.intersects(Mod::LGUIMOD | Mod::RGUIMOD);
                    let control = keymod.intersects(Mod::LCTRLMOD | Mod::RCTRLMOD);
                    if !repeat && (scancode == Scancode::F11 || (scancode == Scancode::F && command && control)) {
                        toggle_window = true;
                        continue;
                    }
                    if command {
                        // Cmd+Q and other system shortcuts are not menu input.
                        continue;
                    }
                    if ui.mode == Mode::Search {
                        match search_key(scancode) {
                            Some(input) => inputs.push(input),
                            None => {}
                        }
                    } else {
                        if let Some(input) = keys::keyboard(scancode, keycode, repeat, ui.quick.arcade) {
                            inputs.push(input);
                        }
                    }
                }
                Event::TextInput { text, .. } if ui.mode == Mode::Search => {
                    ui.idle_since = now;
                    typed.push_str(&text);
                }
                Event::GamepadAdded { which, .. } => {
                    if let Ok(pad) = gamepads.open(which) {
                        let name = pad.name().unwrap_or_else(|| "GAMEPAD".into());
                        pads.insert(which.raw(), pad);
                        if now > 1.0 {
                            ui.toast(i18n::trf(ui.lang, "NEW CONTROLLER: {}", name.to_uppercase()), true);
                            ui.say("NEW FRIEND! YOROSHIKU!", 3, 3.0);
                            sound.play(Effect::Open);
                        }
                        ui.pads = pads.len();
                        let snapshot = environment(&video, &pads, ui.encoder.as_deref());
                        let _ = app.store.set_value("environment", &snapshot.to_string());
                    }
                }
                Event::GamepadRemoved { which, .. } => {
                    pads.remove(&which.raw());
                    ui.pads = pads.len();
                    ui.toast("CONTROLLER UNPLUGGED", false);
                }
                Event::GamepadButtonDown { button, which, .. } => {
                    ui.idle_since = now;
                    ui.pad = pads.get(&which.raw()).map(keys::PadFace::of);
                    let input = if ui.mode == Mode::Search {
                        search_button(button)
                    } else {
                        keys::gamepad(button)
                    };
                    if let Some(input) = input {
                        if matches!(input, Input::Move(_) | Input::Alphabet(_)) {
                            ui.held = Some((input, now + 0.32));
                        }
                        inputs.push(input);
                    }
                }
                Event::GamepadButtonUp { .. } => ui.held = None,
                Event::GamepadAxisMotion { axis, value, .. } => {
                    let direction = if value < -20000 { -1 } else if value > 20000 { 1 } else { 0 };
                    let input = match axis {
                        Axis::LeftY if direction != 0 => Some(Input::Move(direction)),
                        Axis::LeftX if direction != 0 => Some(if ui.mode == Mode::Search {
                            Input::Wheel(direction)
                        } else {
                            Input::Alphabet(direction)
                        }),
                        _ => None,
                    };
                    match input {
                        Some(input) if ui.held.map(|(held, _)| held) != Some(input) => {
                            ui.idle_since = now;
                            ui.held = Some((input, now + 0.32));
                            inputs.push(input);
                        }
                        None if matches!(axis, Axis::LeftX | Axis::LeftY) => {
                            if direction == 0 {
                                ui.held = None;
                            }
                        }
                        _ => {}
                    }
                }
                Event::MouseMotion { x, y, xrel, yrel, .. } => {
                    if xrel.abs() + yrel.abs() > 0.5 {
                        ui.mouse_at = now;
                        if ui.mode == Mode::Attract && xrel.abs() + yrel.abs() > 6.0 {
                            ui.idle_since = now;
                            inputs.push(Input::Back);
                        }
                    }
                    let (sx, sy) = screen_point(window, ui.quick.margin, x, y);
                    ui.hover = painter.hit_at(sx, sy);
                }
                Event::MouseButtonDown {
                    mouse_btn, clicks: count, x, y, ..
                } => {
                    ui.idle_since = now;
                    ui.mouse_at = now;
                    let (sx, sy) = screen_point(window, ui.quick.margin, x, y);
                    match mouse_btn {
                        MouseButton::Left => {
                            if let Some(hit) = painter.hit_at(sx, sy) {
                                clicks.push((hit, count));
                            } else if ui.mode == Mode::Attract || ui.mode == Mode::Boot {
                                inputs.push(Input::Back);
                            } else if ui.mode == Mode::Options && ui.replace_ask.is_none() {
                                clicks.push((Hit::Close, 1));
                            }
                        }
                        MouseButton::Right => right_click = true,
                        _ => {}
                    }
                }
                Event::MouseWheel { y, .. } if y.abs() >= 0.1 => {
                    ui.idle_since = now;
                    inputs.push(Input::Move(if y > 0.0 { -1 } else { 1 }));
                }
                Event::DropFile { filename, .. } if crate::mods::is_share_file(std::path::Path::new(&filename)) => {
                    // A mod someone sent: added, switched on.
                    ui.idle_since = now;
                    let arrived = std::fs::read(&filename).map_err(anyhow::Error::from).and_then(|bytes| crate::mods::import(app.store.connection(), &bytes));
                    match arrived {
                        Ok(arrived) => {
                            ui.modded = crate::mods::modded_games(app.store.connection()).unwrap_or_default();
                            let title = arrived.title.split(" (").next().unwrap_or(&arrived.title).to_uppercase();
                            if app.library.games.iter().any(|game| game.name == arrived.game) {
                                ui.toast(i18n::trf(ui.lang, "NEW MOD FOR {}: PLAY IT!", title), true);
                                ui.say("A NEW MOD! LET'S TRY IT!", 2, 3.0);
                            } else {
                                ui.toast(i18n::trf(ui.lang, "MOD KEPT FOR {}: ADD THE GAME TO PLAY IT", title), true);
                            }
                            sound.play(Effect::Favorite);
                        }
                        Err(error) => {
                            eprintln!("mod {filename}: {error:#}");
                            ui.toast(i18n::tr(ui.lang, "THIS FILE IS NOT A MOD FOR INSERT PIZZA"), false);
                        }
                    }
                }
                Event::DropFile { filename, .. } if crate::media::is_picture(std::path::Path::new(&filename)) => {
                    // A photo for game mods: kept in the pictures, for the AI.
                    ui.idle_since = now;
                    match crate::media::import_picture(app.data, std::path::Path::new(&filename)) {
                        Ok(name) => ui.toast(i18n::tr(ui.lang, &format!("PHOTO SAVED AS \"{}\". ASK YOUR AI TO PUT IT IN A GAME!", name.to_uppercase())), true),
                        Err(error) => {
                            eprintln!("picture {filename}: {error:#}");
                            ui.toast(i18n::tr(ui.lang, "COULD NOT READ THIS PHOTO: TRY A JPEG OR PNG"), false);
                        }
                    }
                }
                Event::DropFile { filename, .. } => {
                    // Several files dropped at once come one event each: all
                    // are added, after a question for any game already there.
                    ui.idle_since = now;
                    ui.drops.push(filename.into());
                }
                Event::AudioDeviceAdded { .. } | Event::AudioDeviceRemoved { .. } => ui.sound_route_due = true,
                Event::Display { display_event, .. } => {
                    ui.sound_route_due = true;
                    if ui.windowed && display_event == sdl3::event::DisplayEvent::Added {
                        ui.toast("SCREEN PLUGGED IN - CLICK FULLSCREEN TO PLAY ON IT", true);
                        ui.mouse_at = now;
                    }
                    place(canvas.window_mut(), &video, ui.windowed);
                    window_settle = now + 3.0;
                    let snapshot = environment(&video, &pads, ui.encoder.as_deref());
                    let _ = app.store.set_value("environment", &snapshot.to_string());
                }
                _ => {}
            }
        }
        if quit {
            break;
        }
        if ui.sound_route_due && app.screenshot.is_none() {
            route_sound(&mut ui, canvas.window(), &mut sound_switch);
        }
        if right_click {
            inputs.push(Input::Back);
        }
        // Held stick or d-pad repeats, faster the longer it is held.
        if let Some((input, next)) = ui.held {
            if now >= next {
                inputs.push(input);
                ui.held = Some((input, now + 0.055));
            }
        }

        // Cursor: visible while the mouse is used, hidden for arcade play.
        let want_cursor = ui.windowed || now - ui.mouse_at < 3.0;
        if want_cursor != cursor_shown {
            sdl.mouse().show_cursor(want_cursor);
            cursor_shown = want_cursor;
        }

        // ROM files dropped or picked: the new ones go in; a game already in
        // the library waits for the owner's answer, unless given for the session.
        if ui.replace_ask.is_none() && !maintenance.busy() {
            while ui.replace_ask.is_none() && !ui.drops.is_empty() {
                let path = ui.drops.remove(0);
                match (data_files::already_there(app.data, &path), ui.replace_answer) {
                    (None, _) => ui.to_add.push((path, false)),
                    (Some(_), Some(replace)) => {
                        if replace {
                            ui.to_add.push((path, true));
                        }
                    }
                    (Some(name), None) => {
                        let title = app
                            .library
                            .games
                            .iter()
                            .find(|game| game.name == name)
                            .map_or_else(|| name.to_uppercase(), |game| game.short_title().to_uppercase());
                        if ui.mode == Mode::Attract {
                            stop_attract(&mut ui);
                        }
                        ui.replace_ask = Some(ReplaceAsk { path, title, choice: 0, dont_ask: false });
                        sound.play(Effect::Open);
                    }
                }
            }
            if ui.replace_ask.is_none() && !ui.to_add.is_empty() {
                let files = std::mem::take(&mut ui.to_add);
                maintenance.watch(Kind::Import, maintenance::import_dropped(app.data, files));
                ui.busy = Some("ADDING GAMES...".into());
            }
        }

        // Actions ---------------------------------------------------------------
        let mut play_now = false;
        if ui.mode == Mode::Search && !typed.is_empty() {
            let added = search::clean(&typed);
            if !added.is_empty() && ui.query.len() < search::MAX_LENGTH {
                ui.query.push_str(&added);
                ui.query.truncate(search::MAX_LENGTH);
                ui.rebuild(&app.library.games);
                sound.play(Effect::Move);
            }
        }
        for (hit, count) in clicks {
            match hit {
                Hit::Row(row) => {
                    if ui.mode == Mode::Attract {
                        stop_attract(&mut ui);
                    }
                    if ui.index == row && count >= 2 {
                        play_now = true;
                    } else {
                        ui.index = row.min(ui.rows.len().saturating_sub(1));
                        ui.remember(&app.library.games);
                        sound.play(Effect::Move);
                        if count >= 2 {
                            play_now = true;
                        }
                    }
                }
                Hit::Shelf(index) => {
                    exit_search(&mut ui, canvas.window(), &video);
                    ui.shelf = Shelf::ALL[index % Shelf::ALL.len()];
                    ui.rebuild(&app.library.games);
                    sound.play(Effect::List);
                }
                Hit::Play => inputs.push(Input::Play),
                Hit::Favorite => inputs.push(Input::Favorite),
                Hit::Search => inputs.push(Input::Search),
                Hit::Random => inputs.push(Input::Random),
                Hit::Options => inputs.push(Input::Options),
                Hit::Mods => inputs.push(Input::Mods),
                Hit::FreeGames => inputs.push(Input::FreeGames),
                Hit::AddGames => inputs.push(Input::AddGames),
                Hit::ScrollUp => inputs.push(Input::Page(-1)),
                Hit::ScrollDown => inputs.push(Input::Page(1)),
                Hit::Close => inputs.push(Input::Back),
                Hit::ToggleWindow => toggle_window = true,
                Hit::Quit => quit = true,
                Hit::OptionItem(index) => {
                    ui.option = index;
                    inputs.push(Input::Play);
                }
                Hit::OptionStep(index, step) => {
                    ui.option = index;
                    inputs.push(Input::Alphabet(step as isize));
                }
                Hit::Share(index) => {
                    ui.option = index;
                    inputs.push(Input::ChangeView(1));
                }
                Hit::Ask(choice) => {
                    if let Some(ask) = ui.replace_ask.as_mut() {
                        ask.choice = choice;
                        inputs.push(Input::Play);
                    }
                }
            }
        }

        for input in inputs {
            if ui.replace_ask.is_some() {
                replace_input(&mut ui, input, &mut sound);
                continue;
            }
            if ui.mode == Mode::Boot || ui.mode == Mode::Attract {
                // Any input wakes the cabinet up; it is not acted on.
                if ui.mode == Mode::Attract {
                    stop_attract(&mut ui);
                    sound.play(Effect::Open);
                } else {
                    ui.mode = Mode::Browse;
                }
                continue;
            }
            if ui.mode == Mode::Roulette {
                if input == Input::Back {
                    ui.mode = Mode::Browse;
                }
                continue;
            }
            if ui.mode == Mode::Options {
                match options_input(&mut ui, app, input, &mut sound, &mut maintenance, &mut downloads, canvas.window()) {
                    OptionOutcome::Quit => quit = true,
                    OptionOutcome::ToggleWindow => toggle_window = true,
                    OptionOutcome::Rebuild => ui.rebuild(&app.library.games),
                    OptionOutcome::Assistant => sync_remote(&mut ui, app, &mut network),
                    OptionOutcome::None => {}
                }
                continue;
            }
            let games = &app.library.games;
            match input {
                Input::Move(offset) => {
                    let before = ui.index;
                    ui.move_by(games, offset, true);
                    if ui.index != before {
                        sound.play(Effect::Move);
                    }
                }
                Input::Page(direction) => {
                    ui.move_by(games, direction * ROWS as isize, false);
                    sound.play(Effect::Move);
                }
                Input::Edge(end) => {
                    ui.index = if end { ui.rows.len().saturating_sub(1) } else { 0 };
                    ui.remember(games);
                    sound.play(Effect::Move);
                }
                Input::Alphabet(direction) => {
                    if ui.mode == Mode::Search {
                        ui.wheel = (ui.wheel as isize + direction).rem_euclid(search::WHEEL.len() as isize) as usize;
                        sound.play(Effect::Move);
                    } else {
                        ui.jump(games, direction);
                        sound.play(Effect::List);
                    }
                }
                Input::Wheel(direction) => {
                    ui.wheel = (ui.wheel as isize + direction).rem_euclid(search::WHEEL.len() as isize) as usize;
                    sound.play(Effect::Move);
                }
                Input::Letter => {
                    if ui.query.len() < search::MAX_LENGTH {
                        let letter = ui.wheel_char();
                        ui.query.push(letter);
                        ui.rebuild(games);
                        sound.play(Effect::List);
                    }
                }
                Input::Delete => {
                    if ui.query.pop().is_some() {
                        ui.rebuild(games);
                        sound.play(Effect::Unfavorite);
                    } else {
                        exit_search(&mut ui, canvas.window(), &video);
                        ui.rebuild(games);
                    }
                }
                Input::ChangeView(direction) => {
                    exit_search(&mut ui, canvas.window(), &video);
                    let index = (ui.shelf.index() as isize + direction).rem_euclid(Shelf::ALL.len() as isize) as usize;
                    ui.shelf = Shelf::ALL[index];
                    ui.rebuild(games);
                    sound.play(Effect::List);
                }
                Input::Play => play_now = true,
                Input::Favorite => {
                    if let Some(game) = ui.selected(games) {
                        let name = game.name.clone();
                        let added = app.store.toggle_favorite(&name)?;
                        if added {
                            ui.saved.favorites.insert(name);
                            sound.play(Effect::Favorite);
                            let row_y = scene::row_y(&ui, ui.index);
                            ui.burst(560.0, row_y + 20.0, 18, true);
                            let cheers = ["SUGOI!", "KAWAII!", "DAISUKI!", "NICE PICK!"];
                            let cheer = cheers[(ui.random() % cheers.len() as u64) as usize];
                            ui.say(cheer, 2, 2.0);
                        } else {
                            ui.saved.favorites.remove(&name);
                            sound.play(Effect::Unfavorite);
                            ui.say("BYE BYE, FAVE...", 1, 1.5);
                        }
                        if ui.shelf == Shelf::Favorites {
                            ui.rebuild(games);
                        }
                    }
                }
                Input::Search => {
                    if ui.mode == Mode::Search {
                        exit_search(&mut ui, canvas.window(), &video);
                        ui.rebuild(games);
                    } else {
                        ui.mode = Mode::Search;
                        ui.query.clear();
                        video.text_input().start(canvas.window());
                        ui.say("TYPE OR PICK LETTERS!", 3, 2.5);
                        sound.play(Effect::Open);
                    }
                }
                Input::Random => {
                    let playable: Vec<usize> = (0..ui.rows.len()).filter(|&row| games[ui.rows[row]].playable()).collect();
                    if playable.len() > 1 {
                        exit_search(&mut ui, canvas.window(), &video);
                        ui.mode = Mode::Roulette;
                        ui.roulette_start = now;
                        ui.roulette_next = now;
                        ui.roulette_target = playable[(ui.random() % playable.len() as u64) as usize];
                        ui.say("ROULETTE! DOKI DOKI...", 3, 2.5);
                        sound.play(Effect::Coin);
                    }
                }
                Input::Options | Input::Mods => {
                    exit_search(&mut ui, canvas.window(), &video);
                    ui.mode = Mode::Options;
                    ui.option = 0;
                    ui.game_mods = None;
                    ui.mods_target = ui
                        .selected(games)
                        .filter(|game| ui.modded.contains_key(&game.name))
                        .map(|game| (game.name.clone(), game.short_title().to_owned()));
                    if input == Input::Mods {
                        if let Some((game, title)) = ui.mods_target.clone() {
                            open_game_mods(&mut ui, app, game, title);
                        } else {
                            ui.mode = Mode::Browse;
                            continue;
                        }
                    }
                    sound.play(Effect::Open);
                }
                Input::AddGames => start_import(&mut ui, &mut maintenance, canvas.window(), app.data, Kind::Import),
                Input::OpenRomFolder => {
                    if let Err(error) = data_files::open_rom_folder(app.data) {
                        ui.toast(format!("{error:#}"), false);
                    }
                }
                Input::FreeGames => start_download(&mut ui, &mut downloads, app.data),
                Input::Rescan => {
                    app.library = (app.reload)(true)?;
                    ui.rebuild(&app.library.games);
                    ui.toast("CHECKING ALL YOUR GAMES AGAIN...", true);
                }
                Input::Back => {
                    if ui.mode == Mode::Search {
                        exit_search(&mut ui, canvas.window(), &video);
                        ui.rebuild(games);
                    } else if ui.quit_armed.is_some_and(|at| now - at < QUIT_WINDOW) {
                        quit = true;
                    } else {
                        ui.quit_armed = Some(now);
                        ui.say("LEAVING ALREADY? PRESS AGAIN", 1, QUIT_WINDOW);
                        sound.play(Effect::Deny);
                    }
                }
            }
        }
        if quit {
            break;
        }
        if window_again && !toggle_window {
            window_again = false;
            set_windowed(canvas.window_mut(), &video, true);
            window_settle = now + 3.0;
        }
        if toggle_window {
            window_again = false;
            window_retried = false;
            ui.windowed = !ui.windowed;
            set_windowed(canvas.window_mut(), &video, ui.windowed);
            window_settle = now + 3.0;
            ui.sound_route_due = true;
            if app.screenshot.is_none() {
                let _ = app.store.set_value("window_mode", if ui.windowed { "windowed" } else { "fullscreen" });
                // The screen it went fullscreen on: next time, fullscreen only
                // if that screen is there (the TV), a window on a desk monitor.
                if !ui.windowed {
                    if let Ok(name) = canvas.window().get_display().and_then(|display| display.get_name()) {
                        let _ = app.store.set_value("fullscreen_display", &name);
                    }
                }
            }
            ui.toast(
                if ui.windowed {
                    if cfg!(target_os = "macos") { "WINDOW MODE - FULLSCREEN BUTTON OR CMD+CTRL+F" } else { "WINDOW MODE - FULLSCREEN BUTTON OR F11" }
                } else {
                    "FULLSCREEN - MOVE THE MOUSE FOR THE WINDOW BUTTON"
                },
                true,
            );
        }
        let _ = games_len;

        // Animation -------------------------------------------------------------
        if ui.mode == Mode::Boot && now > ui.boot_until {
            ui.mode = Mode::Browse;
        }
        if ui.mode == Mode::Roulette {
            let elapsed = now - ui.roulette_start;
            let length = 2.4;
            if elapsed >= length {
                ui.index = ui.roulette_target.min(ui.rows.len().saturating_sub(1));
                ui.remember(&app.library.games);
                ui.mode = Mode::Browse;
                sound.play(Effect::Favorite);
                let row_y = scene::row_y(&ui, ui.index);
                ui.burst(300.0, row_y + 20.0, 40, false);
                ui.say("THIS ONE! IKUZO!", 2, 3.0);
            } else if now >= ui.roulette_next {
                let count = ui.rows.len().max(1);
                ui.index = (ui.index + 1 + (ui.random() % 3) as usize) % count;
                let progress = elapsed / length;
                ui.roulette_next = now + 0.03 + progress * progress * 0.25;
                sound.play(Effect::Move);
            }
        }
        if matches!(ui.mode, Mode::Browse) && now - ui.idle_since > ATTRACT_AFTER && app.screenshot.is_none() && focused && ui.replace_ask.is_none() {
            start_attract(&mut ui, app);
        }
        if ui.mode == Mode::Browse && now - ui.words_at > 9.0 {
            let tips = tips(&ui);
            let next = tips[((now / 9.0) as usize) % tips.len()].clone();
            ui.say(&next, 0, 0.0);
        }
        // Smooth list motion: quick enough to never feel late.
        let follow = 1.0 - (-dt * 22.0).exp();
        let target_scroll = scroll_target(&ui);
        ui.scroll += (target_scroll - ui.scroll) * follow;
        if (target_scroll - ui.scroll).abs() < 0.01 {
            ui.scroll = target_scroll;
        }
        ui.cursor += (ui.index as f32 - ui.cursor) * (1.0 - (-dt * 30.0).exp());
        let gravity = 520.0;
        ui.particles.retain(|particle| now - particle.born < particle.life);
        for particle in &mut ui.particles {
            particle.vy += gravity * dt;
            particle.x += particle.vx * dt;
            particle.y += particle.vy * dt;
        }

        // Pictures: the selected game first, then its neighbours.
        let wanted: Vec<usize> = if ui.mode == Mode::Attract {
            ui.attract_picks.iter().take(2).copied().collect()
        } else {
            let mut list = vec![ui.index];
            for offset in 1..=2 {
                list.push(ui.index + offset);
                if ui.index >= offset {
                    list.push(ui.index - offset);
                }
            }
            list.into_iter().filter_map(|row| ui.rows.get(row).copied()).collect()
        };
        for id in wanted {
            if let Some(game) = app.library.games.get(id) {
                if painter.art_state(&game.name) == draw::ArtState::Unknown {
                    loader.request(&game.name, &game.parent);
                    painter.art_requested(&game.name);
                }
            }
        }
        if let (Some(snapper), Some(game)) = (app.snapper, ui.selected(&app.library.games)) {
            if painter.art_state(&game.name) == draw::ArtState::Missing {
                snapper.prioritize(&game.name);
            }
        }

        // Draw ------------------------------------------------------------------
        ui.lang = Lang::from_code(&ui.quick.language).unwrap_or(ui.system_lang);
        painter.lang = ui.lang;
        let scale = present(&mut canvas, ui.quick.margin)?;
        painter.begin(scale);
        let pending = app
            .snapper
            .zip(ui.selected(&app.library.games))
            .is_some_and(|(snapper, game)| snapper.is_pending(&game.name));
        scene::frame(&mut painter, &mut canvas, &mut ui, app, pending)?;

        if let Some(path) = app.screenshot {
            let selected_ready = ui
                .selected(&app.library.games)
                .is_none_or(|game| matches!(painter.art_state(&game.name), draw::ArtState::Ready | draw::ArtState::Missing));
            screenshot_frames += 1;
            if (selected_ready && !app.library.scanning() && screenshot_frames > 20) || screenshot_frames > 600 {
                draw::snapshot(&canvas, path)?;
                break;
            }
        }
        canvas.present();

        // Launch after presenting, so the GET READY screen is visible.
        if play_now && ui.mode != Mode::Options {
            if let Some(problem) = ui.selected(&app.library.games).and_then(|game| game.problem.clone()) {
                // Not with this MAME: the reason, not a failed launch.
                let version = app.mame.map_or("", |mame| mame.version());
                ui.toast(problem.describe(version), false);
                ui.say("THIS ONE NEEDS FIXING...", 1, 3.0);
                sound.play(Effect::Deny);
            } else if let Some(game) = ui.selected(&app.library.games).cloned() {
                exit_search(&mut ui, canvas.window(), &video);
                ui.saved.view = ui.shelf.view();
                let _ = app.store.save_focus(&ui.saved);
                if app.mame.is_some() && video.current_video_driver() == "kmsdrm" {
                    return Ok(Exit::Play(game));
                }
                play(&mut ui, app, &game, &mut canvas, &mut painter, &mut events, &mut sound)?;
                window_settle = start.elapsed().as_secs_f32() + 3.0;
                // The game may have a new record.
                ui.records_feed = read_records(app, vec![game.name.clone()]);
                last_frame = Instant::now();
                continue;
            }
        }

        // Music plays while someone is around: not behind other windows,
        // not after ten idle minutes, not in screenshots.
        let listening = ui.quick.music > 0
            && focused
            && app.screenshot.is_none()
            && !matches!(ui.mode, Mode::Boot | Mode::Playing)
            && now - ui.idle_since < 600.0;
        // Levels feel even to the ear: 2 of 8 is quiet, 8 is full.
        let volume = (ui.quick.music as f32 / 8.0).powf(1.6);
        sound.music.pump(if listening { volume } else { 0.0 });

        // Pace: vsync does most of it; slow down when nothing needs speed.
        let spent = last_frame.elapsed();
        let budget = if !focused {
            Duration::from_millis(100)
        } else if ui.mode == Mode::Browse && now - ui.idle_since > 20.0 {
            Duration::from_millis(33)
        } else {
            Duration::from_millis(16)
        };
        if spent < budget {
            std::thread::sleep(budget - spent);
        }
        last_frame = Instant::now();
    }
    ui.saved.view = ui.shelf.view();
    let _ = app.store.save_focus(&ui.saved);
    Ok(Exit::Quit)
}

fn scroll_target(ui: &Ui) -> f32 {
    let count = ui.rows.len();
    if count <= ROWS {
        return 0.0;
    }
    let max = (count - ROWS) as f32;
    // Keep the selection in the middle of the list.
    (ui.index as f32 - (ROWS as f32 - 1.0) / 2.0).clamp(0.0, max)
}

fn exit_search(ui: &mut Ui, window: &Window, video: &sdl3::VideoSubsystem) {
    if ui.mode == Mode::Search {
        ui.mode = Mode::Browse;
        ui.query.clear();
        video.text_input().stop(window);
    }
}

fn search_key(scancode: Scancode) -> Option<Input> {
    use Scancode as S;
    match scancode {
        S::Return | S::KpEnter | S::_1 => Some(Input::Play),
        S::Escape => Some(Input::Back),
        S::Backspace | S::LAlt | S::Delete => Some(Input::Delete),
        S::Up => Some(Input::Move(-1)),
        S::Down => Some(Input::Move(1)),
        S::PageUp => Some(Input::Page(-1)),
        S::PageDown => Some(Input::Page(1)),
        S::Left => Some(Input::Wheel(-1)),
        S::Right => Some(Input::Wheel(1)),
        S::LCtrl => Some(Input::Letter),
        S::Tab | S::LShift => Some(Input::Search),
        _ => None,
    }
}

fn search_button(button: Button) -> Option<Input> {
    match button {
        Button::DPadUp => Some(Input::Move(-1)),
        Button::DPadDown => Some(Input::Move(1)),
        Button::DPadLeft => Some(Input::Wheel(-1)),
        Button::DPadRight => Some(Input::Wheel(1)),
        Button::South => Some(Input::Letter),
        Button::East => Some(Input::Delete),
        Button::Start => Some(Input::Play),
        Button::North | Button::Back => Some(Input::Search),
        _ => None,
    }
}

fn tips(ui: &Ui) -> Vec<String> {
    let arcade = ui.quick.arcade;
    let mut tips = vec!["HI! I'M PEPPI. LET'S PLAY!".to_owned()];
    if let Some(pad) = &ui.pad {
        tips.push(format!("{} = SEARCH BY LETTERS", pad.find));
        tips.push("SELECT = ROULETTE! FEELING LUCKY?".into());
        tips.push(format!("{} = ADD TO FAVES", pad.fave));
    } else if arcade {
        tips.push("BOTTOM LEFT BUTTON = SEARCH BY LETTERS".into());
        tips.push("COIN = ROULETTE! FEELING LUCKY?".into());
        tips.push("TOP MIDDLE BUTTON = ADD TO FAVES".into());
    } else {
        tips.push("PRESS S TO SEARCH A GAME".into());
        tips.push("PRESS R FOR THE ROULETTE!".into());
        tips.push("PRESS F TO ADD A FAVE".into());
    }
    tips.push("LEFT / RIGHT JUMPS A-B-C...".into());
    tips.push(if arcade { "IN GAME: HOLD START + COIN TO EXIT" } else { "IN GAME: PRESS ESC TO COME BACK" }.into());
    if ui.pads > 0 {
        tips.push("GAMEPAD: HOLD START + SELECT TO EXIT".into());
    }
    if ui.quick.freeplay {
        tips.push("FREE PLAY! NO COINS NEEDED".into());
    }
    tips
}

fn start_attract(ui: &mut Ui, app: &App<'_>) {
    ui.mode = Mode::Attract;
    ui.attract_since = ui.time;
    let playable: Vec<usize> = (0..app.library.games.len()).filter(|&id| app.library.games[id].playable()).collect();
    ui.attract_picks = (0..12)
        .map(|_| if playable.is_empty() { 0 } else { playable[(ui.random() % playable.len() as u64) as usize] })
        .collect();
    ui.top_played = app
        .store
        .top_played(8)
        .unwrap_or_default()
        .into_iter()
        .map(|(name, plays, _)| {
            let title = app
                .library
                .games
                .iter()
                .find(|game| game.name == name)
                .map_or(name, |game| game.short_title().to_owned());
            (title, plays)
        })
        .collect();
}

fn stop_attract(ui: &mut Ui) {
    ui.mode = Mode::Browse;
    ui.idle_since = ui.time;
}

fn start_import(ui: &mut Ui, maintenance: &mut Maintenance, window: &Window, data: &Path, kind: Kind) {
    if let Err(error) = maintenance.begin(kind, window, data) {
        ui.toast(format!("{error}"), false);
    } else if let Some(message) = maintenance.message() {
        ui.busy = Some(message.into());
    }
}

fn start_download(ui: &mut Ui, downloads: &mut Option<Receiver<Result<data_files::DownloadReport, String>>>, data: &Path) {
    if downloads.is_some() {
        return;
    }
    let (sender, receiver) = mpsc::channel();
    let data = data.to_owned();
    std::thread::spawn(move || {
        let names: Vec<&str> = data_files::FREE_GAMES.iter().map(|(name, _)| *name).collect();
        let _ = sender.send(data_files::download_free_games(&data, &names).map_err(|error| format!("{error:#}")));
    });
    *downloads = Some(receiver);
    ui.busy = Some("DOWNLOADING FREE GAMES...".into());
    ui.say("WAKU WAKU! NEW GAMES!", 3, 3.0);
}

enum OptionOutcome {
    None,
    Rebuild,
    ToggleWindow,
    Quit,
    /// Network access for the assistant changed.
    Assistant,
}

impl Ui {
    /// Rows of the AI ASSISTANT page.
    pub fn assistant_rows(&self) -> &'static [&'static str] {
        if self.assistant.access.on { &["NETWORK ACCESS", "NEW SECRET CODE", "BACK"] } else { &["NETWORK ACCESS", "BACK"] }
    }
}

fn assistant_input(ui: &mut Ui, app: &App<'_>, input: Input, sound: &mut Sound) -> OptionOutcome {
    let rows = ui.assistant_rows();
    let close = |ui: &mut Ui, sound: &mut Sound| {
        ui.assistant.open = false;
        ui.option = ui.option_index("AI ASSISTANT");
        sound.play(Effect::Unfavorite);
        OptionOutcome::None
    };
    let step = match input {
        Input::Move(offset) => {
            ui.option = (ui.option as isize + offset).rem_euclid(rows.len() as isize) as usize;
            sound.play(Effect::Move);
            return OptionOutcome::None;
        }
        Input::Back | Input::Options => return close(ui, sound),
        Input::Alphabet(direction) => direction,
        Input::Play | Input::Favorite => 1,
        _ => return OptionOutcome::None,
    };
    match rows.get(ui.option).copied() {
        Some("NETWORK ACCESS") => {
            ui.assistant.access.on = !ui.assistant.access.on;
            ui.assistant.address = remote::address();
            ui.option = 0;
        }
        Some("NEW SECRET CODE") if step > 0 => {
            ui.assistant.access.code = remote::new_code();
            ui.toast("NEW CODE! THE OLD ADDRESS NO LONGER WORKS", true);
        }
        Some("BACK") if step > 0 => return close(ui, sound),
        _ => return OptionOutcome::None,
    }
    if let Err(error) = ui.assistant.access.save(app.data) {
        ui.toast(i18n::trf(ui.lang, "COULD NOT SAVE: {}", error.to_string().to_uppercase()), false);
    }
    sound.play(Effect::List);
    OptionOutcome::Assistant
}

fn open_game_mods(ui: &mut Ui, app: &App<'_>, game: String, title: String) {
    let list = crate::mods::list(app.store.connection(), &game).unwrap_or_default();
    ui.game_mods = Some(GameMods { game, title, list, confirm: None });
    ui.option = 0;
}

/// Show a file in the system's file manager, selected.
fn reveal(path: &std::path::Path) {
    let result = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()
    };
    if let Err(error) = result {
        eprintln!("reveal {}: {error}", path.display());
    }
}

/// Rows of the THIS GAME'S MODS page: one per mod, then BACK.
fn game_mods_input(ui: &mut Ui, app: &App<'_>, input: Input, sound: &mut Sound) {
    let Some(panel) = ui.game_mods.as_mut() else { return };
    let rows = panel.list.len() + 1;
    let close = |ui: &mut Ui, sound: &mut Sound| {
        ui.game_mods = None;
        ui.option = ui.option_index("THIS GAME'S MODS");
        sound.play(Effect::Unfavorite);
    };
    let connection = app.store.connection();
    match input {
        Input::Move(offset) => {
            ui.option = (ui.option as isize + offset).rem_euclid(rows as isize) as usize;
            panel.confirm = None;
            sound.play(Effect::Move);
        }
        Input::Back | Input::Options => close(ui, sound),
        Input::Play | Input::Alphabet(_) if ui.option >= panel.list.len() => {
            if input == Input::Play {
                close(ui, sound);
            }
        }
        Input::Play | Input::Alphabet(_) => {
            let game_mod = &panel.list[ui.option];
            let on = !game_mod.enabled;
            panel.confirm = None;
            match crate::mods::switch(connection, &panel.game, Some(&game_mod.name), on) {
                Ok(_) => {
                    let (game, title) = (panel.game.clone(), panel.title.clone());
                    let cursor = ui.option;
                    open_game_mods(ui, app, game, title);
                    ui.option = cursor;
                    ui.modded = crate::mods::modded_games(connection).unwrap_or_default();
                    ui.toast(if on { "MOD ON" } else { "MOD OFF: THE ORIGINAL GAME" }, true);
                    sound.play(if on { Effect::Favorite } else { Effect::Unfavorite });
                }
                Err(error) => ui.toast(format!("{error:#}").to_uppercase(), false),
            }
        }
        // Button 3 (Tab) or the SHARE button: the mod in a file to send.
        Input::ChangeView(_) if ui.option < panel.list.len() => {
            panel.confirm = None;
            let name = panel.list[ui.option].name.clone();
            let folder = crate::mods::share_folder(app.data);
            match crate::mods::export(connection, &folder, &panel.game, &panel.title, &name) {
                Ok(path) => {
                    let file = path.file_name().map(|name| name.to_string_lossy().to_uppercase()).unwrap_or_default();
                    ui.toast(i18n::trf(ui.lang, "READY TO SEND, ON YOUR DESKTOP: {}", file), true);
                    sound.play(Effect::Favorite);
                    // In a window, the file is shown where it was saved, ready
                    // to drag into a message.
                    if ui.windowed {
                        reveal(&path);
                    }
                }
                Err(error) => {
                    eprintln!("share {name}: {error:#}");
                    ui.toast(i18n::tr(ui.lang, "COULD NOT SAVE THE MOD FILE"), false);
                }
            }
        }
        Input::Favorite if ui.option < panel.list.len() => {
            if panel.confirm != Some(ui.option) {
                panel.confirm = Some(ui.option);
                sound.play(Effect::Deny);
                return;
            }
            let name = panel.list[ui.option].name.clone();
            let (game, title) = (panel.game.clone(), panel.title.clone());
            // A setup copy first, so LOAD A SETUP brings the mod back.
            let deleted = setup::snapshot(app.data, "before-delete-mod")
                .and_then(|_| crate::mods::delete(connection, &game, &name));
            match deleted {
                Ok(_) => {
                    ui.modded = crate::mods::modded_games(connection).unwrap_or_default();
                    if ui.modded.contains_key(&game) {
                        open_game_mods(ui, app, game, title);
                    } else {
                        ui.game_mods = None;
                        ui.mods_target = None;
                        ui.option = 0;
                    }
                    ui.toast("MOD DELETED. TO UNDO: LOAD A SETUP", true);
                    sound.play(Effect::Unfavorite);
                }
                Err(error) => ui.toast(format!("{error:#}").to_uppercase(), false),
            }
        }
        _ => {}
    }
}

/// Start, restart (new code) or stop the assistant's network server to
/// match the AI ASSISTANT page.
fn sync_remote(ui: &mut Ui, app: &App<'_>, running: &mut Option<(Remote, String)>) {
    let access = &ui.assistant.access;
    if !access.on || app.screenshot.is_some() {
        *running = None;
        ui.assistant.problem = None;
        return;
    }
    if running.as_ref().is_some_and(|(_, code)| *code == access.code) {
        return;
    }
    *running = None;
    let Some(mame) = app.mame else {
        ui.assistant.problem = Some("NOT IN DEMO MODE".into());
        return;
    };
    match Remote::start(app.data, mame.executable(), &access.code) {
        Ok(server) => {
            *running = Some((server, access.code.clone()));
            ui.assistant.problem = None;
        }
        Err(error) => ui.assistant.problem = Some(format!("{error:#}").to_uppercase()),
    }
}

/// The answer to "already in your games: replace it?".
fn replace_input(ui: &mut Ui, input: Input, sound: &mut Sound) {
    let Some(ask) = ui.replace_ask.as_mut() else { return };
    let replace = match input {
        Input::Alphabet(_) if ask.choice < 2 => {
            ask.choice = 1 - ask.choice;
            sound.play(Effect::Move);
            return;
        }
        Input::Move(offset) => {
            ask.choice = if offset > 0 { 2 } else { 0 };
            sound.play(Effect::Move);
            return;
        }
        Input::Favorite => {
            ask.dont_ask = !ask.dont_ask;
            sound.play(Effect::List);
            return;
        }
        Input::Play if ask.choice == 2 => {
            ask.dont_ask = !ask.dont_ask;
            sound.play(Effect::List);
            return;
        }
        Input::Play => ask.choice == 0,
        Input::Back => false,
        _ => return,
    };
    let Some(ask) = ui.replace_ask.take() else { return };
    if ask.dont_ask {
        ui.replace_answer = Some(replace);
    }
    if replace {
        ui.to_add.push((ask.path, true));
        sound.play(Effect::Coin);
    } else {
        ui.toast(i18n::trf(ui.lang, "{}: YOU KEEP THE ONE YOU HAD", &ask.title), true);
        sound.play(Effect::Unfavorite);
    }
}

/// After a check of the library: a new MAME, and games just added that do
/// not play, are said.
fn report_check(ui: &mut Ui, app: &mut App<'_>, sound: &mut Sound) {
    let version = app.mame.map_or("", |mame| mame.version()).to_owned();
    let to_fix = app.library.games.iter().filter(|game| !game.playable()).count();
    if app.library.mame_change.take().is_some() {
        if to_fix == 0 {
            ui.toast(i18n::trf(ui.lang, "MAME UPDATED TO {}: ALL YOUR GAMES STILL WORK!", &version), true);
            ui.say("ALL GOOD! IKUZO!", 2, 3.0);
        } else {
            let text = format!("MAME UPDATED TO {version}: {to_fix} GAMES TO FIX (GREY IN THE LIST)");
            ui.toast(text, false);
            ui.say("SOME GAMES NEED FIXING...", 1, 3.0);
        }
        return;
    }
    let names = std::mem::take(&mut ui.checking);
    let broken: Vec<&Game> = app.library.games.iter().filter(|game| names.contains(&game.name) && !game.playable()).collect();
    if let Some(game) = broken.first() {
        let reason = game.problem.as_ref().map(|problem| i18n::tr(ui.lang, &problem.describe(&version))).unwrap_or_default();
        let mut text = format!("{}: {reason}", game.short_title().to_uppercase());
        if broken.len() > 1 {
            text.push_str(&i18n::trf(ui.lang, " (+{} MORE)", broken.len() - 1));
        }
        ui.toast_as_is(text, false);
        ui.say("THIS ONE NEEDS FIXING...", 1, 3.0);
        sound.play(Effect::Deny);
    }
}

/// Options > MY DATA: what is where, worked out when the page opens.
fn open_my_data(ui: &mut Ui, app: &App<'_>) {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let folder = match home.as_deref().and_then(|home| app.data.strip_prefix(home).ok()) {
        Some(inside) => format!("~/{}", inside.display()),
        None => app.data.display().to_string(),
    };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let last_copy = setup::list(app.data)
        .unwrap_or_default()
        .into_iter()
        .find(|backup| backup.automatic)
        .map(|backup| now.saturating_sub(backup.created));
    let mut data = MyData { folder, games: 0, to_fix: 0, roms: folder_size(&app.data.join("roms")), last_copy };
    data.count(&app.library.games);
    ui.my_data = Some(data);
    if let Some(mame) = app.mame {
        if let Err(error) = data_files::write_readme(app.data, ui.lang, mame.version()) {
            eprintln!("read me: {error:#}");
        }
    }
    ui.option = 0;
}

fn folder_size(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => folder_size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

impl Ui {
    /// Rows of the MY DATA page.
    pub const MY_DATA_ROWS: [&'static str; 4] = ["SAVE MY SETUP", "LOAD A SETUP", "OPEN THE FOLDER", "BACK"];
}

fn my_data_input(
    ui: &mut Ui,
    app: &App<'_>,
    input: Input,
    sound: &mut Sound,
    maintenance: &mut Maintenance,
    window: &Window,
) {
    let rows = Ui::MY_DATA_ROWS;
    let close = |ui: &mut Ui, sound: &mut Sound| {
        ui.my_data = None;
        ui.option = ui.option_index("MY DATA");
        sound.play(Effect::Unfavorite);
    };
    match input {
        Input::Move(offset) => {
            ui.option = (ui.option as isize + offset).rem_euclid(rows.len() as isize) as usize;
            sound.play(Effect::Move);
        }
        Input::Back | Input::Options => close(ui, sound),
        Input::Play => match rows.get(ui.option).copied() {
            Some("SAVE MY SETUP") => {
                ui.my_data = None;
                ui.mode = Mode::Browse;
                start_import(ui, maintenance, window, app.data, Kind::SaveSetup);
            }
            Some("LOAD A SETUP") => {
                if let Some(game) = setup::game_running(app.store.connection()) {
                    ui.toast(i18n::trf(ui.lang, "{} IS RUNNING", game), false);
                } else {
                    ui.my_data = None;
                    ui.mode = Mode::Browse;
                    start_import(ui, maintenance, window, app.data, Kind::LoadSetup);
                }
            }
            Some("OPEN THE FOLDER") => {
                let program = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
                match std::process::Command::new(program).arg(app.data).spawn() {
                    Ok(_) => sound.play(Effect::Open),
                    Err(error) => ui.toast(format!("{error:#}").to_uppercase(), false),
                }
            }
            _ => close(ui, sound),
        },
        _ => {}
    }
}

fn options_input(
    ui: &mut Ui,
    app: &mut App<'_>,
    input: Input,
    sound: &mut Sound,
    maintenance: &mut Maintenance,
    downloads: &mut Option<Receiver<Result<data_files::DownloadReport, String>>>,
    window: &Window,
) -> OptionOutcome {
    if ui.assistant.open {
        return assistant_input(ui, app, input, sound);
    }
    if ui.game_mods.is_some() {
        game_mods_input(ui, app, input, sound);
        return OptionOutcome::None;
    }
    if ui.my_data.is_some() {
        my_data_input(ui, app, input, sound, maintenance, window);
        return OptionOutcome::None;
    }
    let count = ui.options().len();
    let step = match input {
        Input::Move(offset) => {
            ui.option = (ui.option as isize + offset).rem_euclid(count as isize) as usize;
            sound.play(Effect::Move);
            return OptionOutcome::None;
        }
        Input::Back | Input::Options => {
            ui.mode = Mode::Browse;
            sound.play(Effect::Unfavorite);
            return OptionOutcome::None;
        }
        Input::Alphabet(direction) => direction,
        Input::Play | Input::Favorite => 1,
        _ => return OptionOutcome::None,
    };
    let connection = app.store.connection();
    let cycle = |key: &str, choices: &[&str], current: &str| {
        let position = choices.iter().position(|choice| *choice == current).unwrap_or(0) as isize;
        let next = choices[(position + step).rem_euclid(choices.len() as isize) as usize];
        let _ = settings::set(connection, Scope::Global, key, next, "selector");
    };
    let toggle = |key: &str, flag: bool| {
        let _ = settings::set(connection, Scope::Global, key, if flag { "off" } else { "on" }, "selector");
    };
    match ui.options().get(ui.option).map_or("", |item| item.label) {
        "THIS GAME'S MODS" if step > 0 => {
            if let Some((game, title)) = ui.mods_target.clone() {
                open_game_mods(ui, app, game, title);
                sound.play(Effect::Open);
            }
            return OptionOutcome::None;
        }
        "CONTROLS" => cycle(settings::PROFILE, &["auto", "keyboard", "arcade"], &ui.quick.profile.clone()),
        "FREE PLAY" => toggle(settings::FREEPLAY, ui.quick.freeplay),
        "SCREEN LOOK" => cycle(settings::EFFECT, &["crt", "crt-deluxe", "sharp", "smooth"], &ui.quick.effect.clone()),
        "TV MARGINS" => {
            let margin = (ui.quick.margin + step as i64).clamp(0, 10);
            let _ = settings::set(connection, Scope::Global, settings::MARGIN, &margin.to_string(), "selector");
        }
        "HOW TO PLAY" => toggle(settings::OVERLAY, ui.quick.overlay),
        "SAVE HI-SCORES" => toggle(settings::HISCORES, ui.quick.hiscores),
        "GAME VOLUME" => {
            let volume = (ui.quick.volume + step as i64 * 4).clamp(-32, 0);
            let _ = settings::set(connection, Scope::Global, settings::VOLUME, &volume.to_string(), "selector");
        }
        "MENU SOUNDS" => toggle(settings::SOUNDS, ui.quick.sounds),
        "MUSIC" => {
            let level = (ui.quick.music + step as i64).clamp(0, 8);
            let _ = settings::set(connection, Scope::Global, settings::MUSIC, &level.to_string(), "selector");
        }
        "AUTO PICTURES" => toggle(settings::SNAPSHOTS, ui.quick.snapshots),
        "DISPLAY" => return OptionOutcome::ToggleWindow,
        "SOUND OUT" => {
            let mut choices = vec!["auto".to_owned()];
            choices.extend(ui.sound_outputs.iter().map(|output| output.name.clone()));
            let current = choices.iter().position(|choice| choice.eq_ignore_ascii_case(&ui.quick.sound_output)).unwrap_or(0);
            let next = (current as i64 + step as i64).rem_euclid(choices.len() as i64) as usize;
            let _ = settings::set(connection, Scope::Global, settings::SOUND_OUTPUT, &choices[next], "selector");
            ui.sound_route_due = true;
        }
        "LANGUAGE" => cycle(settings::LANGUAGE, &["auto", "en", "fr", "es", "ja"], &ui.quick.language.clone()),
        "AI ASSISTANT" if step > 0 => {
            ui.assistant.open = true;
            ui.assistant.address = remote::address();
            ui.option = 0;
            sound.play(Effect::Open);
            return OptionOutcome::None;
        }
        "GET FREE GAMES" if step > 0 => {
            ui.mode = Mode::Browse;
            start_download(ui, downloads, app.data);
        }
        "ADD GAME FILES" if step > 0 => {
            ui.mode = Mode::Browse;
            start_import(ui, maintenance, window, app.data, Kind::Import);
        }
        "MY DATA" if step > 0 => {
            open_my_data(ui, app);
            sound.play(Effect::Open);
            return OptionOutcome::None;
        }
        "QUIT INSERT PIZZA" if step > 0 => return OptionOutcome::Quit,
        _ => {}
    }
    ui.quick = read_quick(app.store);
    sound.enabled = ui.quick.sounds;
    sound.play(Effect::List);
    OptionOutcome::Rebuild
}

#[allow(clippy::too_many_arguments)]
/// Read best scores in the background (all games with saved scores when
/// `games` is empty); the selector picks them up when ready.
fn read_records(app: &App<'_>, games: Vec<String>) -> Option<std::sync::mpsc::Receiver<Vec<(String, scores::Record)>>> {
    let mame = app.mame?.clone();
    if app.screenshot.is_some() {
        return None;
    }
    let data = app.data.to_path_buf();
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("pizza-records".into())
        .spawn(move || {
            let found = scores::read(&mame, &data, &games).unwrap_or_default();
            let best = found
                .iter()
                .filter_map(|(game, scores)| Some((game.clone(), scores.best()?)))
                .collect();
            let _ = send.send(best);
        })
        .ok()?;
    Some(receive)
}

fn play(
    ui: &mut Ui,
    app: &mut App<'_>,
    game: &Game,
    canvas: &mut WindowCanvas,
    painter: &mut Painter<'_>,
    events: &mut sdl3::EventPump,
    sound: &mut Sound,
) -> Result<()> {
    ui.mode = Mode::Playing;
    ui.playing = Some((game.short_title().to_owned(), ui.time));
    ui.say("IKUZO! GOOD LUCK!", 2, 4.0);
    sound.music.stop();
    sound.play(Effect::Coin);
    let started = Instant::now();
    let base = ui.time;
    let mut draw = |ui: &mut Ui, canvas: &mut WindowCanvas, painter: &mut Painter<'_>| -> Result<()> {
        ui.time = base + started.elapsed().as_secs_f32();
        let scale = present(canvas, ui.quick.margin)?;
        painter.begin(scale);
        scene::frame(painter, canvas, ui, app_view(app), false)?;
        canvas.present();
        Ok(())
    };
    // Let the GET READY screen and the coin sound play.
    while started.elapsed() < Duration::from_millis(700) {
        events.pump_events();
        draw(ui, canvas, painter)?;
        std::thread::sleep(Duration::from_millis(16));
    }
    let result = match app.mame {
        None => {
            // Demo library: pretend to play.
            while started.elapsed() < Duration::from_millis(2200) {
                events.pump_events();
                draw(ui, canvas, painter)?;
                std::thread::sleep(Duration::from_millis(16));
            }
            Ok(Duration::from_secs(2))
        }
        Some(mame) => {
            let launch = Launch::resolve(app.store.connection(), &game.name)?;
            if let Some(snapper) = app.snapper {
                snapper.pause();
            }
            // A copy of the game's files, in case the power goes mid-game.
            let _ = crate::guard::keep(app.data, &game.name);
            let _ = setup::mark_running(app.store.connection(), Some(&game.name));
            let labels = ui.labels.clone();
            let session = Session {
                game,
                launch: &launch,
                windowed: ui.windowed && !hardware::tiling(),
                screen: mame_screen(canvas.window()),
                labels: &labels,
                lang: ui.lang,
            };
            let result = std::thread::scope(|scope| {
                let handle = scope.spawn(|| mame.play(&session));
                while !handle.is_finished() {
                    events.pump_events();
                    // MAME is in front: keep this screen alive, slowly.
                    let _ = draw(ui, canvas, painter);
                    std::thread::sleep(Duration::from_millis(100));
                }
                handle.join().unwrap_or_else(|_| Err(anyhow::anyhow!("MAME stopped unexpectedly")))
            });
            if !crate::guard::check(app.data, &game.name).is_empty() {
                ui.toast(i18n::tr(ui.lang, "SOME GAME FILES WERE DAMAGED: REPAIRED"), false);
            }
            let _ = setup::mark_running(app.store.connection(), None);
            let _ = setup::keep_database(app.store.connection(), app.data);
            if let Some(snapper) = app.snapper {
                snapper.resume();
            }
            result
        }
    };
    // Whatever was pressed during the game is not meant for the menu.
    for _ in events.poll_iter() {}
    canvas.window_mut().raise();
    ui.mode = Mode::Browse;
    ui.playing = None;
    ui.idle_since = ui.time;
    ui.controls.remove(&game.name);
    painter.art_forget(&game.name);
    match result {
        Ok(played) => {
            app.store.record_launch(&game.name, true, played.as_secs(), "")?;
            lighten_if_slow(ui, app, &game.name, &game.short_title());
            app.store.mark_played(&game.name)?;
            ui.saved = app.store.load()?;
            ui.say("OKAERI! WELCOME BACK!", 2, 3.0);
        }
        Err(error) => {
            let message = format!("{error:#}");
            app.store.record_launch(&game.name, false, 0, &message)?;
            ui.toast(i18n::trf(ui.lang, "OOPS! {} DID NOT START", game.short_title().to_uppercase()), false);
            ui.say("GOMEN... ASK THE ASSISTANT?", 3, 5.0);
        }
    }
    if ui.shelf == Shelf::Recent {
        ui.rebuild(&app.library.games);
    }
    Ok(())
}

fn app_view<'b>(app: &'b App<'_>) -> &'b App<'b> {
    // App is covariant in its lifetime: a shorter borrow is fine for drawing.
    app
}
