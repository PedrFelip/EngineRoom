//! Keyboard labels shared by handlers, buttons and the shortcut reference.
use crate::{Page, State, components, play, reveal_move};

pub const ESC: &str = "Esc";
pub const FLIP: &str = "F";
pub const NEXT: &str = "N";
pub const HINT: &str = "H";
pub const AUTO: &str = "A";
pub const SOLUTION: &str = "S";
pub const REPLAY: &str = "R";
pub const SKIP: &str = "P";

pub fn promotion(key: &str) -> Option<shakmaty::Role> {
    use shakmaty::Role;
    match key {
        "1" => Some(Role::Queen),
        "2" => Some(Role::Rook),
        "3" => Some(Role::Bishop),
        "4" => Some(Role::Knight),
        _ => None,
    }
}

/// Consume held Escape before Rune dismisses another layer. Promotion
/// digits belong to the dialog even before its first button gains focus.
pub fn capture(s: &mut State, key: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    // A finished board takes no presses, so Enter on it still goes on.
    if key.key == rune::Key::Enter
        && s.page == Page::Puzzles
        && s.puzzles.training()
        && s.puzzles.round.done()
        && !layer_open(s)
        && !tx.key_repeat()
        && tx.focused().is_some_and(|key| key.starts_with("square-"))
    {
        return s.puzzles.key(&key.key, s.preferences.reduced_motion);
    }
    let rune::Key::Text(text) = &key.key else {
        return key.key == rune::Key::Escape && tx.key_repeat();
    };
    if !matches!(s.page, Page::Review | Page::Play)
        || s.promotion_pending().is_none()
        || s.preview_open()
        || layer_open(s)
        || tx.text_focused()
        || key.mods.ctrl
        || key.mods.alt
        || key.mods.logo
    {
        return false;
    }
    let Some(role) = promotion(text) else {
        return false;
    };
    if !tx.key_repeat() {
        s.promote(role);
        reveal_move(s, tx);
    }
    true
}

/// Rune handles pointer capture and dismissible surfaces. Leave their Escape
/// to Rune even when focus has not yet moved into a newly opened layer.
pub fn layer_open(s: &State) -> bool {
    s.palette.open
        || s.sessions.folder_editor.is_some()
        || s.sessions.closing.is_some()
        || s.sessions.menu.is_some()
        || s.sessions.folder_menu.is_some()
        || s.sessions.list_menu.is_some()
        || match s.page {
            Page::Review => s.review.dialog_open() || s.import.profile_open,
            Page::History => {
                s.history.menu.is_some() || s.history.result_open || s.history.period_open
            }
            Page::Settings => s.review.select_open,
            Page::Puzzles => s.puzzles.goal_open,
            Page::Home | Page::Start => {
                s.import.profile_open || s.import.chess.speed_open || s.import.chess.outcome_open
            }
            Page::Play => s.resign_pending(),
            Page::Configure => false,
        }
}

pub fn escape(s: &mut State, tx: &mut rune::Tx) -> bool {
    match s.page {
        Page::History if s.history.confirm_delete.is_some() => {
            components::history::cancel_delete(s, tx)
        }
        Page::Settings if s.storage.confirm_clear_history => s.cancel_clear_history(),
        _ if s.sessions.drag.is_some() => s.sessions.drag = None,
        Page::Settings => s.navigate(s.previous_page),
        Page::Configure => s.navigate(Page::Home),
        Page::Puzzles => {
            let from = s.puzzles.screen;
            let asking = s.puzzles.round.promotion.is_some();
            let used = s
                .puzzles
                .key(&rune::Key::Escape, s.preferences.reduced_motion);
            components::puzzles::land(s, tx, from);
            if asking {
                components::puzzles::promoted(s, tx);
            }
            return used;
        }
        Page::Play if s.play.game().is_none() => {
            s.play.setup = match s.play.setup {
                play::PlaySetup::Draw => play::PlaySetup::SpecialModes,
                play::PlaySetup::SpecialModes => play::PlaySetup::Normal,
                play::PlaySetup::Normal => return false,
            };
            s.icon_hover.page_changed();
        }
        Page::Review if s.preview_open() => {
            tx.settle();
            s.close_annotation_preview();
        }
        Page::Review | Page::Play if s.promotion_pending().is_some() => return false,
        Page::Review | Page::Play if s.selected_square().is_some() => s.clear_square_selection(),
        Page::Review if s.training_active() => s.exit_training(),
        Page::Review if s.active_variation().is_some() => {
            s.return_to_game();
            reveal_move(s, tx);
        }
        Page::Play
            if s.play
                .game()
                .is_some_and(|g| g.result.is_none() && s.play.cursor() < g.moves.len()) =>
        {
            s.last();
            reveal_move(s, tx);
        }
        _ => return false,
    }
    true
}
