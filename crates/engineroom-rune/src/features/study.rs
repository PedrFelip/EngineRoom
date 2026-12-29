//! What the study field holds: a game, a Chess.com username or neither.
use crate::game::{self, Game};

pub(crate) enum StudyInput {
    Empty,
    Game(Box<Game>),
    Username(String),
    /// Text that is neither, with what the PGN reader said about it.
    Invalid(String),
}

/// Reads the field. One word that fits a Chess.com username is one, even when
/// it is also a move, as `e4`: a game worth reviewing has more than a word.
pub(crate) fn classify(text: &str) -> StudyInput {
    let text = text.trim();
    if text.is_empty() {
        return StudyInput::Empty;
    }
    if engineroom_backend::imports::username(text).is_ok() {
        return StudyInput::Username(text.to_owned());
    }
    match game::parse(text) {
        Ok(game) => StudyInput::Game(Box::new(game)),
        Err(error) => StudyInput::Invalid(error.trim_start_matches("pgn: ").to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_field_tells_games_usernames_and_other_text_apart() {
        assert!(matches!(classify(" \n "), StudyInput::Empty));
        for name in ["hikaru", " Magnus_Carlsen \n", "a-b", "e4", "123"] {
            match classify(name) {
                StudyInput::Username(found) => assert_eq!(found, name.trim()),
                _ => panic!("{name} is a username"),
            }
        }
        for pgn in ["1. e4 e5 *", "1.e4", "[White \"Ana\"]\n\n1. d4 d5 2. c4 *"] {
            assert!(matches!(classify(pgn), StudyInput::Game(_)), "{pgn}");
        }
        for text in ["dois nomes", "joão", "1. e4 e5 2. Ke5 *", &"a".repeat(51)] {
            assert!(matches!(classify(text), StudyInput::Invalid(_)), "{text}");
        }
    }
}
