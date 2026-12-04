//! Keyboard and gamepad meaning in the selector, and key labels for the
//! owner's keyboard layout.
//!
//! Arrows, Enter and the arcade panel are read by physical position
//! (scancodes) like MAME does, so a Tankstick in keyboard mode works whatever
//! the computer's layout. Letter shortcuts on a laptop (F favorite, S search,
//! R roulette, O options) follow the letter printed on the key, so they are
//! right on QWERTY, AZERTY, QWERTZ, Dvorak, Colemak or JIS keyboards. Labels
//! shown on screen come from the active layout: the key MAME calls KEYCODE_Z
//! is labelled "W" on a French keyboard.

use sdl3::{
    gamepad::{Button, ButtonLabel, Gamepad},
    keyboard::{Keycode, Mod, Scancode},
};

/// The names printed on the face buttons of the gamepad last used, so the
/// screen says "B" on a Switch-style pad and "CROSS" on a PlayStation one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadFace {
    pub play: &'static str,
    pub fave: &'static str,
    pub find: &'static str,
}

impl PadFace {
    pub fn of(pad: &Gamepad) -> PadFace {
        PadFace {
            play: pad_label(pad, Button::South),
            fave: pad_label(pad, Button::West),
            find: pad_label(pad, Button::North),
        }
    }
}

