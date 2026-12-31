//! Saved-game history: listing, paging, opening and deleting.
use super::import::DraftEdit;
use engineroom_backend::db::games::{GameCursor, GameFilter, GamePage, GamePreview, GameSummary};
use std::{
    collections::HashMap,
    ops::{Deref, DerefMut},
    sync::atomic::{AtomicU64, Ordering},
};

/// A number never handed out before in this process, so a list that
/// replaces another can never be mistaken for it.
fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The loaded games. Any mutable access takes a new revision, so an insert,
/// removal, reorder or edit in place always invalidates what derives from it.
pub struct HistoryItems {
    games: Vec<GameSummary>,
    revision: u64,
}

impl HistoryItems {
    /// Equal revisions hold the same games in the same order.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }
}

impl From<Vec<GameSummary>> for HistoryItems {
    fn from(games: Vec<GameSummary>) -> Self {
        Self {
            games,
            revision: next_revision(),
        }
    }
}

impl Default for HistoryItems {
    fn default() -> Self {
        Vec::new().into()
    }
}

impl FromIterator<GameSummary> for HistoryItems {
    fn from_iter<I: IntoIterator<Item = GameSummary>>(games: I) -> Self {
        games.into_iter().collect::<Vec<_>>().into()
    }
}

impl Deref for HistoryItems {
    type Target = Vec<GameSummary>;
    fn deref(&self) -> &Self::Target {
        &self.games
    }
}

impl DerefMut for HistoryItems {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.revision = next_revision();
        &mut self.games
    }
}

/// Which results the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ResultFilter {
    #[default]
    Any,
    White,
    Black,
    Draw,
}

impl ResultFilter {
    pub(crate) const ALL: [Self; 4] = [Self::Any, Self::White, Self::Black, Self::Draw];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Any => "Qualquer resultado",
            Self::White => "Brancas venceram",
            Self::Black => "Pretas venceram",
            Self::Draw => "Empates",
        }
    }

    fn stored(self) -> Option<String> {
        let result = match self {
            Self::Any => return None,
            Self::White => "1-0",
            Self::Black => "0-1",
            Self::Draw => "1/2-1/2",
        };
        Some(result.into())
    }
}

/// How far back the list goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Period {
    #[default]
    Any,
    Week,
    Month,
    Year,
}

impl Period {
    pub(crate) const ALL: [Self; 4] = [Self::Any, Self::Week, Self::Month, Self::Year];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Any => "Qualquer data",
            Self::Week => "Últimos 7 dias",
            Self::Month => "Últimos 30 dias",
            Self::Year => "Este ano",
        }
    }

    /// The oldest creation time shown at `now`, in seconds since 1970, written
    /// as the database stores it (UTC).
    fn since(self, now: i64) -> Option<String> {
        const DAY: i64 = 86_400;
        match self {
            Self::Any => None,
            Self::Week => Some(stored_time(now - 7 * DAY)),
            Self::Month => Some(stored_time(now - 30 * DAY)),
            Self::Year => Some(format!("{}-01-01 00:00:00", civil(now.div_euclid(DAY)).0)),
        }
    }
}

/// Year, month and day of a day counted from 1970-01-01, in the Gregorian
/// calendar (Howard Hinnant's `civil_from_days`).
fn civil(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month, date)
}

fn stored_time(seconds: i64) -> String {
    let (year, month, day) = civil(seconds.div_euclid(86_400));
    let time = seconds.rem_euclid(86_400);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        time / 3_600,
        time / 60 % 60,
        time % 60
    )
}

/// What the person is looking for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct HistoryQuery {
    pub(crate) text: String,
    pub(crate) result: ResultFilter,
    pub(crate) period: Period,
}

impl HistoryQuery {
    pub(crate) fn is_active(&self) -> bool {
        *self != Self::default()
    }

