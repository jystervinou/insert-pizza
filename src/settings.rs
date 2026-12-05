//! Insert Pizza's own settings.
//!
//! One validated model is shared by the selector, the MAME launcher and the
//! MCP server, so a change made by an assistant behaves exactly like a change
//! made from the options screen. Values resolve as
//! `per-game override > global setting > built-in default`, and every change
//! is journaled so it can be undone.

use anyhow::{Context, Result, bail, ensure};
use rusqlite::{Connection, OptionalExtension, params};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope<'a> {
    Global,
    Game(&'a str),
}

impl Scope<'_> {
    fn column(self) -> String {
        match self {
            Scope::Global => "global".into(),
            Scope::Game(name) => format!("game:{name}"),
        }
    }

    pub fn describe(self) -> String {
        match self {
            Scope::Global => "all games".into(),
            Scope::Game(name) => name.into(),
        }
    }
}

pub enum Kind {
    Choice(&'static [&'static str]),
    Switch,
    Range(i64, i64),
    /// Free text, up to this many characters.
    Text(usize),
}

pub struct Spec {
    pub key: &'static str,
    pub kind: Kind,
    pub per_game: bool,
    pub summary: &'static str,
}

pub const PROFILE: &str = "controls.profile";
pub const FREEPLAY: &str = "play.freeplay";
pub const HISCORES: &str = "play.hiscores";
pub const OVERLAY: &str = "play.controls_overlay";
pub const EFFECT: &str = "video.effect";
pub const VOLUME: &str = "audio.volume";
pub const SOUNDS: &str = "ui.sounds";
pub const SNAPSHOTS: &str = "ui.auto_screenshots";
pub const MARGIN: &str = "video.margin";
pub const MUSIC: &str = "ui.music";
pub const LANGUAGE: &str = "ui.language";
pub const MAME_MENUS: &str = "play.mame_menus";
pub const SOUND_OUTPUT: &str = "audio.output";

pub const SPECS: &[Spec] = &[
    Spec {
        key: PROFILE,
        kind: Kind::Choice(&["auto", "keyboard", "arcade"]),
        per_game: true,
        summary: "Keyboard layout. 'auto' (default) = 'arcade' when an arcade stick keyboard encoder (X-Arcade Tankstick, I-PAC...) is plugged in or on a dedicated cabinet (a Raspberry Pi, or Linux with no desktop), otherwise 'keyboard' (Macs, Windows PCs and Linux desktops such as Omarchy). 'keyboard' = laptop friendly: arrows move, Z X C / A S D are buttons 1-6, Enter starts, Esc quits. 'arcade' = MAME's classic keys (Ctrl, Alt, Space, Shift...), which is what an X-Arcade Tankstick in keyboard mode sends. Gamepads work in both.",
    },
    Spec {
        key: FREEPLAY,
        kind: Kind::Switch,
        per_game: true,
        summary: "Free play: pressing START inserts a coin first, so one press starts a game.",
    },
    Spec {
        key: HISCORES,
        kind: Kind::Switch,
        per_game: true,
        summary: "Save high score tables between sessions with MAME's hiscore plugin.",
    },
    Spec {
        key: OVERLAY,
        kind: Kind::Switch,
        per_game: true,
        summary: "Show the game's controls on screen for a few seconds when it starts.",
    },
    Spec {
        key: EFFECT,
        kind: Kind::Choice(&["crt", "crt-deluxe", "sharp", "smooth"]),
        per_game: true,
        summary: "Screen look in game. 'crt' = curved tube with scanlines and shadow mask (bgfx crt-geom), 'crt-deluxe' = the same with phosphor glow and glass reflections, 'sharp' = crisp square pixels, 'smooth' = bilinear filtering. Shader sliders can be tuned live in MAME's Tab menu.",
    },
    Spec {
        key: VOLUME,
        kind: Kind::Range(-32, 0),
        per_game: true,
        summary: "Game sound attenuation in dB. 0 is full volume, -32 is silent.",
    },
    Spec {
        key: MARGIN,
        kind: Kind::Range(0, 10),
        per_game: false,
        summary: "Screen margin in percent, for TVs that crop the picture edges (overscan). Applies to the selector and to games. 0 when the TV shows the whole picture ('Just Scan', 'Screen Fit' or 'PC' mode).",
    },
    Spec {
        key: SOUNDS,
        kind: Kind::Switch,
        per_game: false,
        summary: "Arcade sound effects in the game selector.",
    },
    Spec {
        key: MAME_MENUS,
        kind: Kind::Switch,
        per_game: true,
        summary: "MAME's own menus and hotkeys in game (Tab menu, on-screen sliders, reset, save states, fast forward, partial UI mode). Off (default): locked, so a stray button can never open a menu nobody knows how to leave; Esc (quit, with confirmation), pause and screenshot keep working. Turn on only for an advanced user who wants MAME's menus.",
    },
    Spec {
        key: MUSIC,
        kind: Kind::Range(0, 8),
        per_game: false,
        summary: "Volume of the chiptune music in the game selector: 0 = off, 8 = loud. Starts quiet (2). It stops while a game runs and when the window is not in front.",
    },
    Spec {
        key: LANGUAGE,
        kind: Kind::Choice(&["auto", "en", "fr", "es", "ja"]),
        per_game: false,
        summary: "Selector language. 'auto' (default) follows the computer's language; en = English, fr = Français, es = Español, ja = 日本語.",
    },
    Spec {
        key: SOUND_OUTPUT,
        kind: Kind::Text(80),
        per_game: false,
        summary: "Where the sound goes (games, menu sounds, voice lines). 'auto' (default): to the TV's speakers while the arcade is fullscreen on a TV or screen with sound (HDMI, DisplayPort), otherwise this computer's own output, untouched. Or the name of a sound output of this computer, as in its sound settings, like 'LG TV SSCR2' or 'MacBook Pro Speakers'. Insert Pizza switches the computer's output while it runs and puts the owner's own choice back when it leaves fullscreen or quits.",
    },
    Spec {
        key: SNAPSHOTS,
        kind: Kind::Switch,
        per_game: false,
        summary: "Capture a screenshot of each game automatically, in the background, when it has no artwork.",
    },
];