fn pad_label(pad: &Gamepad, button: Button) -> &'static str {
    match pad.button_label_for_gamepad_type(button) {
        ButtonLabel::A => "A",
        ButtonLabel::B => "B",
        ButtonLabel::X => "X",
        ButtonLabel::Y => "Y",
        ButtonLabel::Cross => "CROSS",
        ButtonLabel::Circle => "CIRCLE",
        ButtonLabel::Square => "SQUARE",
        ButtonLabel::Triangle => "TRIANGLE",
        // Unknown pads: the Xbox names, the most common layout.
        ButtonLabel::Unknown => match button {
            Button::South => "A",
            Button::West => "X",
            Button::North => "Y",
            _ => "B",
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Move(isize),
    Page(isize),
    Edge(bool),
    Alphabet(isize),
    ChangeView(isize),
    Play,
    Favorite,
    Options,
    Search,
    Random,
    /// Search: turn the letter wheel.
    Wheel(isize),
    /// Search: add the wheel's letter.
    Letter,
    /// Search: remove the last letter.
    Delete,
    AddGames,
    OpenRomFolder,
    FreeGames,
    Rescan,
    Back,
    /// The selected game's mods (Options > THIS GAME'S MODS).
    Mods,
}

/// Menu meaning of a key. With an arcade panel, player 2's stick and buttons
/// (R F D G, A S Q W) navigate too; on a laptop, letters are mnemonics.
pub fn keyboard(scancode: Scancode, keycode: Option<Keycode>, repeat: bool, arcade: bool) -> Option<Input> {
    use Scancode as S;
    let moves = match scancode {
        S::Up => Some(Input::Move(-1)),
        S::Down => Some(Input::Move(1)),
        S::PageUp => Some(Input::Page(-1)),
        S::PageDown => Some(Input::Page(1)),
        S::Home => Some(Input::Edge(false)),
        S::End => Some(Input::Edge(true)),
        S::Left => Some(Input::Alphabet(-1)),
        S::Right => Some(Input::Alphabet(1)),
        S::R if arcade => Some(Input::Move(-1)),
        S::F if arcade => Some(Input::Move(1)),
        S::D if arcade => Some(Input::Alphabet(-1)),
        S::G if arcade => Some(Input::Alphabet(1)),
        _ => None,
    };
    if moves.is_some() || repeat {
        return moves;
    }
    // Each arcade button means the same in the menu in both profiles:
    // 1 plays, 2 favorites, 3 changes list, 4 searches, coin spins the
    // roulette, P2 start opens the options.
    let common = match scancode {
        S::Return | S::KpEnter | S::_1 | S::LCtrl => Some(Input::Play),
        S::LAlt => Some(Input::Favorite),
        S::Tab | S::Space => Some(Input::ChangeView(1)),
        S::LShift | S::Slash => Some(Input::Search),
        S::_5 | S::_6 => Some(Input::Random),
        S::_2 | S::F1 => Some(Input::Options),
        S::F2 => Some(Input::AddGames),
        S::F3 => Some(Input::OpenRomFolder),
        S::F5 => Some(Input::Rescan),
        S::F6 => Some(Input::FreeGames),
        S::Escape | S::Backspace => Some(Input::Back),
        _ => None,
    };
    if common.is_some() {
        return common;
    }
    if arcade {
        match scancode {
            S::A => Some(Input::Play),
            S::S => Some(Input::Favorite),
            S::Q => Some(Input::ChangeView(1)),
            S::W => Some(Input::Search),
            _ => None,
        }
    } else {
        // Mnemonics: the letter printed on the key, whatever the layout.
        match keycode? {
            Keycode::F | Keycode::X => Some(Input::Favorite),
            Keycode::C => Some(Input::ChangeView(1)),
            Keycode::S => Some(Input::Search),
            Keycode::R => Some(Input::Random),
            Keycode::O => Some(Input::Options),
            Keycode::M => Some(Input::Mods),
            _ => None,
        }
    }
}

pub fn gamepad(button: Button) -> Option<Input> {
    match button {
        Button::DPadUp => Some(Input::Move(-1)),
        Button::DPadDown => Some(Input::Move(1)),
        Button::DPadLeft => Some(Input::Alphabet(-1)),
        Button::DPadRight => Some(Input::Alphabet(1)),
        Button::South | Button::Start => Some(Input::Play),
        Button::West => Some(Input::Favorite),
        Button::North => Some(Input::Search),
        // Select is the coin button in MAME's gamepad mapping.
        Button::Back => Some(Input::Random),
        Button::Guide | Button::LeftStick | Button::RightStick => Some(Input::Options),
        Button::LeftShoulder => Some(Input::ChangeView(-1)),
        Button::RightShoulder => Some(Input::ChangeView(1)),
        Button::East => Some(Input::Back),
        _ => None,
    }
}

/// MAME keyboard tokens and the physical key behind each.
const TOKENS: &[(&str, Scancode)] = &[
    ("KEYCODE_A", Scancode::A),
    ("KEYCODE_B", Scancode::B),
    ("KEYCODE_C", Scancode::C),
    ("KEYCODE_D", Scancode::D),
    ("KEYCODE_E", Scancode::E),
    ("KEYCODE_F", Scancode::F),
    ("KEYCODE_G", Scancode::G),
    ("KEYCODE_H", Scancode::H),
    ("KEYCODE_I", Scancode::I),
    ("KEYCODE_J", Scancode::J),
    ("KEYCODE_K", Scancode::K),
    ("KEYCODE_L", Scancode::L),
    ("KEYCODE_M", Scancode::M),
    ("KEYCODE_N", Scancode::N),
    ("KEYCODE_O", Scancode::O),
    ("KEYCODE_P", Scancode::P),
    ("KEYCODE_Q", Scancode::Q),
    ("KEYCODE_R", Scancode::R),
    ("KEYCODE_S", Scancode::S),
    ("KEYCODE_T", Scancode::T),
    ("KEYCODE_U", Scancode::U),
    ("KEYCODE_V", Scancode::V),
    ("KEYCODE_W", Scancode::W),
    ("KEYCODE_X", Scancode::X),
    ("KEYCODE_Y", Scancode::Y),
    ("KEYCODE_Z", Scancode::Z),
    ("KEYCODE_COMMA", Scancode::Comma),
    ("KEYCODE_STOP", Scancode::Period),
    ("KEYCODE_SLASH", Scancode::Slash),
    ("KEYCODE_COLON", Scancode::Semicolon),
    ("KEYCODE_QUOTE", Scancode::Apostrophe),
    ("KEYCODE_OPENBRACE", Scancode::LeftBracket),
    ("KEYCODE_CLOSEBRACE", Scancode::RightBracket),
    ("KEYCODE_MINUS", Scancode::Minus),
    ("KEYCODE_EQUALS", Scancode::Equals),
    ("KEYCODE_BACKSLASH", Scancode::Backslash),
];

const FIXED: &[(&str, &str)] = &[
    ("KEYCODE_UP", "UP"),
    ("KEYCODE_DOWN", "DOWN"),
    ("KEYCODE_LEFT", "LEFT"),
    ("KEYCODE_RIGHT", "RIGHT"),
    ("KEYCODE_ENTER", "ENTER"),
    ("KEYCODE_ESC", "ESC"),
    ("KEYCODE_SPACE", "SPACE"),
    ("KEYCODE_TAB", "TAB"),
    ("KEYCODE_LSHIFT", "SHIFT"),
    ("KEYCODE_RSHIFT", "R-SHIFT"),
    ("KEYCODE_LCONTROL", "CTRL"),
    ("KEYCODE_RCONTROL", "R-CTRL"),
    ("KEYCODE_BACKSPACE", "BACKSPACE"),
    ("KEYCODE_F1", "F1"),
    ("KEYCODE_F2", "F2"),
    ("KEYCODE_F3", "F3"),
    ("KEYCODE_F4", "F4"),
    ("KEYCODE_F5", "F5"),
    ("KEYCODE_F6", "F6"),
    ("KEYCODE_F7", "F7"),
    ("KEYCODE_F8", "F8"),
    ("KEYCODE_F9", "F9"),
    ("KEYCODE_F10", "F10"),
    ("KEYCODE_F11", "F11"),
    ("KEYCODE_F12", "F12"),
];

/// Labels for MAME keyboard tokens on the active keyboard layout. Needs the
/// SDL video subsystem.
pub fn labels() -> Vec<(String, String)> {
    let mut labels: Vec<(String, String)> = FIXED
        .iter()
        .map(|(token, label)| ((*token).into(), (*label).into()))
        .collect();
    labels.push((
        "KEYCODE_LALT".into(),
        if cfg!(target_os = "macos") { "OPTION" } else { "ALT" }.into(),
    ));
    for digit in 0..=9 {
        // Digits are printed on the key even when the layout needs Shift (AZERTY).
        labels.push((format!("KEYCODE_{digit}"), digit.to_string()));
    }
    for (token, scancode) in TOKENS {
        let fallback = token.trim_start_matches("KEYCODE_").to_owned();
        let label = Keycode::from_scancode(*scancode, Mod::NOMOD, false)
            .map(|key| key.name().to_uppercase())
            .filter(|name| !name.is_empty() && name.chars().count() <= 3)
            .unwrap_or(fallback);
        labels.push(((*token).into(), label));
    }
    labels
}

/// Label of the physical key for a MAME token, from `labels()`.
pub fn label<'a>(labels: &'a [(String, String)], token: &'a str) -> &'a str {
    labels
        .iter()
        .find(|(name, _)| name == token)
        .map_or(token.trim_start_matches("KEYCODE_"), |(_, label)| label)
}