    /// The filter sent to the database at `now`, in seconds since 1970.
    pub(crate) fn filter(&self, now: i64) -> GameFilter {
        GameFilter {
            text: self.text.clone(),
            result: self.result.stored(),
            since: self.period.since(now),
        }
    }
}

/// The last history request, kept so a failure can be retried as-is.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum HistoryOperation {
    List,
    Page { created_at: String, id: i64 },
    Open { id: i64, reanalyze: bool },
}

/// How many of the newest reviews are shown as cards.
pub(crate) const CARDS: usize = 3;

/// What the card of a saved review draws, read once from its PGN.
pub(crate) struct Thumb {
    pub(crate) pieces: [char; 64],
    pub(crate) last: Option<(usize, usize)>,
    /// Moves worth training for White and for Black.
    pub(crate) lessons: Option<[usize; 2]>,
}

#[derive(Default)]
pub struct HistoryState {
    pub filter: DraftEdit,
    pub(crate) result: ResultFilter,
    pub(crate) period: Period,
    pub(crate) result_open: bool,
    pub(crate) period_open: bool,
    pub items: HistoryItems,
    /// The query last asked for, so a failed one is not asked again by itself.
    listed: Option<HistoryQuery>,
    /// The query `items` answers; `None` before the first answer.
    pub(crate) shown: Option<HistoryQuery>,
    /// Latest-wins token of the listing; its pages carry the same one.
    pub(crate) list_id: u64,
    pub cursor: Option<GameCursor>,
    pub total: i64,
    pub loading: bool,
    pub error: Option<String>,
    pub confirm_delete: Option<i64>,
    pub delete_pending: bool,
    pub delete_error: Option<String>,
    pub focus_after_delete: bool,
    /// Latest-wins token for opening a game; any navigation bumps it.
    pub(crate) load_id: u64,
    pub(crate) operation: Option<HistoryOperation>,
    /// The entry whose menu is open, and where it was pressed.
    pub(crate) menu: Option<(i64, Option<rune::PointerPress>)>,
    /// The newest saved reviews, whatever the page filters.
    pub recent: Vec<GameSummary>,
    pub recent_error: Option<String>,
    recent_id: u64,
    /// Cards of `recent`; a review that cannot be read has none.
    pub(crate) thumbs: HashMap<i64, Option<Thumb>>,
}

impl HistoryState {
    pub(crate) fn query(&self) -> HistoryQuery {
        HistoryQuery {
            text: self.filter.text.trim().to_owned(),
            result: self.result,
            period: self.period,
        }
    }

    /// Whether the person changed what they look for since the last listing.
    pub(crate) fn needs_listing(&self) -> bool {
        self.listed.as_ref() != Some(&self.query())
    }

    /// The query the current listing answers, which its next pages keep.
    pub(crate) fn listed(&self) -> HistoryQuery {
        self.listed.clone().unwrap_or_default()
    }

    pub(crate) fn clear_filters(&mut self) {
        self.filter.replace_text("");
        self.result = ResultFilter::Any;
        self.period = Period::Any;
    }

    /// Rejects any pending open so a late reply cannot replace the screen.
    pub(crate) fn invalidate_load(&mut self) {
        self.load_id = self
            .load_id
            .checked_add(1)
            .expect("history request ID exhausted");
        self.loading = false;
    }

    /// Any navigation closes what floats over the list and drops the error,
    /// which belongs to the page that showed it.
    pub(crate) fn leave(&mut self) {
        self.menu = None;
        self.result_open = false;
        self.period_open = false;
        self.error = None;
    }

    /// Records `operation` as the one in flight; `None` while one already is.
    /// A new listing replaces whatever is being read.
    pub(crate) fn begin(&mut self, operation: HistoryOperation) -> Option<HistoryOperation> {
        if operation == HistoryOperation::List {
            self.list_id += 1;
            self.listed = Some(self.query());
        } else if self.loading {
            return None;
        }
        self.operation = Some(operation.clone());
        Some(operation)
    }

