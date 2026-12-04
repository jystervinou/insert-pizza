//! Find a game among hundreds from a few letters, typed on a keyboard or
//! entered with a joystick like high-score initials.
//!
//! Letters must appear in order in the title or the MAME short name. Matches
//! at word starts ("SF" for Street Fighter), in the short name ("sf2") and
//! consecutive letters rank first.

use crate::mame::Game;

/// Characters offered by the joystick letter wheel.
pub const WHEEL: &[char] = &[
    'A', 'B', 'C', 'D', 'E', 'F', 'G', 'H', 'I', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R',
    'S', 'T', 'U', 'V', 'W', 'X', 'Y', 'Z', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
];

pub const MAX_LENGTH: usize = 12;

/// Normalize typed text to what the search accepts.
pub fn clean(text: &str) -> String {
    text.chars()
        .filter_map(|c| {
            let c = fold(c);
            (c.is_ascii_alphanumeric()).then(|| c.to_ascii_uppercase())
        })
        .collect()
}

fn fold(c: char) -> char {
    match c {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'À' | 'Á' | 'Â' | 'Ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' | 'Î' | 'Ï' => 'i',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' | 'Ô' | 'Ö' => 'o',
        'û' | 'ü' | 'ú' | 'ù' | 'Û' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        other => other,
    }
}

/// Score of `query` (uppercase letters and digits) in `text`, None when the
/// letters do not all appear in order.
fn score_in(query: &[char], text: &str) -> Option<i32> {
    let chars: Vec<char> = text.chars().map(|c| fold(c).to_ascii_uppercase()).collect();
    let mut score = 0;
    let mut position = 0;
    let mut previous: Option<usize> = None;
    for &wanted in query {
        let found = (position..chars.len()).find(|&index| chars[index] == wanted)?;
        // Prefer a later word start over a mid-word hit, when one exists.
        let start = (found..chars.len()).find(|&index| {
            chars[index] == wanted && (index == 0 || !chars[index - 1].is_ascii_alphanumeric())
        });
        let index = match (previous, start) {
            (Some(previous), _) if found == previous + 1 => found,
            (_, Some(start)) => start,
            _ => found,
        };
        let word_start = index == 0 || !chars[index - 1].is_ascii_alphanumeric();
        score += 10;
        if word_start {
            score += 25;
        }
        if previous.is_some_and(|previous| index == previous + 1) {
            score += 15;
        }
        if index == 0 {
            score += 20;
        }
        score -= (index.saturating_sub(position)) as i32;
        previous = Some(index);
        position = index + 1;
    }
    Some(score)
}

pub fn score(query: &str, game: &Game) -> Option<i32> {
    let query: Vec<char> = query.chars().collect();
    if query.is_empty() {
        return Some(0);
    }
    let title = score_in(&query, game.short_title());
    let name = score_in(&query, &game.name).map(|score| {
        // An exact short name ("sf2") is what the player meant.
        let exact = game.name.eq_ignore_ascii_case(&query.iter().collect::<String>());
        score + if exact { 200 } else { 0 }
    });
    let best = title.max(name)?;
    // Parents before clones, shorter titles before long ones.
    Some(best * 4 - i32::from(!game.parent.is_empty()) * 6 - game.short_title().len().min(40) as i32 / 4)
}

/// Indices of matching games, best first.
pub fn find(query: &str, games: &[Game]) -> Vec<usize> {
    let mut hits: Vec<(i32, usize)> = games
        .iter()
        .enumerate()
        .filter_map(|(index, game)| Some((score(query, game)?, index)))
        .collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    hits.into_iter().map(|(_, index)| index).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(name: &str, title: &str, parent: &str) -> Game {
        Game {
            name: name.into(),
            title: title.into(),
            parent: parent.into(),
            ..Game::default()
        }
    }

    #[test]
    fn finds_games_from_initials_and_short_names() {
        let games = vec![
            game("sf2", "Street Fighter II: The World Warrior (World 910522)", ""),
            game("sf2ce", "Street Fighter II': Champion Edition (World 920513)", "sf2"),
            game("mspacman", "Ms. Pac-Man", ""),
            game("pacman", "Pac-Man (Midway)", "puckman"),
            game("superpac", "Super Pac-Man", ""),
            game("gng", "Ghosts'n Goblins (World? set 1)", ""),
        ];
        let titles = |query: &str| -> Vec<String> {
            find(&clean(query), &games)
                .into_iter()
                .map(|index| games[index].name.clone())
                .collect()
        };
        assert_eq!(titles("sf2")[0], "sf2");
        assert_eq!(titles("SFII")[0], "sf2");
        assert_eq!(titles("pac")[0], "pacman");
        assert!(titles("pac").contains(&"superpac".to_owned()));
        assert_eq!(titles("msp")[0], "mspacman");
        assert_eq!(titles("ghosts")[0], "gng");
        assert!(titles("zzz").is_empty());
        assert_eq!(clean("Pac-Man é!"), "PACMANE");
    }
}