pub const INPUT_PREFIX: &str = "input.";

pub fn spec(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.key == key)
}

pub fn default_value(key: &str) -> Option<&'static str> {
    Some(match key {
        PROFILE | LANGUAGE | SOUND_OUTPUT => "auto",
        EFFECT if cfg!(any(target_os = "macos", windows)) => "crt",
        EFFECT => "sharp",
        VOLUME | MARGIN => "0",
        FREEPLAY | HISCORES | OVERLAY | SOUNDS | SNAPSHOTS => "on",
        MUSIC => "2",
        MAME_MENUS => "off",
        _ => return None,
    })
}

/// Validate a value for a key and return its canonical spelling.
pub fn normalize(key: &str, value: &str) -> Result<String> {
    let value = value.trim();
    if let Some(port) = key.strip_prefix(INPUT_PREFIX) {
        validate_port(port)?;
        return normalize_sequence(value);
    }
    let spec = spec(key).with_context(|| format!("Unknown setting {key:?}. {}", known_keys()))?;
    match spec.kind {
        Kind::Choice(choices) => {
            let lower = value.to_ascii_lowercase();
            ensure!(
                choices.contains(&lower.as_str()),
                "{key} must be one of {}",
                choices.join(", ")
            );
            Ok(lower)
        }
        Kind::Switch => match value.to_ascii_lowercase().as_str() {
            "on" | "true" | "yes" | "1" | "enabled" => Ok("on".into()),
            "off" | "false" | "no" | "0" | "disabled" => Ok("off".into()),
            _ => bail!("{key} must be on or off"),
        },
        Kind::Text(longest) => {
            ensure!(!value.is_empty() && value.chars().count() <= longest, "{key}: 1 to {longest} characters");
            ensure!(!value.chars().any(char::is_control), "{key}: plain text");
            Ok(if value.eq_ignore_ascii_case("auto") { "auto".into() } else { value.to_owned() })
        }
        Kind::Range(low, high) => {
            let number: i64 = value
                .parse()
                .with_context(|| format!("{key} must be a whole number"))?;
            ensure!(
                (low..=high).contains(&number),
                "{key} must be between {low} and {high}"
            );
            Ok(number.to_string())
        }
    }
}

fn known_keys() -> String {
    let mut keys: Vec<_> = SPECS.iter().map(|spec| spec.key).collect();
    keys.push("input.<PORT>[.increment|.decrement]");
    format!("Known settings: {}", keys.join(", "))
}

/// `P1_BUTTON1`, `START1`, `COIN2`, optionally followed by `.increment` or
/// `.decrement` for analog controls.
/// Menu music level 0..=8 (older setups stored on/off).
pub fn music_level(value: &str) -> i64 {
    match value {
        "on" => 2,
        "off" => 0,
        value => value.parse::<i64>().unwrap_or(2).clamp(0, 8),
    }
}