    /// Outcome of submitting the operation returned by [`Self::begin`].
    pub(crate) fn submitted(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.loading = true;
                self.error = None;
            }
            Err(error) if self.operation == Some(HistoryOperation::List) => {
                self.apply_page_error(error, false);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub(crate) fn next_page(&self) -> Option<HistoryOperation> {
        self.cursor.as_ref().map(|cursor| HistoryOperation::Page {
            created_at: cursor.created_at.clone(),
            id: cursor.id,
        })
    }

    /// A reply to listing `list_id`; one replaced meanwhile is dropped.
    pub(crate) fn apply_listing(
        &mut self,
        list_id: u64,
        result: Result<GamePage, String>,
        append: bool,
    ) {
        if list_id != self.list_id {
            return;
        }
        match result {
            Ok(page) => self.apply_page(page, append),
            Err(error) => self.apply_page_error(error, append),
        }
    }

    /// Whether a game is being opened, which a listing must not settle.
    pub(crate) fn opening(&self) -> bool {
        self.loading && matches!(self.operation, Some(HistoryOperation::Open { .. }))
    }

    pub(crate) fn apply_page(&mut self, page: GamePage, append: bool) {
        if !matches!(self.operation, Some(HistoryOperation::Open { .. })) {
            self.loading = false;
            self.error = None;
            self.operation = None;
        }
        self.total = page.total;
        if append {
            for game in page.games {
                if !self.items.iter().any(|existing| existing.id == game.id) {
                    self.items.push(game);
                }
            }
        } else {
            self.items = page.games.into();
            self.shown = Some(self.listed());
            self.menu = None;
            let listed = |id| self.items.iter().any(|game| game.id == id);
            if !self.delete_pending && !self.confirm_delete.is_some_and(listed) {
                self.confirm_delete = None;
                self.delete_error = None;
            }
        }
        self.cursor = page.next_cursor;
    }

    pub(crate) fn apply_page_error(&mut self, error: String, append: bool) {
        if !append && self.shown != self.listed {
            // The games on screen answer another query.
            self.items.clear();
            self.cursor = None;
            self.total = 0;
            self.shown = None;
        }
        if self.opening() {
            return;
        }
        self.loading = false;
        self.error = Some(error);
        if !matches!(
            self.operation,
            Some(HistoryOperation::List | HistoryOperation::Page { .. })
        ) {
            self.operation = if append {
                self.next_page()
            } else {
                Some(HistoryOperation::List)
            };
        }
    }

    /// Token for a new listing of the newest reviews.
    pub(crate) fn begin_recent(&mut self) -> u64 {
        self.recent_id += 1;
        self.recent_id
    }

    pub(crate) fn apply_recent(&mut self, request_id: u64, result: Result<GamePage, String>) {
        if request_id != self.recent_id {
            return;
        }
        match result {
            Ok(page) => {
                self.recent = page.games;
                self.recent_error = None;
            }
            Err(error) => self.recent_error = Some(error),
        }
    }

    /// The newest reviews whose card was not read yet. A saved review never
    /// changes, so each is read once.
    pub(crate) fn missing_thumbs(&mut self) -> Vec<i64> {
        let shown: Vec<i64> = self.recent.iter().take(CARDS).map(|game| game.id).collect();
        self.thumbs.retain(|id, _| shown.contains(id));
        shown
            .into_iter()
            .filter(|id| !self.thumbs.contains_key(id))
            .collect()
    }

    pub(crate) fn apply_previews(&mut self, previews: Vec<GamePreview>) {
        for preview in previews {
            if !self.recent.iter().any(|game| game.id == preview.id) {
                continue;
            }
            let thumb = crate::game::parse(&preview.pgn).ok().map(|game| Thumb {
                pieces: game.board(game.moves.len()),
                last: game.last_move(game.moves.len()),
                lessons: preview.lessons,
            });
            self.thumbs.insert(preview.id, thumb);
        }
    }

    /// A failed or missing game while opening `request_id`.
    pub(crate) fn apply_open_error(&mut self, error: String) {
        self.loading = false;
        self.error = Some(error);
    }

    /// Clears the error state once an opened game reached the workspace.
    pub(crate) fn opened(&mut self) {
        self.loading = false;
        self.error = None;
        self.operation = None;
    }

    pub(crate) fn error_context(&self) -> &'static str {
        match self.operation {
            Some(HistoryOperation::List) => "Não foi possível carregar as revisões salvas",
            Some(HistoryOperation::Page { .. }) => "Não foi possível carregar mais partidas",
            Some(HistoryOperation::Open {
                reanalyze: false, ..
            }) => "Não foi possível abrir a partida",
            Some(HistoryOperation::Open {
                reanalyze: true, ..
            }) => "Não foi possível reanalisar a partida",
            None => "Erro no histórico",
        }
    }

