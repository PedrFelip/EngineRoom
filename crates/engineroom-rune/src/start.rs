//! What the start page offers to resume.
use super::{Page, State};
use crate::session_style::{SessionEntry, SessionKey};

impl State {
    /// Open sessions in the order the sidebar lists them.
    fn sessions_in_sidebar_order(&self) -> Vec<SessionKey> {
        self.session_groups()
            .iter()
            .flat_map(|group| &group.entries)
            .filter_map(|entry| match entry {
                SessionEntry::Review(slot) => slot
                    .get(&self.workspace.reviews)
                    .map(|entry| SessionKey::Review(entry.key)),
                SessionEntry::Play(slot) => self
                    .play
                    .sessions
                    .get(*slot)
                    .map(|entry| SessionKey::Play(entry.key)),
            })
            .collect()
    }

    /// The session to resume, followed by the other open ones.
    ///
    /// The last visited session comes first. Without it, the first match still
    /// being played, then the first review. A finished match is only offered
    /// when it was the last one visited.
    pub(crate) fn sessions_to_continue(&self) -> Option<(SessionKey, Vec<SessionKey>)> {
        let mut open = self.sessions_in_sidebar_order();
        let unfinished = |key: &SessionKey| match key {
            SessionKey::Play(key) => self
                .play
                .session(*key)
                .is_some_and(|entry| entry.game.result.is_none()),
            SessionKey::Review(_) => false,
        };
        let index = open
            .iter()
            .position(|key| self.sessions.last_visited == Some(*key))
            .or_else(|| open.iter().position(unfinished))
            .or_else(|| {
                open.iter()
                    .position(|key| matches!(key, SessionKey::Review(_)))
            })?;
        let first = open.remove(index);
        Some((first, open))
    }

    pub(crate) fn activate_session(&mut self, key: SessionKey) {
        match key {
            SessionKey::Review(key) => self.activate_review(key),
            SessionKey::Play(key) => self.activate_play(key),
        }
    }

    pub(crate) fn open_daily_puzzle(&mut self) {
        self.navigate(Page::Puzzles);
        self.puzzles.open_daily();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(state: &State) -> Option<SessionKey> {
        state.sessions_to_continue().map(|(key, _)| key)
    }

    /// One review and two matches, with nothing visited.
    fn sessions() -> (State, SessionKey) {
        let mut state = crate::fixtures::play_scene(2);
        state.navigate(Page::Start);
        state.sessions.last_visited = None;
        let review = SessionKey::Review(state.workspace.reviews[0].key);
        (state, review)
    }

    #[test]
    fn the_last_visited_session_is_resumed() {
        let (mut state, review) = sessions();
        for key in [SessionKey::Play(1), review, SessionKey::Play(2)] {
            state.activate_session(key);
            state.navigate(Page::Start);
            assert_eq!(first(&state), Some(key));
        }
        let (_, others) = state.sessions_to_continue().unwrap();
        assert_eq!(others.len(), 2);
        assert!(!others.contains(&SessionKey::Play(2)));
    }

    #[test]
    fn matches_being_played_come_before_reviews_and_finished_matches_never_do() {
        let (mut state, review) = sessions();
        assert_eq!(first(&state), Some(SessionKey::Play(1)));
        state.play.session_mut(1).unwrap().resign();
        assert_eq!(first(&state), Some(SessionKey::Play(2)));
        state.play.session_mut(2).unwrap().resign();
        assert_eq!(first(&state), Some(review));
        let SessionKey::Review(key) = review else {
            unreachable!()
        };
        state.close_review(key);
        assert_eq!(first(&state), None);
        state.activate_play(2);
        assert_eq!(first(&state), Some(SessionKey::Play(2)));
    }

    #[test]
    fn closing_the_last_visited_session_forgets_it() {
        let (mut state, _) = sessions();
        state.activate_play(2);
        state.navigate(Page::Start);
        state.close_play(2);
        assert_eq!(state.sessions.last_visited, None);
        assert_eq!(first(&state), Some(SessionKey::Play(1)));
    }
}
