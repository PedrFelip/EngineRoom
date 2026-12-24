//! Page transitions as explicit, pure plans.
//!
//! Every page change and every session selection (a review, a match, a new
//! match) runs through one [`Transition`]. The plan only says which effects
//! the move between two pages requires; `State` applies them in a fixed
//! order, so Review and Play share the same entry and exit rules.
use crate::state::Page;

/// Why the visible page is changing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cause {
    /// A plain page change: sidebar links, toolbar buttons, startup.
    Navigate,
    /// A session was selected or created. Selecting on Play replaces the
    /// visible match, so its training aids stop even without a page change.
    SelectSession,
}

/// Effects of one transition between two pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Transition {
    pub from: Page,
    pub to: Page,
    /// Stop the training aids of the visible match.
    pub park_play: bool,
    /// Deselect the active review: Play, Home and Start never show one.
    pub deselect_review: bool,
    /// Drop the import file context, which belongs to the page it came from.
    pub drop_file_context: bool,
    /// Discard the square selection of the match that becomes visible.
    pub clear_match_selection: bool,
    /// Reload the history list.
    pub refresh_history: bool,
    /// Reload the newest saved reviews.
    pub refresh_recent: bool,
    /// Drop focus once, so a sidebar grip cannot swallow review shortcuts.
    pub blur_review_focus: bool,
}

impl Transition {
    pub(crate) fn plan(from: Page, to: Page, cause: Cause) -> Self {
        let enters = |page| to == page && from != page;
        Self {
            from,
            to,
            park_play: from == Page::Play && (to != Page::Play || cause == Cause::SelectSession),
            deselect_review: to == Page::Play || enters(Page::Home) || enters(Page::Start),
            drop_file_context: from != to,
            clear_match_selection: cause == Cause::Navigate && enters(Page::Play),
            refresh_history: enters(Page::History),
            refresh_recent: enters(Page::Start),
            blur_review_focus: cause == Cause::Navigate && enters(Page::Review),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGES: [Page; 8] = [
        Page::Puzzles,
        Page::Home,
        Page::Configure,
        Page::Play,
        Page::Review,
        Page::History,
        Page::Settings,
        Page::Start,
    ];

    #[test]
    fn staying_on_a_page_only_parks_play_when_a_session_replaces_the_match() {
        for page in PAGES {
            let stay = Transition::plan(page, page, Cause::Navigate);
            assert!(!stay.park_play && !stay.drop_file_context && !stay.refresh_history);
            assert!(!stay.blur_review_focus && !stay.clear_match_selection);
            let select = Transition::plan(page, page, Cause::SelectSession);
            assert_eq!(select.park_play, page == Page::Play);
        }
    }

    #[test]
    fn leaving_play_always_parks_it_and_entering_play_deselects_the_review() {
        for page in PAGES {
            for cause in [Cause::Navigate, Cause::SelectSession] {
                let replaces_match = page != Page::Play || cause == Cause::SelectSession;
                assert_eq!(
                    Transition::plan(Page::Play, page, cause).park_play,
                    replaces_match
                );
                let enter = Transition::plan(page, Page::Play, cause);
                assert!(enter.deselect_review);
                assert_eq!(
                    enter.park_play,
                    page == Page::Play && cause == Cause::SelectSession
                );
            }
        }
    }

    #[test]
    fn page_entry_effects_run_once_per_entry() {
        for from in PAGES {
            let history = Transition::plan(from, Page::History, Cause::Navigate);
            assert_eq!(history.refresh_history, from != Page::History);
            let review = Transition::plan(from, Page::Review, Cause::Navigate);
            assert_eq!(review.blur_review_focus, from != Page::Review);
            assert!(!Transition::plan(from, Page::Review, Cause::SelectSession).blur_review_focus);
            let start = Transition::plan(from, Page::Start, Cause::Navigate);
            assert!(!start.refresh_history);
            assert_eq!(start.refresh_recent, from != Page::Start);
            assert_eq!(start.deselect_review, from != Page::Start);
            let home = Transition::plan(from, Page::Home, Cause::Navigate);
            assert_eq!(home.deselect_review, from != Page::Home);
            assert!(!Transition::plan(from, Page::Review, Cause::Navigate).deselect_review);
        }
    }
}