    pub(crate) fn request_delete(&mut self, id: i64) {
        self.menu = None;
        if !self.delete_pending {
            self.confirm_delete = Some(id);
            self.delete_error = None;
        }
    }

    pub(crate) fn cancel_delete(&mut self) {
        if !self.delete_pending {
            self.confirm_delete = None;
            self.delete_error = None;
        }
    }

    /// The confirmed game to delete, unless a delete is already running.
    pub(crate) fn delete_target(&self) -> Option<i64> {
        (!self.delete_pending)
            .then_some(self.confirm_delete)
            .flatten()
    }

    pub(crate) fn delete_submitted(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.delete_pending = true;
                self.delete_error = None;
            }
            Err(error) => self.delete_error = Some(error),
        }
    }

    pub(crate) fn apply_deleted(&mut self, id: i64, result: Result<(), String>) {
        self.delete_pending = false;
        match result {
            Ok(()) => {
                self.items.retain(|game| game.id != id);
                self.recent.retain(|game| game.id != id);
                self.total = self.total.saturating_sub(1);
                if self.confirm_delete == Some(id) {
                    self.confirm_delete = None;
                    self.focus_after_delete = true;
                }
                self.delete_error = None;
            }
            Err(error) => self.delete_error = Some(error),
        }
    }

    /// The stored history was erased from Settings.
    pub(crate) fn cleared(&mut self) {
        self.items.clear();
        self.recent.clear();
        self.cursor = None;
        self.total = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: i64) -> GameSummary {
        GameSummary {
            id,
            white: "White".into(),
            black: "Black".into(),
            result: "1-0".into(),
            plies: 40,
            engine_tier: "custom".into(),
            mode: engineroom_backend::db::mode::Mode::Depth,
            analysis_kind: "manual".into(),
            depth: 20,
            multipv: 2,
            accuracy_white: 80.0,
            accuracy_black: 70.0,
            created_at: format!("2026-11-0{}T00:00:00Z", id + 1),
        }
    }

    fn page(ids: &[i64]) -> GamePage {
        GamePage {
            games: ids.iter().copied().map(summary).collect(),
            total: ids.len() as i64,
            next_cursor: None,
        }
    }

    fn ids(history: &HistoryState) -> Vec<i64> {
        history.items.iter().map(|game| game.id).collect()
    }

    #[test]
    fn rejected_listing_releases_loading_and_can_be_retried() {
        let mut history = HistoryState::default();
        history.begin(HistoryOperation::List);
        history.submitted(Ok(()));
        let first = history.list_id;

        history.filter.replace_text("ana");
        history.begin(HistoryOperation::List);
        history.submitted(Err("busy".into()));
        history.apply_listing(first, Ok(page(&[1])), false);
        assert!(history.items.is_empty());
        assert_eq!(history.error.as_deref(), Some("busy"));
        assert!(!history.loading);
        assert!(!history.needs_listing());

        let retry = history.operation.clone().unwrap();
        assert_eq!(retry, HistoryOperation::List);
        history.begin(retry);
        history.submitted(Ok(()));
        assert!(history.loading && history.error.is_none());
        history.apply_listing(history.list_id, Ok(page(&[2])), false);
        assert_eq!(ids(&history), [2]);
        assert_eq!(history.shown, Some(history.query()));
        assert!(!history.loading && history.operation.is_none());
    }

    #[test]
    fn a_new_query_replaces_the_listing_in_flight() {
        let mut history = HistoryState::default();
        assert!(history.needs_listing());
        history.begin(HistoryOperation::List);
        history.submitted(Ok(()));
        let first = history.list_id;
        assert!(!history.needs_listing());

        // Outer spaces and the caret are not another query.
        history.filter.replace_text("  ");
        let _: &mut rune::TextEdit = &mut history.filter;
        assert!(!history.needs_listing());
        history.filter.replace_text(" ana ");
        history.result = ResultFilter::Draw;
        assert!(history.needs_listing());
        assert!(history.begin(HistoryOperation::List).is_some());
        history.submitted(Ok(()));

        history.apply_listing(first, Ok(page(&[1, 2])), false);
        assert!(history.loading && history.items.is_empty(), "stale reply");
        history.apply_listing(first, Err("offline".into()), false);
        assert!(history.error.is_none(), "stale failure");
        history.apply_listing(history.list_id, Ok(page(&[3])), false);
        assert_eq!(ids(&history), [3]);
        let shown = history.shown.clone().expect("answered query");
        assert_eq!(
            (shown.text.as_str(), shown.result),
            ("ana", ResultFilter::Draw)
        );

        history.clear_filters();
        assert!(history.needs_listing());
        assert!(!history.query().is_active());
    }

    #[test]
    fn a_failed_query_hides_the_answer_to_another_one_and_waits_for_a_retry() {
        let mut history = HistoryState::default();
        history.begin(HistoryOperation::List);
        history.apply_listing(history.list_id, Ok(page(&[1, 2])), false);
        // The same query failing keeps what is on screen.
        history.begin(HistoryOperation::List);
        history.apply_listing(history.list_id, Err("busy".into()), false);
        assert_eq!(ids(&history), [1, 2]);
        history.period = Period::Week;
        history.begin(HistoryOperation::List);
        history.apply_listing(history.list_id, Err("busy".into()), false);
        assert!(history.items.is_empty() && history.shown.is_none());
        assert_eq!(history.error.as_deref(), Some("busy"));
        assert!(!history.needs_listing(), "only a retry asks again");
    }

    #[test]
    fn a_listing_never_settles_the_game_being_opened() {
        let mut history = HistoryState::default();
        history.begin(HistoryOperation::List);
        history.submitted(Ok(()));
        history.invalidate_load();
        let open = HistoryOperation::Open {
            id: 1,
            reanalyze: false,
        };
        history.begin(open.clone());
        history.submitted(Ok(()));
        history.apply_listing(history.list_id, Ok(page(&[1])), false);
        assert!(history.opening());
        history.apply_listing(history.list_id, Err("busy".into()), false);
        assert!(history.opening() && history.error.is_none());
        assert_eq!(history.operation, Some(open));
    }

    #[test]
    fn periods_start_at_utc_times_the_database_can_compare() {
        // 2026-12-23 15:04:05 UTC.
        let now = 1_798_038_245;
        assert_eq!(Period::Any.since(now), None);
        let since = |period: Period| period.since(now).expect("start");
        assert_eq!(since(Period::Week), "2026-12-16 15:04:05");
        assert_eq!(since(Period::Month), "2026-11-23 15:04:05");
        assert_eq!(since(Period::Year), "2026-01-01 00:00:00");
        assert_eq!(stored_time(0), "1970-01-01 00:00:00");
        assert_eq!(stored_time(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(stored_time(-1), "1969-12-31 23:59:59");
    }

    #[test]
    fn recent_reviews_follow_their_newest_request_and_deletions() {
        let mut history = HistoryState::default();
        let old = history.begin_recent();
        let newest = history.begin_recent();
        history.apply_recent(newest, Ok(page(&[2, 1])));
        history.apply_recent(old, Err("late".into()));
        assert!(history.recent_error.is_none());
        history.apply_deleted(2, Ok(()));
        assert_eq!(history.recent.iter().map(|g| g.id).collect::<Vec<_>>(), [1]);
        history.cleared();
        assert!(history.recent.is_empty());
    }

    #[test]
    fn a_delete_confirmation_leaves_with_its_game() {
        let mut history = HistoryState::default();
        history.apply_page(page(&[1, 2]), false);
        history.request_delete(2);
        history.apply_page(page(&[2]), false);
        assert_eq!(history.confirm_delete, Some(2));
        history.apply_page(page(&[1]), false);
        assert_eq!(history.confirm_delete, None);
    }

    #[test]
    fn one_operation_at_a_time_and_failures_keep_a_retryable_operation() {
        let mut history = HistoryState::default();
        assert_eq!(
            history.begin(HistoryOperation::List),
            Some(HistoryOperation::List)
        );
        history.submitted(Ok(()));
        assert!(history.loading);
        let page = HistoryOperation::Page {
            created_at: "2026-11-01".into(),
            id: 9,
        };
        assert_eq!(history.begin(page), None);
        history.apply_page_error("offline".into(), false);
        assert!(!history.loading);
        assert_eq!(history.operation, Some(HistoryOperation::List));

        history.cursor = Some(GameCursor {
            created_at: "2026-11-01".into(),
            id: 9,
        });
        history.operation = Some(HistoryOperation::Open {
            id: 1,
            reanalyze: false,
        });
        history.apply_page_error("offline".into(), true);
        assert_eq!(
            history.operation,
            Some(HistoryOperation::Page {
                created_at: "2026-11-01".into(),
                id: 9
            }),
            "a failed append retries the same page"
        );
        assert_eq!(
            history.error_context(),
            "Não foi possível carregar mais partidas"
        );
    }

    #[test]
    fn invalidating_a_load_bumps_the_token_and_stops_loading() {
        let mut history = HistoryState {
            loading: true,
            ..HistoryState::default()
        };
        let before = history.load_id;
        history.invalidate_load();
        assert_eq!(history.load_id, before + 1);
        assert!(!history.loading);
    }

    #[test]
    fn delete_is_confirmed_once_and_locks_the_dialog_until_settled() {
        let mut history = HistoryState::default();
        history.apply_page(
            GamePage {
                games: vec![summary(1), summary(2)],
                total: 2,
                next_cursor: None,
            },
            false,
        );
        assert_eq!(history.delete_target(), None);
        history.request_delete(1);
        assert_eq!(history.delete_target(), Some(1));
        history.delete_submitted(Ok(()));
        assert_eq!(
            history.delete_target(),
            None,
            "no second submit while pending"
        );
        history.request_delete(2);
        history.cancel_delete();
        assert_eq!(
            history.confirm_delete,
            Some(1),
            "pending delete keeps its dialog"
        );
        history.apply_deleted(1, Ok(()));
        assert_eq!(history.items.iter().map(|g| g.id).collect::<Vec<_>>(), [2]);
        assert_eq!(history.total, 1);
        assert!(history.focus_after_delete);
        assert!(history.confirm_delete.is_none());

        history.request_delete(2);
        history.delete_submitted(Ok(()));
        history.apply_deleted(2, Err("locked".into()));
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.delete_error.as_deref(), Some("locked"));
        history.cleared();
        assert!(history.items.is_empty() && history.cursor.is_none() && history.total == 0);
    }
}