pub fn validate_port(port: &str) -> Result<()> {
    let (token, kind) = port.split_once('.').unwrap_or((port, "standard"));
    ensure!(
        matches!(kind, "standard" | "increment" | "decrement"),
        "Input sequence type must be increment or decrement"
    );
    let good = !token.is_empty()
        && token.len() <= 40
        && token
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_')
        && (token.starts_with('P') && token.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
            || token.starts_with("START")
            || token.starts_with("COIN")
            || token.starts_with("SERVICE")
            || token == "TILT");
    ensure!(
        good,
        "{port:?} is not a MAME input port such as P1_BUTTON1, P2_JOYSTICK_UP, START1 or COIN1"
    );
    Ok(())
}

/// Accepts MAME input sequence tokens: `KEYCODE_V OR JOYCODE_1_BUTTON3`.
pub fn normalize_sequence(value: &str) -> Result<String> {
    let tokens: Vec<String> = value
        .split_whitespace()
        .map(str::to_ascii_uppercase)
        .collect();
    ensure!(!tokens.is_empty(), "An input sequence needs at least one code, or NONE");
    if tokens == ["NONE"] {
        return Ok("NONE".into());
    }
    let mut expect_code = true;
    for token in &tokens {
        let is_code = ["KEYCODE_", "JOYCODE_", "MOUSECODE_", "GUNCODE_"]
            .iter()
            .any(|prefix| token.starts_with(prefix))
            && token
                .bytes()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_');
        if expect_code {
            ensure!(
                is_code,
                "Expected an input code like KEYCODE_Z or JOYCODE_1_BUTTON1, found {token}"
            );
            expect_code = false;
        } else if token == "OR" || token == "NOT" {
            expect_code = true;
        } else {
            ensure!(is_code, "Unexpected {token} in input sequence");
        }
    }
    ensure!(!expect_code, "An input sequence cannot end with OR or NOT");
    Ok(tokens.join(" "))
}

pub fn create_tables(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS settings (
            scope TEXT NOT NULL,
            key TEXT NOT NULL,
            value TEXT NOT NULL,
            PRIMARY KEY (scope, key)
        );
        CREATE TABLE IF NOT EXISTS settings_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            at TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
            scope TEXT NOT NULL,
            key TEXT NOT NULL,
            old TEXT,
            new TEXT,
            origin TEXT NOT NULL
        );",
    )?;
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    pub key: String,
    pub value: String,
    /// "default", "global" or "game".
    pub source: &'static str,
}

#[derive(Debug)]
pub struct Change {
    pub scope: String,
    pub key: String,
    pub old: Option<String>,
    pub new: Option<String>,
}

fn stored(connection: &Connection, scope: Scope<'_>, key: &str) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT value FROM settings WHERE scope = ?1 AND key = ?2",
            params![scope.column(), key],
            |row| row.get(0),
        )
        .optional()?)
}

