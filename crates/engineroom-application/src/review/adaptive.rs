use super::{
    core::{Game, opening},
    scoring::win_pct,
    types::*,
};
use fixedbitset::FixedBitSet;
use shakmaty::{Chess, Color, Position, Role};
use std::{cmp::Reverse, sync::LazyLock};
#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Profile {
    pub triage_ms: u32,
    pub triage_multipv: u32,
    pub medium_ms: u32,
    pub high_ms: u32,
    pub refinement_multipv: u32,
    pub medium_multipv: u32,
    #[serde(rename = "maxRefineFraction")]
    pub fraction: f64,
    #[serde(rename = "minRefinePositions")]
    pub minimum: usize,
    pub context_plies: usize,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Profiles {
    fast: Profile,
    deep: Profile,
}

// Embedded in the binary and also imported by the frontend.
static PROFILES: LazyLock<Result<Profiles>> =
    LazyLock::new(|| parse_profiles(include_str!("profiles.json")));

fn parse_profiles(json: &str) -> Result<Profiles> {
    serde_json::from_str(json).map_err(|error| {
        ReviewError::with_source(ReviewErrorCode::Session, "review.profiles", error)
    })
}
pub fn profile(kind: AnalysisKind) -> Result<Option<Profile>> {
    if kind == AnalysisKind::Manual {
        return Ok(None);
    }
    let profiles = PROFILES.as_ref().map_err(Clone::clone)?;
    Ok(Some(match kind {
        AnalysisKind::Fast => profiles.fast,
        AnalysisKind::Deep => profiles.deep,
        AnalysisKind::Manual => return Ok(None),
    }))
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum RefinementKind {
    #[default]
    Context,
    Complex,
    Tactical,
    Uncertain,
    Critical,
    Promotion,
    Mate,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchBudget {
    pub ms: u32,
    pub multipv: u32,
}
impl Profile {
    pub fn budget(self, kind: RefinementKind) -> SearchBudget {
        use RefinementKind::*;
        let (ms, multipv) = match kind {
            Context => (self.medium_ms, self.medium_multipv),
            Uncertain => (self.medium_ms * 3 / 2, self.refinement_multipv),
            Tactical => (self.medium_ms * 2, self.refinement_multipv),
            Complex => (self.medium_ms * 3 / 2, self.refinement_multipv),
            Critical => (self.high_ms, self.refinement_multipv),
            Promotion => (self.high_ms, self.refinement_multipv),
            Mate => (self.high_ms, self.medium_multipv),
        };
        SearchBudget { ms, multipv }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Reason {
    #[serde(rename = "perda de avaliação")]
    Loss,
    #[serde(rename = "virada de avaliação")]
    Swing,
    #[serde(rename = "sequência tática")]
    Tactical,
    #[serde(rename = "posição complexa")]
    Complex,
    #[serde(rename = "melhor lance se destaca")]
    BestMoveGap,
    #[serde(rename = "proximidade do limite de classificação")]
    ClassificationBoundary,
    #[serde(rename = "busca instável")]
    UnstableSearch,
    #[serde(rename = "sequência de mate")]
    Mate,
    #[serde(rename = "promoção")]
    Promotion,
}
pub fn refinement_kind(m: &Critical) -> RefinementKind {
    let has = |reason| m.reasons.contains(&reason);
    if has(Reason::Mate) {
        RefinementKind::Mate
    } else if m.hard {
        // Promotion is tracked independently of captures and checks.
        if has(Reason::Promotion) {
            RefinementKind::Promotion
        } else {
            RefinementKind::Critical
        }
    } else if has(Reason::ClassificationBoundary) || has(Reason::UnstableSearch) {
        RefinementKind::Uncertain
    } else if has(Reason::Tactical) {
        RefinementKind::Tactical
    } else {
        RefinementKind::Complex
    }
}
#[derive(Debug, Clone, serde::Serialize)]
pub struct Critical {
    pub ply: usize,
    pub score: u32,
    pub hard: bool,
    pub reasons: Vec<Reason>,
}
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub position_index: usize,
    pub score: u32,
    #[serde(skip)]
    pub hard: bool,
    #[serde(skip)]
    pub kind: RefinementKind,
    #[serde(skip)]
    pub search: SearchBudget,
}
pub fn rank(game: &Game, raw: &[RawPosition]) -> Vec<Critical> {
    let book = opening(&game.moves).map_or(0, |(n, _)| n);
    game.moves
        .iter()
        .map(|m| {
            rank_move(
                m,
                &game.positions[m.ply - 1],
                &raw[m.ply - 1],
                &raw[m.ply],
                book,
            )
        })
        .collect()
}
pub fn rank_move(
    m: &PlayedMove,
    position: &Chess,
    before: &RawPosition,
    after: &RawPosition,
    book: usize,
) -> Critical {
    if m.ply <= book {
        return Critical {
            ply: m.ply,
            score: 0,
            hard: false,
            reasons: vec![],
        };
    }
    let delta = win_pct(before.cp) - (100.0 - win_pct(after.cp));
    let loss = delta.max(0.0);
    let swing = delta.abs();
    let gap = before
        .lines
        .iter()
        .find(|l| l.multipv == 1)
        .zip(before.lines.iter().find(|l| l.multipv == 2))
        .filter(|(a, b)| a.depth == b.depth)
        .map(|(a, b)| (a.cp as f64 - b.cp as f64).abs());
    let legal = position.legal_moves().len();
    let pieces = position
        .board()
        .iter()
        .filter(|(_, piece)| piece.role != Role::Pawn && piece.role != Role::King)
        .count();
    let in_check = position.is_check();
    let capture = m.uci.is_capture();
    let check = m.uci.is_check();
    let promotion = m.uci.is_promotion();
    let mate = before.cp.unsigned_abs() >= 90000 || after.cp.unsigned_abs() >= 90000;
    let mut score =
        ((loss / 20.0) * 24.0).clamp(0.0, 24.0) + ((swing / 20.0) * 11.0).clamp(0.0, 11.0);
    let mut reasons = Vec::with_capacity(4);
    if loss >= 5.0 {
        reasons.push(Reason::Loss);
    }
    if swing >= 10.0 {
        reasons.push(Reason::Swing);
    }
    if capture {
        score += 4.0;
    }
    if check {
        score += 7.0;
    }
    if promotion {
        reasons.push(Reason::Promotion);
        score += 12.0;
    }
    if in_check {
        score += 7.0;
    }
    if capture || check || promotion {
        reasons.push(Reason::Tactical);
    }
    score += (((legal as f64 - 18.0) / 22.0) * 10.0).clamp(0.0, 10.0)
        + ((pieces as f64 / 10.0) * 8.0).clamp(0.0, 8.0);
    if legal >= 30 || pieces >= 8 {
        reasons.push(Reason::Complex);
    }
    if let Some(gap) = gap {
        score += ((gap / 180.0) * 12.0).clamp(0.0, 12.0);
        if gap >= 80.0 {
            reasons.push(Reason::BestMoveGap);
        }
    }
    if [2.0, 5.0, 10.0, 20.0]
        .iter()
        .any(|b| (loss - b).abs() <= 1.25)
    {
        score += 8.0;
        reasons.push(Reason::ClassificationBoundary);
    }
    if [before, after].iter().any(|raw| {
        raw.lines
            .iter()
            .any(|line| line.multipv == 1 && line.unstable)
    }) {
        score += 8.0;
        reasons.push(Reason::UnstableSearch);
    }
    if mate {
        score += 20.0;
        reasons.push(Reason::Mate);
    }
    Critical {
        ply: m.ply,
        score: score.round().min(100.0) as u32,
        hard: loss >= 10.0 || swing >= 15.0 || mate || promotion,
        reasons,
    }
}

fn priority(m: &Critical) -> (bool, RefinementKind, u32) {
    (m.hard, refinement_kind(m), m.score)
}

pub fn targets(critical: &[Critical], count: usize, profile: Profile) -> Vec<Target> {
    let mut ranked: Vec<_> = critical
        .iter()
        .filter(|m| m.score >= 32 || m.hard || m.reasons.contains(&Reason::UnstableSearch))
        .map(|m| (priority(m), m.ply))
        .collect();
    ranked.sort_by_key(|&(priority, _)| Reverse(priority));
    let limit = profile
        .minimum
        .max((count as f64 * profile.fraction).ceil() as usize);
    // Position indexes are dense in `0..count`, so a flat slot vector replaces
    // the map and gives O(1) lookup without per-position tree allocations.
    // `order` keeps first-selection order so the stable final sort still breaks
    // equal (hard, kind, score) ties the way the map-based version did.
    let mut order = Vec::new();
    let mut selected: Vec<Option<Target>> = vec![None; count];
    let mut chosen = 0usize;
    for ((hard, kind, score), ply) in ranked {
        let pair = [ply - 1, ply];
        let indexes = if kind == RefinementKind::Complex {
            &pair[..1]
        } else {
            &pair[..]
        };
        if !hard && indexes.iter().any(|&i| i >= count || selected[i].is_none()) && chosen >= limit
        {
            continue;
        }
        for &i in indexes {
            if i >= count {
                continue;
            }
            let search = profile.budget(kind);
            let target = selected[i].get_or_insert_with(|| {
                order.push(i);
                chosen += 1;
                Target {
                    position_index: i,
                    score,
                    hard,
                    kind,
                    search,
                }
            });
            target.score = target.score.max(score);
            target.hard |= hard;
            target.kind = target.kind.max(kind);
            target.search.ms = target.search.ms.max(search.ms);
            target.search.multipv = target.search.multipv.max(search.multipv);
        }
    }
    let mut result: Vec<_> = order.iter().filter_map(|&i| selected[i].take()).collect();
    result.sort_by(|a, b| {
        b.hard
            .cmp(&a.hard)
            .then_with(|| b.kind.cmp(&a.kind))
            .then(b.score.cmp(&a.score))
    });
    result
}

/// Context follows the played sequence; Stockfish already searches continuations
/// inside each position. Only selected decisions may open an optional sequence.
pub fn review_targets(game: &Game, raw: &[RawPosition], profile: Profile) -> Vec<Target> {
    let chances: Vec<_> = raw.iter().map(|r| win_pct(r.cp)).collect();
    let book = opening(&game.moves).map_or(0, |(n, _)| n);
    ranked_targets(game, &chances, rank(game, raw), book, profile)
}

pub(super) fn ranked_targets(
    game: &Game,
    chances: &[f64],
    mut critical: Vec<Critical>,
    book: usize,
    profile: Profile,
) -> Vec<Target> {
    let positions = &game.positions;
    let mut forcing = FixedBitSet::with_capacity(game.moves.len());
    for (i, m) in game.moves.iter().enumerate() {
        forcing.set(
            i,
            m.uci.is_capture()
                || m.uci.is_check()
                || m.uci.is_promotion()
                || (positions[i].is_check() || positions[i].legal_moves().len() == 1),
        );
    }
    let unstable = |i: usize| (chances[i] - (100.0 - chances[i + 1])).abs() >= 2.0;
    let mut sacrifices = FixedBitSet::with_capacity(game.moves.len());
    for (i, candidate) in critical.iter_mut().enumerate().skip(book) {
        if i + 2 >= positions.len() {
            break;
        }
        let before = &positions[i];
        let after = &positions[i + 2];
        let color = before.turn();
        // Material surrendered over the reply with evaluation compensation
        // identifies a candidate sacrifice.
        let is_sacrifice = material(before, color) - material(after, color) >= 300
            && (material(before, color) - material(before, !color))
                - (material(after, color) - material(after, !color))
                >= 200
            && chances[i] - chances[i + 2] <= 5.0
            && game.moves[i + 1].uci.is_capture();
        if is_sacrifice {
            sacrifices.insert(i);
            if candidate.ply > book {
                candidate.score = candidate.score.max(32);
                candidate.reasons.push(Reason::Tactical);
            }
        }
    }
    let mut selected = targets(&critical, chances.len(), profile);
    let limit = profile
        .minimum
        .max((chances.len() as f64 * profile.fraction).ceil() as usize);
    const WORD_BITS: usize = u64::BITS as usize;
    let word_and_mask = |index: usize| (index / WORD_BITS, 1_u64 << (index % WORD_BITS));
    let mut selected_positions = vec![0_u64; chances.len().div_ceil(WORD_BITS)];
    for target in &selected {
        let (word, mask) = word_and_mask(target.position_index);
        selected_positions[word] |= mask;
    }
    let contains = |index| {
        let (word, mask) = word_and_mask(index);
        selected_positions
            .get(word)
            .is_some_and(|bits| bits & mask != 0)
    };
    let mut seeds: Vec<_> = critical
        .iter()
        .filter(|m| {
            let i = m.ply - 1;
            m.ply > book
                && (m.hard || m.score >= 32)
                && (forcing.contains(i)
                    || sacrifices.contains(i)
                    || m.reasons.contains(&Reason::Mate))
                && contains(i)
                && contains(i + 1)
        })
        .map(|m| (priority(m), m.ply))
        .collect();
    seeds.sort_by_key(|&(priority, _)| Reverse(priority));
    for ((_, _, score), ply) in seeds {
        let mut left = ply - 1;
        let mut right = ply;
        let mut left_open = true;
        let mut right_open = true;
        for step in 0..profile.context_plies {
            if selected.len() >= limit {
                break;
            }
            let next = if step % 2 == 0 && right_open || !left_open {
                if right < game.moves.len() && (forcing.contains(right) || unstable(right)) {
                    right += 1;
                    Some(right)
                } else {
                    right_open = false;
                    None
                }
            } else {
                if left > book && forcing.contains(left - 1) {
                    left -= 1;
                    Some(left)
                } else {
                    left_open = false;
                    None
                }
            };
            if !left_open && !right_open {
                break;
            }
            if let Some(index) = next {
                let (word, mask) = word_and_mask(index);
                if selected_positions[word] & mask != 0 {
                    continue;
                }
                selected_positions[word] |= mask;
                selected.push(Target {
                    position_index: index,
                    score,
                    hard: false,
                    kind: RefinementKind::Context,
                    search: profile.budget(RefinementKind::Context),
                });
            }
        }
    }
    selected
}

fn material(position: &Chess, color: Color) -> i32 {
    position
        .board()
        .iter()
        .filter(|(_, piece)| piece.color == color)
        .map(|(_, piece)| match piece.role {
            Role::Pawn => 100,
            Role::Knight | Role::Bishop => 300,
            Role::Rook => 500,
            Role::Queen => 900,
            Role::King => 0,
        })
        .sum()
}

#[cfg(test)]
mod flat_targets_tests {
    use super::*;
    use std::collections::BTreeMap;

    // Reference copy of the previous map-based selection, kept only to prove the
    // flat slot vector produces identical output and ordering.
    fn reference(critical: &[Critical], count: usize, profile: Profile) -> Vec<Target> {
        let mut ranked: Vec<_> = critical
            .iter()
            .filter(|m| m.score >= 32 || m.hard || m.reasons.contains(&Reason::UnstableSearch))
            .collect();
        ranked.sort_by(|a, b| {
            b.hard
                .cmp(&a.hard)
                .then_with(|| refinement_kind(b).cmp(&refinement_kind(a)))
                .then(b.score.cmp(&a.score))
        });
        let limit = profile
            .minimum
            .max((count as f64 * profile.fraction).ceil() as usize);
        let mut order = Vec::new();
        let mut selected: BTreeMap<usize, Target> = BTreeMap::new();
        for m in ranked {
            let kind = refinement_kind(m);
            let pair = [m.ply - 1, m.ply];
            let indexes = if kind == RefinementKind::Complex {
                &pair[..1]
            } else {
                &pair[..]
            };
            if !m.hard
                && indexes.iter().any(|i| !selected.contains_key(i))
                && selected.len() >= limit
            {
                continue;
            }
            for &i in indexes {
                if i >= count {
                    continue;
                }
                let search = profile.budget(kind);
                let target = selected.entry(i).or_insert_with(|| {
                    order.push(i);
                    Target {
                        position_index: i,
                        score: m.score,
                        hard: m.hard,
                        kind,
                        search,
                    }
                });
                target.score = target.score.max(m.score);
                target.hard |= m.hard;
                target.kind = target.kind.max(kind);
                target.search.ms = target.search.ms.max(search.ms);
                target.search.multipv = target.search.multipv.max(search.multipv);
            }
        }
        let mut result: Vec<_> = order.iter().filter_map(|i| selected.remove(i)).collect();
        result.sort_by(|a, b| {
            b.hard
                .cmp(&a.hard)
                .then_with(|| b.kind.cmp(&a.kind))
                .then(b.score.cmp(&a.score))
        });
        result
    }
    fn signature(targets: &[Target]) -> Vec<(usize, u32, bool, RefinementKind, SearchBudget)> {
        targets
            .iter()
            .map(|t| (t.position_index, t.score, t.hard, t.kind, t.search))
            .collect()
    }

    #[test]
    fn flat_targets_match_the_map_reference() {
        let reasons = [
            Reason::Loss,
            Reason::Swing,
            Reason::Tactical,
            Reason::Complex,
            Reason::ClassificationBoundary,
            Reason::UnstableSearch,
            Reason::Mate,
        ];
        let profiles = [
            profile(AnalysisKind::Fast).unwrap().unwrap(),
            profile(AnalysisKind::Deep).unwrap().unwrap(),
            Profile {
                minimum: 2,
                fraction: 0.0,
                ..profile(AnalysisKind::Fast).unwrap().unwrap()
            },
        ];
        let mut state = 0x1234_5678_u64;
        for profile in profiles {
            for count in [1, 2, 9, 40, 240] {
                for _ in 0..24 {
                    let mut next = || {
                        state = state
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        state >> 33
                    };
                    let total = (next() % 60) as usize + 1;
                    let critical: Vec<_> = (0..total)
                        .map(|_| Critical {
                            ply: (next() % (count as u64 + 3)).max(1) as usize,
                            score: (next() % 120) as u32,
                            hard: next() % 4 == 0,
                            reasons: vec![reasons[(next() % reasons.len() as u64) as usize]],
                        })
                        .collect();
                    assert_eq!(
                        signature(&targets(&critical, count, profile)),
                        signature(&reference(&critical, count, profile)),
                        "count={count} profile={profile:?}"
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn invalid_profiles_return_contextual_errors() {
        for json in ["invalid", "{}", r#"{"fast":{},"deep":{}}"#] {
            let error = parse_profiles(json).err().unwrap();
            assert_eq!(error.code, ReviewErrorCode::Session);
            assert_eq!(error.operation, "review.profiles");
            assert!(std::error::Error::source(&error).is_some());
        }
        assert!(profile(AnalysisKind::Manual).unwrap().is_none());
        assert!(profile(AnalysisKind::Fast).unwrap().is_some());
        assert!(profile(AnalysisKind::Deep).unwrap().is_some());
    }

    #[test]
    fn targets_preserve_tie_order_and_allow_a_pair_to_cross_the_soft_quota() {
        let profile = Profile {
            fraction: 0.0,
            minimum: 1,
            ..profile(AnalysisKind::Fast).unwrap().unwrap()
        };
        let critical = [5, 2].map(|ply| Critical {
            ply,
            score: 32,
            hard: false,
            reasons: vec![Reason::Tactical],
        });
        let selected = targets(&critical, 6, profile);
        assert_eq!(
            selected
                .iter()
                .map(|t| t.position_index)
                .collect::<Vec<_>>(),
            [4, 5]
        );

        let unlimited = Profile {
            minimum: 6,
            ..profile
        };
        let selected = targets(&critical, 6, unlimited);
        assert_eq!(
            selected
                .iter()
                .map(|t| t.position_index)
                .collect::<Vec<_>>(),
            [4, 5, 1, 2]
        );
    }

    #[test]
    fn context_skips_already_selected_positions_across_bitset_words() {
        let mut game = super::super::core::extract("1. Nf3 *").unwrap();
        // Synthetic forcing sequence isolates context selection from chess tactics.
        game.moves = (1..=66)
            .map(|ply| PlayedMove {
                ply,
                uci: match ply {
                    62 | 65 => "e7e8q".parse().unwrap(),
                    63 | 64 => {
                        super::super::core::extract("1. e4 d5 2. exd5 *")
                            .unwrap()
                            .moves[2]
                            .uci
                    }
                    _ => "e2e4".parse().unwrap(),
                },
                san: match ply {
                    62 | 65 => "e8=Q",
                    63 | 64 => "exd5",
                    _ => "e4",
                }
                .into(),
                ..game.moves[0].clone()
            })
            .collect();
        game.positions.resize(67, Chess::default());
        let raw = vec![
            RawPosition {
                fen: String::new(),
                cp: 0,
                depth: 0,
                pv: Vec::new(),
                lines: Vec::new(),
            };
            67
        ];
        let profile = Profile {
            fraction: 0.0,
            minimum: 7,
            context_plies: 6,
            ..profile(AnalysisKind::Fast).unwrap().unwrap()
        };
        let selected = review_targets(&game, &raw, profile);
        assert_eq!(
            selected
                .iter()
                .map(|t| t.position_index)
                .collect::<Vec<_>>(),
            [61, 62, 64, 65, 63]
        );
        assert_eq!(selected[4].kind, RefinementKind::Context);
    }
}