fn overrides(connection: &Connection, scope: Scope<'_>) -> Result<Vec<(String, String)>> {
    let mut query =
        connection.prepare("SELECT key, value FROM settings WHERE scope = ?1 ORDER BY key")?;
    let rows = query
        .query_map([scope.column()], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn get(connection: &Connection, game: Option<&str>, key: &str) -> Result<Value> {
    if let Some(game) = game {
        if let Some(value) = stored(connection, Scope::Game(game), key)? {
            return Ok(Value {
                key: key.into(),
                value,
                source: "game",
            });
        }
    }
    if let Some(value) = stored(connection, Scope::Global, key)? {
        return Ok(Value {
            key: key.into(),
            value,
            source: "global",
        });
    }
    let value = default_value(key).with_context(|| format!("No default for {key}"))?;
    Ok(Value {
        key: key.into(),
        value: value.into(),
        source: "default",
    })
}

pub fn switch(connection: &Connection, game: Option<&str>, key: &str) -> bool {
    get(connection, game, key).is_ok_and(|value| value.value == "on")
}

/// Every known setting plus input overrides, resolved for one game or globally.
pub fn effective(connection: &Connection, game: Option<&str>) -> Result<Vec<Value>> {
    let mut values = Vec::new();
    for spec in SPECS {
        if game.is_some() && !spec.per_game {
            continue;
        }
        values.push(get(connection, game, spec.key)?);
    }
    let mut inputs: Vec<Value> = overrides(connection, Scope::Global)?
        .into_iter()
        .filter(|(key, _)| key.starts_with(INPUT_PREFIX))
        .map(|(key, value)| Value {
            key,
            value,
            source: "global",
        })
        .collect();
    if let Some(game) = game {
        for (key, value) in overrides(connection, Scope::Game(game))? {
            if key.starts_with(INPUT_PREFIX) {
                inputs.retain(|existing| existing.key != key);
                inputs.push(Value {
                    key,
                    value,
                    source: "game",
                });
            }
        }
    }
    inputs.sort_by(|a, b| a.key.cmp(&b.key));
    values.extend(inputs);
    Ok(values)
}

pub fn set(
    connection: &Connection,
    scope: Scope<'_>,
    key: &str,
    value: &str,
    origin: &str,
) -> Result<Change> {
    if let Scope::Game(name) = scope {
        ensure!(crate::mame::valid_name(name), "Invalid game short name {name:?}");
        if let Some(spec) = spec(key) {
            ensure!(spec.per_game, "{key} applies to all games and has no per-game override");
        }
    }
    let value = normalize(key, value)?;
    let old = stored(connection, scope, key)?;
    let transaction = connection.unchecked_transaction()?;
    transaction.execute(
        "INSERT INTO settings VALUES (?1, ?2, ?3)
         ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value",
        params![scope.column(), key, value],
    )?;
    transaction.execute(
        "INSERT INTO settings_log (scope, key, old, new, origin) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![scope.column(), key, old, value, origin],
    )?;
    transaction.commit()?;
    Ok(Change {
        scope: scope.column(),
        key: key.into(),
        old,
        new: Some(value),
    })
}

pub fn reset(connection: &Connection, scope: Scope<'_>, key: &str, origin: &str) -> Result<Change> {
    let old = stored(connection, scope, key)?;
    let transaction = connection.unchecked_transaction()?;
    if old.is_some() {
        transaction.execute(
            "DELETE FROM settings WHERE scope = ?1 AND key = ?2",
            params![scope.column(), key],
        )?;
        transaction.execute(
            "INSERT INTO settings_log (scope, key, old, new, origin) VALUES (?1, ?2, ?3, NULL, ?4)",
            params![scope.column(), key, old, origin],
        )?;
    }
    transaction.commit()?;
    Ok(Change {
        scope: scope.column(),
        key: key.into(),
        old,
        new: None,
    })
}

/// Revert the most recent change and drop it from the journal.
pub fn undo(connection: &Connection) -> Result<Option<Change>> {
    let Some((id, scope, key, old, new)) = connection
        .query_row(
            "SELECT id, scope, key, old, new FROM settings_log ORDER BY id DESC LIMIT 1",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                ))
            },
        )
        .optional()?
    else {
        return Ok(None);
    };
    let transaction = connection.unchecked_transaction()?;
    match &old {
        Some(value) => transaction.execute(
            "INSERT INTO settings VALUES (?1, ?2, ?3)
             ON CONFLICT(scope, key) DO UPDATE SET value = excluded.value",
            params![scope, key, value],
        )?,
        None => transaction.execute(
            "DELETE FROM settings WHERE scope = ?1 AND key = ?2",
            params![scope, key],
        )?,
    };
    transaction.execute("DELETE FROM settings_log WHERE id = ?1", [id])?;
    transaction.commit()?;
    Ok(Some(Change {
        scope,
        key,
        old: new,
        new: old,
    }))
}

pub fn history(connection: &Connection, limit: usize) -> Result<Vec<(String, String, String, Option<String>, Option<String>, String)>> {
    let mut query = connection.prepare(
        "SELECT at, scope, key, old, new, origin FROM settings_log ORDER BY id DESC LIMIT ?1",
    )?;
    let rows = query
        .query_map([limit as i64], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Games that have at least one per-game override.
pub fn customized_games(connection: &Connection) -> Result<Vec<String>> {
    let mut query = connection.prepare(
        "SELECT DISTINCT substr(scope, 6) FROM settings WHERE scope LIKE 'game:%' ORDER BY 1",
    )?;
    let rows = query
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    Keyboard,
    Arcade,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Crt,
    CrtDeluxe,
    Sharp,
    Smooth,
}

/// Arcade panel keys when an arcade keyboard encoder was seen by the selector
/// (stored in kv 'arcade_encoder') or on a dedicated cabinet; laptop keys
/// otherwise, Linux desktops included.
pub fn automatic_profile(connection: &Connection) -> Profile {
    let encoder: Option<String> = connection
        .query_row("SELECT value FROM kv WHERE key = 'arcade_encoder'", [], |row| row.get(0))
        .ok();
    if encoder.is_some_and(|name| !name.is_empty()) || crate::hardware::cabinet() {
        Profile::Arcade
    } else {
        Profile::Keyboard
    }
}

/// Everything the MAME launcher needs for one game.
#[derive(Clone, Debug)]
pub struct Launch {
    pub profile: Profile,
    pub freeplay: bool,
    pub hiscores: bool,
    pub overlay: bool,
    pub effect: Effect,
    pub volume: i64,
    pub margin: i64,
    /// MAME's own menus and hotkeys stay reachable in game.
    pub menus: bool,
    /// (port token, sequence type, sequence)
    pub inputs: Vec<(String, String, String)>,
    /// The owner's mods for this game that are switched on.
    pub mods: Vec<crate::mods::Mod>,
}

impl Launch {
    pub fn resolve(connection: &Connection, game: &str) -> Result<Self> {
        let value = |key| get(connection, Some(game), key).map(|value| value.value);
        let inputs = effective(connection, Some(game))?
            .into_iter()
            .filter_map(|value| {
                let port = value.key.strip_prefix(INPUT_PREFIX)?.to_owned();
                let (token, kind) = port
                    .split_once('.')
                    .map(|(token, kind)| (token.to_owned(), kind.to_owned()))
                    .unwrap_or((port, "standard".into()));
                Some((token, kind, value.value))
            })
            .collect();
        Ok(Self {
            profile: match value(PROFILE)?.as_str() {
                "arcade" => Profile::Arcade,
                "keyboard" => Profile::Keyboard,
                _ => automatic_profile(connection),
            },
            freeplay: value(FREEPLAY)? == "on",
            hiscores: value(HISCORES)? == "on",
            overlay: value(OVERLAY)? == "on",
            effect: match value(EFFECT)?.as_str() {
                "crt" => Effect::Crt,
                "crt-deluxe" => Effect::CrtDeluxe,
                "smooth" => Effect::Smooth,
                _ => Effect::Sharp,
            },
            volume: value(VOLUME)?.parse().unwrap_or(0),
            margin: value(MARGIN)?.parse().unwrap_or(0),
            menus: value(MAME_MENUS)? == "on",
            inputs,
            mods: crate::mods::enabled(connection, game).unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Result<Connection> {
        let connection = Connection::open_in_memory()?;
        create_tables(&connection)?;
        Ok(connection)
    }

    #[test]
    fn game_overrides_win_and_undo_restores() -> Result<()> {
        let db = database()?;
        assert_eq!(get(&db, Some("sf2"), FREEPLAY)?.source, "default");
        set(&db, Scope::Global, FREEPLAY, "false", "test")?;
        set(&db, Scope::Game("sf2"), FREEPLAY, "YES", "test")?;
        let value = get(&db, Some("sf2"), FREEPLAY)?;
        assert_eq!((value.value.as_str(), value.source), ("on", "game"));
        assert_eq!(get(&db, Some("pong"), FREEPLAY)?.value, "off");
        undo(&db)?;
        assert_eq!(get(&db, Some("sf2"), FREEPLAY)?.source, "global");
        undo(&db)?;
        assert_eq!(get(&db, Some("sf2"), FREEPLAY)?.source, "default");
        assert!(undo(&db)?.is_none());
        Ok(())
    }

    #[test]
    fn rejects_bad_values_and_keys() -> Result<()> {
        let db = database()?;
        assert!(set(&db, Scope::Global, EFFECT, "vaporwave", "test").is_err());
        assert!(set(&db, Scope::Global, VOLUME, "12", "test").is_err());
        assert!(set(&db, Scope::Global, "video.nope", "on", "test").is_err());
        assert!(set(&db, Scope::Game("pong"), SOUNDS, "off", "test").is_err());
        assert!(set(&db, Scope::Game("../x"), FREEPLAY, "on", "test").is_err());
        assert!(set(&db, Scope::Global, "input.P1_BUTTON1", "rm -rf", "test").is_err());
        assert!(set(&db, Scope::Global, "input.UI_CANCEL", "KEYCODE_Q", "test").is_err());
        Ok(())
    }

    #[test]
    fn input_overrides_resolve_per_game() -> Result<()> {
        let db = database()?;
        set(
            &db,
            Scope::Game("sf2"),
            "input.P1_BUTTON4",
            "keycode_v  or JOYCODE_1_BUTTON4",
            "test",
        )?;
        set(&db, Scope::Global, "input.P1_PEDAL.increment", "KEYCODE_UP", "test")?;
        let launch = Launch::resolve(&db, "sf2")?;
        assert_eq!(
            launch.inputs,
            [
                ("P1_BUTTON4".into(), "standard".into(), "KEYCODE_V OR JOYCODE_1_BUTTON4".into()),
                ("P1_PEDAL".into(), "increment".into(), "KEYCODE_UP".into()),
            ]
        );
        assert_eq!(Launch::resolve(&db, "pong")?.inputs.len(), 1);
        Ok(())
    }
}
